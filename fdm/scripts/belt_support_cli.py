"""Measure the support floor offset on an inclined belt in OrcaSlicer v2.5.4 and Rust."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from mixing_cli import option


def consumption(code):
    role = ""
    result = {"base": 0., "interface": 0.}
    for line in code.splitlines():
        if line.startswith(";TYPE:"):
            role = line[6:]
        if not role.startswith("Support") or not line.startswith("G1 X"):
            continue
        feed = next((float(w[1:]) for w in line.split(";")[0].split() if w.startswith("E")), 0)
        if feed > 0:
            result["interface" if "interface" in role else "base"] += feed
    return {k: round(v, 6) for k, v in result.items()}


def run(args, folder, part, offset, tree):
    cfg = json.loads(Path("examples/planning/belt.json").read_text())
    cfg.update(json.loads(Path("examples/supports.json").read_text()))
    cfg.update(layer_change_gcode="G92 E0", use_relative_e_distances=1, wall_generator="arachne",
               wall_loops=1, initial_layer_print_height=0.2, layer_height=0.2, line_width=0.4,
               outer_wall_line_width=0.4, initial_layer_line_width=0.4, elefant_foot_compensation=0,
               support_threshold_angle=55, skirt_loops=0, enable_arc_fitting=0, brim_type="no_brim",
               support_line_width=0.4, belt_support_floor_offset=offset)
    if tree:
        cfg.update(support_type="tree(auto)", support_style="tree_slim")
    fixture = Path(f"fixtures/{part}.stl").resolve()
    cmd = [args.orca.resolve(), "--slice", "0", "--arrange", "0", "--orient", "0", "--outputdir", folder,
           *[option(k, v) for k, v in cfg.items()], fixture]
    output = folder / "plate_1.gcode"
    output.unlink(missing_ok=True)
    file = folder / "profile.json"
    file.write_text(json.dumps(cfg | dict(printable_area=["0x0", "200x0", "200x200", "0x200"],
                                           printable_height=100)))
    row = dict(part=part, style=cfg["support_style"], offset_mm=offset)
    for engine, command in [("orca", cmd), ("rust", [args.inspect.resolve(), fixture, "--profile", file])]:
        proc = subprocess.run(command, cwd=folder, capture_output=True, text=True, timeout=60)
        # A negative diagnostic offset can push paths outside the printable
        # area. Keep the failed reference case and leave its metrics blank.
        if engine=="orca":
            row["orca_status"]=json.loads((folder/"result.json").read_text())["return_code"] if proc.returncode else 0
            if row["orca_status"]==-102:
                row.update(orca_base_mm=None, orca_interface_mm=None)
                continue
        if proc.returncode or "Chiavi senza effetto" in proc.stderr:
            raise ValueError((part, offset, engine, proc.stdout[-200:], proc.stderr[-400:]))
        values = consumption(output.read_text() if engine == "orca" else proc.stdout)
        row.update({engine+"_"+k+"_mm": v for k, v in values.items()})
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
        for tree in [False, True]:
            for part in ["cube", "cantilever"]:
                for offset in [-10, -0.1, 0, 1.5, 20]:
                    row = run(args, Path(tmp), part, offset, tree)
                    if writer is None:
                        writer = csv.DictWriter(stream, fieldnames=row)
                        writer.writeheader()
                    writer.writerow(row)
                    print(row)
