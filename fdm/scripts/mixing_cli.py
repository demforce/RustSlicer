"""Measure outer wall component order and heights in real OrcaSlicer v2.5.4 exports."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import tempfile

from bridge_support_benchmark import check_version


def cases():
    for name, split, grad, comp, ratios, bounds, curve in [
        ("alternate", 0, 0, "1,2", "1,1", "", ""),
        ("weighted", 0, 0, "1,2", "3,2", "", ""),
        ("reverse", 0, 0, "2,1", "3,1", "", ""),
        ("equal", 1, 0, "1,2", "", "", ""),
        ("fixed", 1, 0, "2,1", "3,2", "", ""),
        ("linear", 1, 1, "1,2", "", "0.85,0.15", ""),
        ("ascending", 1, 1, "1,2", "", "0.1,0.9", ""),
        ("descending", 1, 1, "2,1", "", "0.9,0.1", ""),
        ("clamped", 1, 1, "1,2", "", "", "0,0.98,,0|1,0.05,0,"),
        ("spline", 1, 1, "1,2", "", "0.8,0.2", "0,0.85|0.4,0.3|0.7,0.65|1,0.2"),
        ("tangents", 1, 1, "1,2", "3,2", "0.85,0.15", "0,0.85|0.5,0.5,0,0|1,0.15"),
    ]:
        cfg = json.loads(Path("examples/planning/gradient.json").read_text())
        cfg.update(enable_mixed_color_sublayer=split, filament_mixed_gradient=[0, 0, grad],
                   filament_mixed_components=["", "", comp], filament_mixed_sublayer_ratios=["", "", ratios],
                   filament_mixed_gradient_range=["", "", bounds], filament_mixed_gradient_curve=["", "", curve])
        yield name, cfg


def option(key, value):
    def fmt(x):
        return str(int(x)) if isinstance(x, bool) else str(x)
    if isinstance(value, list):
        value = (";" if isinstance(value[0], str) else ",").join(map(fmt, value))
    return "--" + key.replace("_", "-") + "=" + fmt(value)


def walls(code):
    layers = []
    tool, height, pending = None, None, False
    for line in code.splitlines():
        if line.startswith("; SWITCH "):
            tool = int(line.split()[-1])
        elif line.startswith(";LAYER_CHANGE"):
            layers.append([])
        elif line.startswith(";HEIGHT:"):
            height = float(line[8:])
        elif line.startswith(";TYPE:"):
            pending = line == ";TYPE:Outer wall"
        elif pending and line.startswith("G1 ") and " E" in line and (" X" in line or " Y" in line):
            if tool is None or height is None:
                raise ValueError("Incomplete wall metadata")
            layers[-1].append((tool, height))
            pending = False
    return layers


def compare(args, folder, name, config):
    paths = []
    for i in range(3):
        path = folder / f"slot{i}.json"
        path.write_text(json.dumps({"from": "system", "from_version": "2.5.4.0", "version": "2.5.4.0",
            "type": "filament", "name": f"PLA{i}", "filament_type": ["PLA"], "nozzle_temperature": ["200"]}))
        paths.append(str(path))
    common = dict(wall_generator="arachne", wall_loops=1, initial_layer_print_height=0.2, layer_height=0.2,
                  line_width=0.4, outer_wall_line_width=0.4, initial_layer_line_width=0.4,
                  elefant_foot_compensation=0, skirt_loops=0, brim_type="no_brim", enable_arc_fitting=0,
                  sparse_infill_density="100%", top_shell_layers=3, bottom_shell_layers=3)
    cfg = common | config | dict(load_filaments=";".join(paths), enable_prime_tower=1,
            wipe_tower_x=100, wipe_tower_y=100, single_extruder_multi_material=1,
            layer_change_gcode="G92 E0", use_relative_e_distances=1, change_filament_gcode="; SWITCH {next_extruder}")
    fixture = Path("fixtures/cube.stl").resolve()
    cmd = [args.orca.resolve(), "--slice", "0", "--arrange", "0", "--orient", "0", "--outputdir", folder,
           *[option(k, v) for k, v in cfg.items()], fixture]
    output = folder / "plate_1.gcode"
    output.unlink(missing_ok=True)
    ref = subprocess.run(cmd, text=True, capture_output=True, timeout=60, cwd=folder)
    if ref.returncode:
        raise ValueError((name, ref.stdout[-200:], ref.stderr[-300:]))
    expected = walls(output.read_text())
    path, materials = folder / "shape.json", folder / "materials.json"
    path.write_text(json.dumps(common))
    materials.write_text(json.dumps(config))
    data = json.loads(subprocess.check_output([args.inspect, fixture, "--profile", path,
                                               "--material-plan", materials], timeout=60))
    actual = []
    for row in data["layers"]:
        parts = row["mixtures"][0]["components"]
        if [c["slot"] for c in parts] != row["order"]:
            raise ValueError("Invalid physical order")
        actual.append([(c["slot"], c["height_mm"]) for c in parts])
    if len(actual) != 10 or len(expected) != 10:
        raise ValueError("Expected ten layers")
    for i, (a, b) in enumerate(zip(actual, expected)):
        ok = len(a) == len(b) and all(t == u and abs(x-y) <= 1e-6 for (t, x), (u, y) in zip(a, b))
        yield [name, i, a, b, ok]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--csv", type=Path, required=True)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    rows = []
    for name, config in cases():
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            rows.extend(compare(args, Path(tmp).resolve(), name, config))
    with args.csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["case", "layer", "rust", "orca", "passed"])
        writer.writerows(rows)
    print(len(rows), "layers,", sum(r[-1] for r in rows), "matches")
    if not all(row[-1] for row in rows):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
