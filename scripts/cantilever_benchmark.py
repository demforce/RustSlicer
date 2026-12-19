"""Measure seam support and bridge order on rotated cantilevers against OrcaSlicer 2.5.4."""
import argparse
import csv
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time

from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import arch, save
from reference_suite import reference
from role_benchmark import audit, cases


def measure(code, orca, angle):
    roles = audit(code)
    layers = parse(code, orca)
    if len(layers) != 20 or len(roles) != 20:
        raise ValueError("Unexpected layer count")
    layer = layers[10]
    if abs(layer.z - 2.2) > 1e-5 or "Bridge" not in layer.roles:
        raise ValueError("Missing underside at Z2.2")
    # Use both supported and overhang wall segments to recover the center,
    # independent of bed offsets. Undo the rotation to check the pillar.
    wall = [segment for segment, (role, *_) in zip(layer.segments, layer.beads)
            if role in ("Outer wall", "Overhang wall")]
    x, y = wall[0][0]
    xs, ys = zip(*(point for segment in wall for point in segment))
    x -= (min(xs) + max(xs)) / 2
    y -= (min(ys) + max(ys)) / 2
    c, s = math.cos(math.radians(angle)), math.sin(math.radians(angle))
    u, v = c*x + s*y, c*y - s*x
    supported = -8.001 <= u <= -3.999 and abs(v) <= 4.001
    return dict(u=u, v=v, supported=supported, travel=sum(l.travel for l in layers),
                roles=roles, extrusion=sum(l.extrusion for l in layers),
                bridge_mm=sum(d for role, _, d, _ in layer.beads if role == "Bridge"))


def compare(args, directory, cfg, angle):
    fixture = directory/"beam.stl"
    save(fixture, arch(angle, cantilever=True))
    profile = directory/"test.json"
    profile.write_text(json.dumps(cfg))
    params = {k: v[0] if isinstance(v, list) else v for k, v in cfg.items()}
    mode = params.pop("wall_generator")
    times = []
    for _ in range(args.repeats):
        (directory/"plate_1.gcode").unlink(missing_ok=True)
        code = reference(args.orca.resolve(), fixture, mode, directory, overrides=params,
                         raw=True, timings=times)
    ref = measure(code, True, angle)
    row = dict(mode=mode, angle=angle, seam=cfg["seam_position"], detect=cfg["detect_overhang_wall"],
               orca_supported=ref["supported"], orca_travel_mm=round(ref["travel"], 3),
               orca_bridge_mm=round(ref["bridge_mm"], 4), orca_extrusion_mm=round(ref["extrusion"], 4),
               orca_cli_ms=round(median(times), 3))

    for label, binary in (("rust", args.inspect), ("previous", args.baseline)):
        if not binary:
            continue
        times = []
        output = directory/"simulation.gcode"
        for _ in range(args.repeats):
            with output.open("wb") as stream:
                start = time.perf_counter()
                subprocess.run([binary, fixture, "--profile", profile], check=True,
                               stdout=stream, stderr=subprocess.PIPE)
                times.append((time.perf_counter()-start)*1000)
        row[label+"_cli_ms"] = round(median(times), 3)
        got = measure(output.read_text(), False, angle)
        distance = math.hypot(got["u"]-ref["u"], got["v"]-ref["v"])
        row[label+"_supported"] = got["supported"]
        row[label+"_seam_error_mm"] = round(distance, 4)
        row[label+"_same_roles"] = got["roles"] == ref["roles"]
        row[label+"_different_layers"] = " ".join(
            str(i) for i, (a, b) in enumerate(zip(got["roles"], ref["roles"]), 1) if a != b)
        row[label+"_travel_mm"] = round(got["travel"], 3)
        row[label+"_extrusion_mm"] = round(got["extrusion"], 4)
        row[label+"_bridge_mm"] = round(got["bridge_mm"], 4)
    return row


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--csv", type=Path)
    parser.add_argument("--sweep", action="store_true",
                        help="Use the aligned seam and detect overhangs every 10 degrees")
    parser.add_argument("--repeats", type=int, default=1, help="CLI runs per model and engine")
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    check_version(args.orca.resolve())
    results = []
    angles = range(0, 360, 10) if args.sweep else (0, 30, 90, 180, 210, 270)
    seams = ("aligned",) if args.sweep else ("aligned", "aligned_back", "back", "nearest")
    detection = (1,) if args.sweep else (0, 1)
    for case, _, base in cases():
        if case != "overhang":
            continue
        for angle in angles:
            for seam in seams:
                for detect in detection:
                    cfg = base | dict(seam_position=seam, detect_overhang_wall=detect)
                    with tempfile.TemporaryDirectory(dir="fixtures") as folder:
                        results.append(compare(args, Path(folder).resolve(), cfg, angle))
    if args.csv:
        with args.csv.open("w", newline="") as stream:
            out = csv.DictWriter(stream, fieldnames=results[0])
            out.writeheader()
            out.writerows(results)
    for label in (["previous"] if args.baseline else []) + ["rust", "orca"]:
        print(label, "supported", sum(r[label+"_supported"] for r in results), "/", len(results),
              "travel mm", round(sum(r[label+"_travel_mm"] for r in results), 2),
              "median CLI ms", round(median(r[label+"_cli_ms"] for r in results), 3))
        if label != "orca":
            print("Seams within 0.4 mm", sum(r[label+"_seam_error_mm"] <= .4 for r in results),
                  "identical role sequences", sum(r[label+"_same_roles"] for r in results))
    expected = 72 if args.sweep else 96
    if len(results) != expected or not all(r["rust_supported"] and r["orca_supported"] for r in results):
        raise ValueError("Missing case or unsupported seam")
    error = max(abs(r["rust_bridge_mm"]/r["orca_bridge_mm"]-1) for r in results)
    print(f"Maximum bridge length error {error:.4%}")
    if error > .01:
        raise ValueError("Bridge extrusion length differs by more than 1%")
    if args.baseline:
        change = max(abs(r["rust_extrusion_mm"]-r["previous_extrusion_mm"]) for r in results)
        print(f"Maximum change in extruded path length {change:.4f} mm")
