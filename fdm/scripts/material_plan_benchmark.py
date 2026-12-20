"""Compare material order with the role sequence and change callbacks in OrcaSlicer 2.5.4."""
import argparse
import csv
import json
import math
from pathlib import Path
import re
import subprocess
import tempfile

from thermal_benchmark import CUBE, check_version, run_orca, rust
from tower_plan_benchmark import filaments

FIELDS = dict(first_layer_print_sequence="1", other_layers_print_sequence="2,10,1",
              other_layers_print_sequence_nums=1, first_layer_sequence_choice="Customize",
              other_layers_sequence_choice="Customize", toolchange_ordering="cyclic",
              toolchange_cyclic_order="3,2,1", toolchange_cyclic_first_layer=1, manual_filament_change=1,
              flush_into_support=0, flush_into_infill=1, flush_into_objects=1, support_object_skip_flush=1,
              support_fast_purge_mode=1)
HOOK = "; CASE " + " ".join("{" + k + ("[0]" if k.endswith("_print_sequence") else "") + "}" for k in FIELDS)


def fields(args, path):
    options = FIELDS | dict(layer_change_gcode=HOOK)
    a, b = [fn(args, path, options)[0] for fn in (rust, run_orca)]
    va, vb = (re.findall(r"^; CASE (.*)$", code, re.M) for code in (a, b))
    yield ["hooks", "custom", 10, va, vb, len(va) == 10 and va == vb and len(va[0].split()) == len(FIELDS)]
    pa, pb = (dict(re.findall(r"^; (\w+) = (.*)$", code, re.M)) for code in (a, b))
    for k in FIELDS:
        yield ["config", k, 1, pa.get(k), pb.get(k), pa.get(k) == pb.get(k)
               and (k in pb) == (k != "support_fast_purge_mode")]
    for k, v in [("first_layer_print_sequence", "17"), ("other_layers_print_sequence", "2,45,1")]:
        config = {k: v}
        profile = path / "input.json"
        profile.write_text(json.dumps(config))
        result = subprocess.run([args.inspect, CUBE, "--profile", profile], capture_output=True, text=True)
        a = result.returncode != 0 and k in result.stderr
        try:
            run_orca(args, path, config)
            b = False
        except ValueError as exc:
            b = k in str(exc) and "not in range" in str(exc)
        yield ["reject", k, 1, a, b, a and b]


def order(args, path, extra, name):
    roles = {"Outer wall": 1, "Top surface": 0, "Bottom surface": 0, "Internal solid infill": 0}
    cfg = dict(enable_prime_tower=1, single_extruder_multi_material=1, outer_wall_filament_id=2,
               internal_solid_filament_id=1, top_surface_filament_id=1, bottom_surface_filament_id=1) | extra
    ref = cfg | dict(load_filaments=filaments(path), layer_change_gcode="G92 E0", use_relative_e_distances=1,
                     change_filament_gcode="; CUSTOM {next_extruder}\nT[next_extruder]")
    code, _ = run_orca(args, path, ref)
    profile = path / "materials.json"
    profile.write_text(json.dumps(cfg | dict(filament_map=[1, 1], filament_colour=["#F2754E", "#FFFFFF"])))
    plan = json.loads(subprocess.check_output([args.inspect, CUBE, "--density", "100", "--top", "3",
                                               "--bottom", "3", "--material-plan", profile]))
    layers = code.split(";LAYER_CHANGE\n")[1:]
    if len(plan["layers"]) != 10 or len(layers) != 10:
        raise ValueError(f"{name}: expected ten layers")
    for idx, (layer, block) in enumerate(zip(plan["layers"], layers), 1):
        a = layer["order"]
        b = [roles[r] for r in re.findall(r"^;TYPE:(.*)$", block, re.M) if r in roles]
        yield ["order", name, idx, a, b, len(b) == 2 and a == b]
    steps = [s for layer in plan["layers"] for s in layer["selections"]]
    a = [s["to"] for s in steps if not s["skip_change_script"]]
    for key, pattern in [("script", r"^; CUSTOM (\d+)$"), ("T", r"^T(\d+)$")]:
        b = list(map(int, re.findall(pattern, code, re.M)))
        yield [key, name, 10, a, b, a == b and len(b) > 0]


def allocation(args, path, case, overrides, walls):
    # Compare against a type 1 tower. The callback reports millimetres of
    # 1.75 mm filament rounded to three decimals, the plan uses mm³.
    cfg = dict(enable_prime_tower=1, single_extruder_multi_material=1, outer_wall_filament_id=2,
               inner_wall_filament_id=1, sparse_infill_filament_id=1, wipe_tower_type="type1",
               flush_multiplier=2, toolchange_ordering="cyclic", toolchange_cyclic_order="2,1") | overrides
    ref = cfg | dict(load_filaments=filaments(path), layer_change_gcode="G92 E0", use_relative_e_distances=1,
                     change_filament_gcode="; CUSTOM {next_extruder} {flush_length}\nT[next_extruder]",
                     wall_loops=walls, sparse_infill_pattern="crosshatch", sparse_infill_density="20%",
                     top_shell_layers=0, bottom_shell_layers=0)
    code, _ = run_orca(args, path, ref)
    profile = path / "materials.json"
    profile.write_text(json.dumps(cfg | dict(filament_map=[1, 1], filament_colour=["#F2754E", "#FFFFFF"])))
    plan = json.loads(subprocess.check_output([args.inspect, CUBE, "--density", "20", "--top", "0",
                                               "--bottom", "0", "--walls", str(walls), "--infill-direction", "0",
                                               "--pattern", "crosshatch", "--material-plan", profile]))
    steps = [s for layer in plan["layers"] for s in layer["selections"]]
    observed = re.findall(r"^; CUSTOM (\d+) (.+)$", code, re.M)
    a = [s["to"] for s in steps]
    b = [int(slot) for slot, length in observed]
    yield ["changes", case, 10, a, b, bool(b) and a == b]
    for i, (step, (_, length)) in enumerate(zip(steps, observed, strict=True)):
        a = step["external_mm3"]
        b = float(length) * math.pi * 0.875**2
        yield ["external_mm3", case, i, round(a, 6), round(b, 6), abs(a-b) < .003]


def compare(args):
    for case, overrides, walls in [
            ("control", {}, 2), ("object", dict(flush_into_objects=1), 1),
            ("sparse-only", dict(flush_into_infill=1), 1),
            ("sparse-and-inner", dict(flush_into_infill=1), 2)]:
        with tempfile.TemporaryDirectory(dir="fixtures") as folder:
            yield from allocation(args, Path(folder).resolve(), case, overrides, walls)
    with tempfile.TemporaryDirectory(dir="fixtures") as folder:
        yield from fields(args, Path(folder).resolve())
    cyclic = dict(toolchange_ordering="cyclic")
    for case, extra in [
            ("default", {}), ("manual", dict(manual_filament_change=1)),
            ("first", dict(first_layer_print_sequence="1,2")),
            ("ascending", cyclic), ("reverse", cyclic | dict(toolchange_cyclic_order="2,1")),
            ("partial", cyclic | dict(toolchange_cyclic_order="2")),
            ("tokens", cyclic | dict(toolchange_cyclic_order="3,2x,1,1")),
            ("force", cyclic | dict(toolchange_cyclic_order="1,2", toolchange_cyclic_first_layer=1)),
            ("range", dict(other_layers_print_sequence="3,7,2,1", other_layers_print_sequence_nums=1)),
            ("overlap", cyclic | dict(other_layers_print_sequence="2,9,2,1,4,6,1,2", other_layers_print_sequence_nums=2)),
            ("manual-reverse", cyclic | dict(toolchange_cyclic_order="2,1", manual_filament_change=1))]:
        with tempfile.TemporaryDirectory(dir="fixtures") as folder:
            yield from order(args, Path(folder).resolve(), extra, case)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--csv", type=Path, required=True)
    opts = parser.parse_args()
    check_version(opts.orca.resolve())
    failed = total = 0
    with opts.csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["suite", "case", "layers_or_index", "rust", "orca", "passed"])
        for row in compare(opts):
            total += 1
            writer.writerow(row)
            if not row[-1]:
                failed += 1
                print(row)
    print(total, "checks", total-failed, "passed")
    if failed:
        raise SystemExit(1)
