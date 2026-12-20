"""Measure deposited machine-space envelopes and filament on a real belt slice."""
import argparse
import csv
import json
import math
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

from bridge_support_benchmark import check_version
from mixing_cli import option


def cases():
    common = json.loads(Path("examples/planning/belt.json").read_text())
    for axis, angles in [("none", [0]), ("x", [-60, -45, -30, 30, 45, 60]), ("y", [-60, -45, -30, 30, 45, 60]), ("z", [90])]:
        for angle in angles:
            cfg = common | dict(belt_slice_rotation=axis, belt_slice_rotation_angle=angle)
            if axis == "y":
                cfg.update(gcode_remap_x="pos_z", gcode_remap_y="pos_y", gcode_remap_z="rev_x")
            yield f"{axis}{angle}", cfg
    for tilt in [-30, 60]:
        yield f"x45_tilt{tilt}", common | dict(belt_frame_tilt_decouple=1, belt_frame_tilt_angle=tilt)


def metrics(code):
    if "; belt_slice_rotation = " not in code:
        raise ValueError("Missing belt metadata")
    points, deposits = [], []
    layer = -1
    used = set()
    position = None
    for line in code.splitlines():
        if line.startswith((";LAYER:", ";LAYER_CHANGE")):
            layer += 1
        if layer < 0 or not line.startswith("G1 "):
            continue
        words = {w[0]: float(w[1:]) for w in line.split(";")[0].split()[1:] if w[0] in "XYZE"}
        if not words.keys() & set("XYZ"):
            continue
        start = position
        position = [words[k] for k in "XYZ"]
        if words.get("E", 0) <= 0:
            continue
        if start is None:
            raise ValueError("Missing approach before extrusion")
        points.extend((start, position))
        deposits.append(words["E"])
        used.add(layer)
    if not points or not all(math.isfinite(x) for p in points for x in p):
        raise ValueError("No valid deposits")
    return dict(layers=len(used), filament_mm=round(sum(deposits), 5),
                **{f"{k}_{axis}": round(f(v), 5) for axis, v in zip("xyz", zip(*points), strict=True)
                   for k, f in [("min", min), ("max", max)]})


def compare(args, folder, name, profile):
    common = dict(wall_generator="arachne", wall_loops=1, initial_layer_print_height=0.2, layer_height=0.2,
                  line_width=0.4, outer_wall_line_width=0.4, initial_layer_line_width=0.4,
                  elefant_foot_compensation=0, skirt_loops=0, brim_type="no_brim", enable_arc_fitting=0,
                  sparse_infill_density="0%", top_shell_layers=0, bottom_shell_layers=0,
                  layer_change_gcode="G92 E0", use_relative_e_distances=1)
    cfg = common | profile
    fixture = Path("fixtures/cube.stl").resolve()
    cmd = [args.orca.resolve(), "--slice", "0", "--arrange", "0", "--orient", "0", "--outputdir", folder,
           *[option(k, v) for k, v in cfg.items()], fixture]
    output = folder / "plate_1.gcode"
    path = folder / "profile.json"
    # OrcaSlicer's built-in CLI default bed. Rev coordinates depend on this maximum.
    path.write_text(json.dumps(cfg | dict(printable_area=["0x0", "200x0", "200x200", "0x200"],
                                          printable_height=100)))
    times = {"orca": [], "rust": []}
    report = {"case": name}
    for _ in range(args.repeats):
        for engine, command in [("orca", cmd), ("rust", [args.inspect.resolve(), fixture, "--profile", path])]:
            output.unlink(missing_ok=True)
            start = time.perf_counter()
            proc = subprocess.run(command, cwd=folder, capture_output=True, text=True, timeout=60)
            times[engine].append((time.perf_counter()-start)*1000)
            if proc.returncode or "Chiavi senza effetto" in proc.stderr:
                raise ValueError((name, engine, proc.stdout[-200:], proc.stderr[-400:]))
            data = metrics(output.read_text() if engine == "orca" else proc.stdout)
            for key, value in data.items():
                field = f"{engine}_{key}"
                if report.setdefault(field, value) != value:
                    raise ValueError(f"{field} changed across runs")
    report["delta_layers"] = report["rust_layers"] - report["orca_layers"]
    report["delta_filament_pct"] = round(100*(report["rust_filament_mm"]/report["orca_filament_mm"] - 1), 3)
    report["max_extent_error_mm"] = round(max(abs(report["rust_"+k+"_"+axis]-report["orca_"+k+"_"+axis])
                                             for k in ["min", "max"] for axis in "xyz"), 5)
    for engine, series in times.items():
        report[f"{engine}_ms"] = round(statistics.median(series), 2)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--csv", type=Path, required=True)
    parser.add_argument("--repeats", type=int, default=3)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    with tempfile.TemporaryDirectory() as tmp:
        rows = [compare(args, Path(tmp), name, profile) for name, profile in cases()]
    with args.csv.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    for r in rows:
        print(r["case"], r["rust_layers"], r["orca_layers"], r["delta_filament_pct"], r["max_extent_error_mm"])


if __name__ == "__main__":
    main()
