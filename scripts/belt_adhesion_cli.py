"""Measure cross-belt brim length and E against the OrcaSlicer 2.5.4 Linux CLI."""
import argparse
import csv
import json
import math
from pathlib import Path
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from mixing_cli import option


def cases():
    for axis, angle in [("x", 45), ("x", -45), ("x", 30), ("x", 60), ("y", 45), ("y", -45), ("x", 15)]:
        for name, mode, width, leading, lateral, gap in [
            ("front", "outer_only", 0, 2, 0, 0),
            ("sides", "outer_only", 0, 0, 1, 0),
            ("both", "outer_only", 0, 2, 1, 0),
            ("ring", "outer_only", 1.5, 2, 1, 0.1),
            ("first", "leading_edge_only", 0, 2, 1, 0),
        ]:
            cfg = dict(belt_slice_rotation=axis, belt_slice_rotation_angle=angle,
                       brim_type=mode, brim_width=width, leading_brim_length=leading,
                       extra_brim_width=lateral, brim_object_gap=gap)
            if axis == "y":
                cfg.update(gcode_remap_x="pos_z", gcode_remap_y="pos_y", gcode_remap_z="rev_x")
            yield f"{axis}{angle}_{name}", cfg


def measure(code):
    pos = None
    role = ""
    length = feed = moves = layers = 0
    for line in code.splitlines():
        if line.startswith((";LAYER_CHANGE", ";LAYER:")):
            layers += 1
        if line.startswith(";TYPE:"):
            role = line[6:]
        if not line.startswith("G1 X"):
            continue
        vs = {w[0]: float(w[1:]) for w in line.split(";")[0].split()[1:] if w[0] in "XYZE"}
        new = [vs[k] for k in "XYZ"]
        if role == "Brim" and vs.get("E", 0) > 0:
            length += math.dist(pos, new)
            moves += 1
            feed += vs["E"]
        pos = new
    return dict(layers=layers, lines=moves, length_mm=round(length, 5), filament_mm=round(feed, 6))


def run(args, folder, name, cfg):
    common = dict(layer_change_gcode="G92 E0", use_relative_e_distances=1, wall_generator="arachne",
                  wall_loops=1, initial_layer_print_height=0.2, layer_height=0.2, line_width=0.4,
                  outer_wall_line_width=0.4, initial_layer_line_width=0.4, elefant_foot_compensation=0,
                  skirt_loops=0, enable_arc_fitting=0, sparse_infill_density="0%", top_shell_layers=0,
                  bottom_shell_layers=0)
    cfg = common | json.loads(Path("examples/planning/belt.json").read_text()) | cfg
    fixture = Path("fixtures/cube.stl").resolve()
    cmd = [args.orca.resolve(), "--slice", "0", "--arrange", "0", "--orient", "0", "--outputdir", folder,
           *[option(k, v) for k, v in cfg.items()], fixture]
    output = folder / "plate_1.gcode"
    output.unlink(missing_ok=True)
    file = folder / "profile.json"
    file.write_text(json.dumps(cfg | dict(printable_area=["0x0", "200x0", "200x200", "0x200"],
                                           printable_height=100)))
    row = dict(case=name)
    for engine, command in [("orca", cmd), ("rust", [args.inspect.resolve(), fixture, "--profile", file])]:
        proc = subprocess.run(command, cwd=folder, capture_output=True, text=True, timeout=60)
        if proc.returncode or "Chiavi senza effetto" in proc.stderr:
            raise ValueError((name, engine, proc.stdout[-200:], proc.stderr[-400:]))
        values = measure(output.read_text() if engine == "orca" else proc.stdout)
        row.update({engine+"_"+k: v for k, v in values.items()})
    return row


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--csv", type=Path, required=True)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    with tempfile.TemporaryDirectory() as tmp, args.csv.open("w", newline="") as stream:
        writer = None
        for name, cfg in cases():
            row = run(args, Path(tmp), name, cfg)
            if writer is None:
                writer = csv.DictWriter(stream, fieldnames=row)
                writer.writeheader()
            writer.writerow(row)
            print(name, row["orca_length_mm"], row["rust_length_mm"])
