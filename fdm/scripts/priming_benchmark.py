"""Compare profile fields, initial tools and front-edge priming against OrcaSlicer 2.5.4."""
import argparse
import csv
import json
from pathlib import Path
import re
import subprocess
import tempfile

from thermal_benchmark import CUBE, check_version, run_orca, rust
from tower_plan_benchmark import filaments

FIELDS = dict(extruder_nozzle_count=3, extruder_max_nozzle_count=4, master_extruder_id=1,
              extruder_nozzle_volume_type="High Flow", extruder_ams_count="4#1|2#2",
              extruder_nozzle_stats="Standard#2|High Flow#1", handle_hotend_as_extruder=1,
              has_filament_switcher=1, filament_max_temperature_drop_when_ec=12.5,
              single_extruder_multi_material_priming=1)
HOOK = "; INVENTORY {has_single_extruder_multi_material_priming} " + " ".join(
    "{" + k + ("[0]" if k.startswith(("extruder_", "filament_")) else "") + "}" for k in FIELDS)


def fields(args, path):
    for i, volume in enumerate(["Standard", "High Flow", "Hybrid", "TPU High Flow", "E3D High Flow", "Extra High Flow"]):
        profile = FIELDS | dict(layer_change_gcode=HOOK, extruder_nozzle_volume_type=volume, filament_map_2=17,
                                extruder_max_nozzle_count=i+1, handle_hotend_as_extruder=i % 2, has_filament_switcher=i // 3)
        a, b = [fn(args, path, profile)[0] for fn in (rust, run_orca)]
        va, vb = (re.findall(r"^; INVENTORY (.*)$", code, re.M) for code in (a, b))
        yield ["macros", volume, 10, va[:1], vb[:1], len(va) == 10 and va == vb]
        pa, pb = (dict(re.findall(r"^; (\w+) = (.*)$", code, re.M)) for code in (a, b))
        for key in [*FIELDS, "filament_map_2"]:
            yield ["config", volume, key, pa.get(key), pb.get(key), key in pb and pa.get(key) == pb[key]]


def priming(args, path, tower, prime, reverse, manual, bed):
    cfg = dict(wipe_tower_type=tower, single_extruder_multi_material_priming=prime, enable_prime_tower=1,
               single_extruder_multi_material=1, outer_wall_filament_id=2, internal_solid_filament_id=1,
               top_surface_filament_id=1, bottom_surface_filament_id=1, manual_filament_change=manual,
               printable_area=bed)
    if reverse:
        cfg.update(toolchange_ordering="cyclic", toolchange_cyclic_order="1,2", toolchange_cyclic_first_layer=1)
    ref = cfg | dict(load_filaments=filaments(path), use_relative_e_distances=1,
                     layer_change_gcode="; START {initial_tool} {has_single_extruder_multi_material_priming}\nG92 E0",
                     change_filament_gcode="; CUSTOM {next_extruder}\nT[next_extruder]")
    code, _ = run_orca(args, path, ref)
    profile = path / "materials.json"
    profile.write_text(json.dumps(cfg | dict(filament_map=[1, 1], filament_colour=["#F2754E", "#FFFFFF"])))
    plan = json.loads(subprocess.check_output([args.inspect, CUBE, "--density", "100", "--top", "3",
                                               "--bottom", "3", "--material-plan", profile]))
    startup = plan["startup"]
    case = f"{tower}-prime{prime}-reverse{reverse}-manual{manual}-{bed.split(',')[0]}"
    start = [f'{startup["initial_tool"]} {str(startup["has_single_extruder_multi_material_priming"]).lower()}'] * 10
    actual = re.findall(r"^; START (.*)$", code, re.M)
    yield ["startup", case, 10, start[:1], actual[:1], start == actual]
    sections = startup["sections"]
    steps = sections + [s for layer in plan["layers"] for s in layer["selections"]]
    tools = [s["to"] for s in steps if not s["skip_change_script"]]
    observed = list(map(int, re.findall(r"^T(\d+)$", code, re.M)))
    yield ["tools", case, len(steps), tools, observed, tools == observed and bool(tools)]
    block = re.findall(r"; CP PRIMING START(.*?); CP PRIMING END", code, re.S)
    yield ["priming", case, len(sections), bool(sections), bool(block), len(block) == int(bool(sections))]
    if block:
        # The last XY travel before each load marks the lower left of that section.
        loads = block[0].split("; CP TOOLCHANGE LOAD")[:-1]
        for i, (part, section) in enumerate(zip(loads, sections, strict=True)):
            x, y = re.findall(r"^G1 +X([-\d.]+) Y([-\d.]+)", part, re.M)[-1]
            a, b = section["origin_mm"], [float(x), float(y)]
            yield ["origin", case, i, a, b, max(abs(p-q) for p, q in zip(a, b)) < .001]


def compare(args):
    with tempfile.TemporaryDirectory(dir="fixtures") as folder:
        yield from fields(args, Path(folder).resolve())
    for tower in ["type1", "type2"]:
        for enabled in [0, 1]:
            for reverse in [0, 1]:
                for manual in [0, 1]:
                    with tempfile.TemporaryDirectory(dir="fixtures") as folder:
                        yield from priming(args, Path(folder).resolve(), tower, enabled, reverse, manual,
                                           "0x0,200x0,200x200,0x200")
    for bed in ["-40x-20,80x-20,80x100,-40x100", "-100x-100,100x-100,100x100,-100x100"]:
        with tempfile.TemporaryDirectory(dir="fixtures") as folder:
            yield from priming(args, Path(folder).resolve(), "type2", 1, 0, 0, bed)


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
        writer.writerow(["suite", "case", "count_or_key", "rust", "orca", "passed"])
        for row in compare(opts):
            total += 1
            writer.writerow(row)
            if not row[-1]:
                failed += 1
                print(row)
    print(total, "checks", total-failed, "passed")
    if failed:
        raise SystemExit(1)
