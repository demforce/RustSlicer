"""OrcaSlicer 2.5.4 filament-change contexts, XY waypoints and historical fields."""
import argparse
import csv
import json
from pathlib import Path
import re
import subprocess
import tempfile

from thermal_benchmark import CUBE, check_version, run_orca, rust
from tower_plan_benchmark import filaments

FIELDS = dict(bbl_calib_mark_logo=1, brim_ears=0, ironing_expansion=0, has_scarf_joint_seam=0)
VARS = """previous_extruder next_extruder current_extruder toolchange_z z_after_toolchange
current_filament_id next_filament_id current_hotend next_hotend current_nozzle_id next_nozzle_id
layer_num layer_z max_layer_z old_filament_temp new_filament_temp old_filament_e_feedrate new_filament_e_feedrate
old_retract_length new_retract_length old_retract_length_toolchange new_retract_length_toolchange
flush_length flush_length_1 flush_length_2 flush_length_3 flush_length_4 toolchange_count fan_speed relative_e_axis
travel_point_1_x travel_point_1_y travel_point_2_x travel_point_2_y travel_point_3_x travel_point_3_y
total_toolchanges printable_height max_print_height enable_prime_tower long_retractions_when_cut[0]
retraction_distances_when_cut[0] initial_layer_acceleration default_acceleration print_bed_max[0] print_bed_max[1]""".split()
HOOK = ("; CUSTOM {if previous_extruder < 0}START{else}NEXT{endif} "
        + " ".join("{" + k + "}" for k in VARS) + "\nT[next_extruder]")


def fields(args, path):
    layer = "; HIST " + " ".join("{" + k + "}" for k in FIELDS)
    base = FIELDS | dict(layer_change_gcode=layer, start_end_points="30x-3,54x245",
                         change_filament_gcode="; CUSTOM {next_extruder}\nT[next_extruder]")
    for name, cfg in [("default", {}), ("external", dict(seam_slope_type="external")),
                      ("all", dict(seam_slope_type="all", ironing_expansion=100)),
                      ("explicit", dict(bbl_calib_mark_logo=0, brim_ears=1, ironing_expansion=-100,
                                        has_scarf_joint_seam=1, start_end_points="23x-2,67x202"))]:
        a, b = [fn(args, path, base | cfg)[0] for fn in (rust, run_orca)]
        va, vb = (re.findall(r"^; HIST (.*)$", code, re.M) for code in (a, b))
        yield ["macros", name, "layers", va, vb, len(va) == 10 and va == vb]
        pa, pb = (dict(re.findall(r"^; (\w+) = (.*)$", code, re.M)) for code in (a, b))
        for k in [*FIELDS, "start_end_points", "change_filament_gcode"]:
            yield ["config", name, k, pa.get(k), pb.get(k), k in pb and pa.get(k) == pb[k]]
    vase = dict(spiral_mode=1, seam_slope_type="external", wall_loops=1, top_shell_layers=0,
                sparse_infill_density="0%", bottom_shell_layers=2,
                layer_change_gcode="; HIST {has_scarf_joint_seam} {layer_num} {total_layer_count} {layer_z}")
    a, b = [fn(args, path, vase)[0] for fn in (rust, run_orca)]
    va, vb = (re.findall(r"^; HIST (.*)$", code, re.M) for code in (a, b))
    yield ["macros", "vase", "has_scarf_joint_seam", va, vb, len(va) == 10 and va == vb and va[-1] == "true 9 10 2"]
    va, vb = (re.findall(r"^; has_scarf_joint_seam = (.*)$", code, re.M) for code in (a, b))
    yield ["config", "vase", "has_scarf_joint_seam", va, vb, va == vb == ["1"]]
    for value in [-101, 101]:
        cfg = dict(ironing_expansion=value, layer_change_gcode="; HIST {ironing_expansion}")
        a, b = [re.findall(r"^; HIST (.*)$", fn(args, path, cfg)[0], re.M) for fn in (rust, run_orca)]
        yield ["outside_ui_range", value, "ironing_expansion", a, b, a == b == [str(value)] * 10]


def equal(a, b):
    if a == b:
        return True
    try:
        return abs(float(a) - float(b)) < .001
    except ValueError:
        return False


def changes(args, path, tower, name, extra):
    cfg = dict(printable_height=100, printable_area="0x0,200x0,200x200,0x200",
               wipe_tower_type=tower, enable_prime_tower=1, single_extruder_multi_material=1,
               outer_wall_filament_id=2, internal_solid_filament_id=1, top_surface_filament_id=1,
               bottom_surface_filament_id=1, use_relative_e_distances=1, change_filament_gcode=HOOK) | extra
    ref = cfg | dict(load_filaments=filaments(path), layer_change_gcode="G92 E0")
    code, _ = run_orca(args, path, ref)
    profile = path / "materials.json"
    profile.write_text(json.dumps(cfg | dict(filament_map=[1, 1], filament_colour=["#F2754E", "#FFFFFF"])))
    # Cube STL spans 10..18 and the reference CLI centres it at 100 mm.
    plan = json.loads(subprocess.check_output([args.inspect, CUBE, "--density", "100", "--top", "3",
                                              "--bottom", "3", "--position-x", "86", "--position-y", "86",
                                              "--material-plan", profile]))
    scripts = plan["change_scripts"]
    a = [s["text"].splitlines()[0].split()[2:] for s in scripts]
    b = [line.split() for line in re.findall(r"^; CUSTOM (.*)$", code, re.M)]
    keys = ["branch", *VARS]
    if not a or not b or any(len(row) != len(keys) for row in a + b):
        raise ValueError(f"{name}: truncated change context")
    for idx, key in enumerate(keys):
        x, y = ([row[idx] for row in rows] for rows in (a, b))
        yield [tower, name, key, x, y, len(x) == len(y) and all(equal(i, j) for i, j in zip(x, y))]
    x = [s["text"].splitlines()[1] for s in scripts if s["selects_tool"]]
    y = re.findall(r"^T\d+$", code, re.M)
    yield [tower, name, "T", x, y, len(x) == len(a) and x == y]


def compare(args):
    with tempfile.TemporaryDirectory(dir="fixtures") as folder:
        yield from fields(args, Path(folder).resolve())
    zone = "0x0,20x0,20x28,0x28"
    for tower in ["type1", "type2"]:
        for name, extra in [
            ("default", {}), ("manual", dict(manual_filament_change=1)),
            ("priming", dict(single_extruder_multi_material_priming=1)),
            ("right", dict(start_end_points="60x-3,105x210", bed_exclude_area=zone)),
            ("tie", dict(start_end_points="60x-3,100x230", bed_exclude_area=zone)),
            ("left", dict(start_end_points="120x-3,97x230", bed_exclude_area=zone)),
            ("lift", dict(z_hop=0.65, retraction_length=1.2)),
            ("cut", dict(enable_long_retraction_when_cut=1, long_retractions_when_cut=1,
                         retraction_distances_when_cut=12.5, default_acceleration=956, initial_layer_acceleration=400)),
        ]:
            with tempfile.TemporaryDirectory(dir="fixtures") as folder:
                yield from changes(args, Path(folder).resolve(), tower, name, extra)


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
        writer.writerow(["suite", "case", "field", "rust", "orca", "passed"])
        for row in compare(opts):
            total += 1
            writer.writerow(row)
            if not row[-1]:
                failed += 1
                print(row)
    print(total, "checks", total-failed, "passed")
    if failed:
        raise SystemExit(1)
