"""Compare layer-change placeholders and printed mass limits with OrcaSlicer 2.5.4."""
import argparse
import csv
import json
import math
from pathlib import Path
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from reference_suite import reference

BEFORE = "; BEFORE [layer_num] [layer_z] [max_layer_z] {layer_num+1} {total_layer_count}"
AFTER = ("; AFTER {layer_num} {layer_z} {max_layer_z} [curr_accumulated_mass] "
         "[previous_layer_mass] {curr_layer_mass} {curr_y_acceleration_limit} "
         "[current_nozzle_id] [current_filament_id] [most_used_physical_extruder_id] "
         "{round(curr_y_acceleration_limit)}")


TABLES = ("M201 X{interpolate_table(layer_z, (0,4000), (1,2000), (2,1000))} "
          "Y{interpolate_table(extruded_weight_total, (0,4000), (1400,2500), (10000,2500))}")
PROGRESS = "M73 L{layer_num+1}\nM991 S0 P{layer_num}\nSET_PRINT_STATS_INFO CURRENT_LAYER={layer_num + 1}"
PREFIXES = ("M73 L", "M991 S0 P", "SET_PRINT_STATS_INFO CURRENT_LAYER=", "M201 N1 Y", "M201 X")


def cases():
    for model in ("cube", "thin-wall", "rib", "split", "islands", "hole"):
        for name, changes in [
            ("base", {}),
            ("presets", dict(before_layer_change_gcode=BEFORE+"\n"+TABLES,
                             layer_change_gcode=AFTER+"\n"+PROGRESS+"\nM201 N1 Y[curr_y_acceleration_limit]")),
            ("cap", dict(machine_max_acceleration_y=650)),
            ("silent", dict(machine_max_acceleration_y=[3200, 1200])),
            ("no force", dict(machine_max_force_Y=0)),
            ("no bed", dict(machine_bed_mass_Y=0)),
            ("no density", dict(filament_density=0)),
            ("offset", dict(z_offset=.16, filament_flow_ratio=.95)),
            ("dense", dict(filament_density=7.8, machine_bed_mass_Y=45, machine_max_force_Y=.03)),
            ("relative", dict(use_relative_e_distances=1, layer_change_gcode="G92 E0\n"+AFTER)),
        ]:
            yield model, name, changes
        for limit in (.001, .015, .025, .04, .1):
            yield model, "limit", dict(machine_max_printed_mass=limit)


def fields(code):
    rows = [line.split()[1:] for line in code.splitlines() if line.startswith(("; BEFORE ", "; AFTER "))]
    if not rows or len(rows) % 2:
        raise ValueError(f"Unpaired layer blocks: {rows[:3]}")
    parsed = []
    for i, (start, end) in enumerate(zip(rows[::2], rows[1::2])):
        if (len(start) != 6 or len(end) != 12 or start[0] != "BEFORE" or end[0] != "AFTER"
                or start[1:4] != end[1:4] or int(start[1]) != i or int(start[4]) != i+1
                or int(start[5]) != len(rows)//2 or end[5] != end[6] or end[8:11] != ["0"]*3):
            raise ValueError(f"Inconsistent placeholders: {start}, {end}")
        parsed.append(list(map(float, end[2:8]+end[11:])))
    return parsed


def compare(args, model, name, changes, directory):
    path = Path("fixtures", model+".stl").resolve()
    profile = directory/"load.json"
    cfg = json.loads(Path("examples/seams.json").read_text()) | dict(
        filament_density=1.24, machine_max_force_Y=.75, machine_bed_mass_Y=900,
        machine_max_printed_mass=0, use_relative_e_distances=0,
        before_layer_change_gcode=BEFORE, layer_change_gcode=AFTER) | changes
    profile.write_text(json.dumps(cfg))
    rust = subprocess.run([args.inspect, path, "--profile", profile], capture_output=True, text=True)
    if rust.returncode and ("machine_max_printed_mass" not in rust.stderr or rust.stdout):
        raise ValueError(rust.stderr)
    params = {k: ",".join(map(str, v)) if isinstance(v, list) else v for k, v in cfg.items()}
    try:
        orca = reference(args.orca.resolve(), path, "arachne", directory, overrides=params, raw=True)
        rejected = False
    except ValueError:
        # Orca writes the file before performing this check. Accept only
        # the known post-slice error on a model that also passes uncapped.
        if (name != "limit" or json.loads((directory/"result.json").read_text())["return_code"] != -102):
            raise
        orca = (directory/"plate_1.gcode").read_text()
        rejected = True
    b = fields(orca)
    mass = accel = 0.
    passed = rejected == bool(rust.returncode)
    layers = 0
    if not rust.returncode:
        a = fields(rust.stdout)
        layers = len(a)
        if name == "presets":
            def commands(code):
                return [line.split(";")[0].strip() for line in code.splitlines()
                        if line.startswith(PREFIXES) and " Z" not in line]
            passed &= len(commands(orca)) == 5 * len(b) and commands(orca) == commands(rust.stdout)
        for left, right in zip(a, b, strict=True):
            if left[:2] != right[:2] or left[-1] != right[-1]:
                passed = False
            mass = max(mass, *(abs(x-y) for x, y in zip(left[2:5], right[2:5])))
            accel = max(accel, abs(left[5] - right[5]))
        passed &= mass <= 1e-5 and accel <= .01 + 1e-9 and math.isfinite(mass+accel)
    return dict(model=model, case=name, max_g=cfg["machine_max_printed_mass"],
                rust_rejected=bool(rust.returncode), orca_rejected=rejected, layers=layers,
                max_mass_delta_g=mass if layers else None, max_accel_delta=accel if layers else None,
                passed=passed)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--csv", type=Path)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    results = []
    for settings in cases():
        with tempfile.TemporaryDirectory(dir="fixtures") as folder:
            row = compare(args, *settings, Path(folder).resolve())
        results.append(row)
        if not row["passed"]:
            print(row, flush=True)
    if args.csv:
        with args.csv.open("w", newline="") as stream:
            out = csv.DictWriter(stream, fieldnames=results[0])
            out.writeheader()
            out.writerows(results)
    print(sum(r["passed"] for r in results), "/", len(results), "cases,",
          sum(r["layers"] for r in results), "layer pairs,",
          sum(r["orca_rejected"] for r in results), "Orca rejections")
    if args.strict and not all(r["passed"] for r in results):
        raise ValueError("Mass, cap or layer-change mismatch")
