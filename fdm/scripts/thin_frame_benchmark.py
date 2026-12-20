"""Measure single-bead frame corners, flow and seam starts against OrcaSlicer 2.5.4."""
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
from compare_reference import parse, crosses
from fixtures import save, square_faces
from reference_suite import reference
from conical_benchmark import deviation
from wall_benchmark import filament, metrics

WALL = "Outer wall"


def frame(t, width, angle):
    # Stretch the two rings by equal amounts so all four sides retain t.
    a = math.radians(angle)
    c, s = math.cos(a), math.sin(a)

    def rotate(x, y, z):
        x += math.copysign((width-8)*.5, x)
        return 16 + c*x-s*y, 16 + s*x+c*y, z

    return [[rotate(*p) for p in f] for f in square_faces(-4, 4, (t-4, 4-t))]


def cases(sweep):
    if sweep:
        for label, params in [
            ("gap", dict(seam_gap="10%")),
            ("off", dict(precise_outer_wall=0)),
            ("resolution", dict(wall_maximum_resolution=.005)),
            ("deviation", dict(wall_maximum_deviation=.005)),
            ("height", dict(layer_height=.25, initial_layer_print_height=.25)),
            ("bead", dict(min_bead_width="65%", initial_layer_min_bead_width="65%")),
            ("angle", dict(wall_transition_angle=25)),
            ("reverse", dict(wall_direction="cw")),
        ]:
            for t in (.25, .3, .4, .45, .5):
                for angle in (0, 30):
                    yield label, t, 8, angle, params
        return
    for width in (8, 14):
        for t in (.2, .25, .3, .35, .4, .425, .45, .5, .55, .6, .65, .68):
            for angle in (0, 15, 30, 45, 67.5):
                yield "standard", t, width, angle, {}


def export(exe, model, config, repeats):
    times, previous = [], None
    for _ in range(repeats):
        start = time.perf_counter()
        out = subprocess.run([exe, model, "--profile", config], capture_output=True, text=True)
        times.append(1000*(time.perf_counter()-start))
        if out.returncode:
            raise ValueError(out.stderr)
        if previous is not None and previous != out.stdout:
            raise ValueError("Non-deterministic export")
        previous = out.stdout
    return parse(previous, False), median(times)


def check_bore(job, t, width, angle):
    c, s = math.cos(math.radians(angle)), math.sin(math.radians(angle))
    x, y = width*.5-t, 4-t

    def local(point):
        a, b = point[0]-16, point[1]-16
        return a*c+b*s, b*c-a*s

    for layer in job:
        if layer.roles != {WALL} or not layer.beads:
            raise ValueError(f"Unexpected roles at Z={layer.z} {layer.roles}")
        if any(a[1] != b[0] for a, b in zip(layer.segments, layer.segments[1:])):
            raise ValueError(f"Discontinuous frame at Z={layer.z}")
        for a, b in layer.segments:
            u, v = local(a), local(b)
            if (crosses(u, v, (-x, -y, x, y)) or
                    any(abs(i) >= width*.5 or abs(j) >= 4 for i, j in (u, v))):
                raise ValueError(f"Wall outside frame at Z={layer.z}")


def lines(layer, origin):
    def local(point):
        return point[0]-origin, point[1]-origin
    paths = [(local(a), local(b)) for a, b in layer.segments]
    # Compare the centerlines independently of which corner was chosen
    # for the short gap. Report actual path length and seam separately.
    if paths[-1][1] != paths[0][0]:
        paths.append((paths[-1][1], paths[0][0]))
    return tuple(paths)


def measure(job, ref):
    if len(job) != len(ref) or not job:
        raise ValueError("Layer count differs")
    span = bead = delta_e = peak = shape = 0.
    seen = set()
    aligned = 0
    for a, b in zip(job, ref, strict=True):
        if abs(a.z-b.z) > .00001:
            raise ValueError("Z differs")
        wa, da = metrics([a], WALL)
        wb, db = metrics([b], WALL)
        span = max(span, abs(da-db))
        bead = max(bead, abs(wa-wb))
        delta_e = max(delta_e, 100*abs(filament([a], WALL)/filament([b], WALL)-1))
        peak = max(peak, abs(max(x[1] for x in a.beads) - max(x[1] for x in b.beads)))
        left, right = lines(a, 16), lines(b, 100)
        aligned += math.dist(left[0][0], right[0][0]) <= .002
        if (left, right) not in seen:
            shape = max(shape, deviation(left, right), deviation(right, left))
            seen.add((left, right))
    return dict(length_mm=span, width_mm=bead, peak_mm=peak, shape_mm=shape, E_pct=delta_e, seams=aligned,
                passed=int(span <= .01 and bead <= .001 and peak <= .001 and shape <= .005 and delta_e <= .05))


def run(args, folder):
    profile = json.loads(Path("examples/seams.json").read_text()) | dict(high_precision_gcode=1)
    model, config = folder/"frame.stl", folder/"settings.json"
    rows = []
    for case, t, width, angle, params in cases(args.sweep):
        opts = profile | params
        save(model, frame(t, width, angle))
        config.write_text(json.dumps(opts))
        timings = []
        for _ in range(args.repeats):
            ref = reference(args.orca.resolve(), model, "arachne", folder, timings=timings, overrides=opts)
        job, elapsed = export(args.inspect, model, config, args.repeats)
        check_bore(job, t, width, angle)
        row = dict(case=case, thickness=t, width=width, angle=angle, layers=len(ref),
                   **measure(job, ref), rust_ms=elapsed, orca_ms=median(timings))
        if args.baseline:
            old, before = export(args.baseline, model, config, args.repeats)
            row.update({"old_"+k: v for k, v in measure(old, ref).items()}, old_ms=before)
        rows.append(row)
        print(case, t, width, angle, *(round(row[k], 6) for k in ("length_mm", "width_mm", "E_pct",
                                                                  "seams", "passed")), flush=True)
    if args.csv:
        with args.csv.open("w", newline="") as stream:
            writer = csv.DictWriter(stream, fieldnames=rows[0])
            writer.writeheader()
            writer.writerows(rows)
    for prefix in (["old_", ""] if args.baseline else [""]):
        print(prefix or "current", sum(r[prefix+"passed"] for r in rows), "/", len(rows),
              "median_max_E_pct", median(r[prefix+"E_pct"] for r in rows),
              "seams", sum(r[prefix+"seams"] for r in rows), "/", sum(r["layers"] for r in rows))
    if args.strict and not all(r["passed"] for r in rows):
        raise ValueError("Path length, mean width or E outside tolerance")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("orca", type=Path)
    cli.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    cli.add_argument("--baseline", type=Path)
    cli.add_argument("--csv", type=Path)
    cli.add_argument("--strict", action="store_true")
    cli.add_argument("--sweep", action="store_true")
    cli.add_argument("--repeats", type=int, default=1)
    args = cli.parse_args()
    if args.repeats < 1:
        cli.error("--repeats must be positive")
    check_version(args.orca.resolve())
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        run(args, Path(tmp).resolve())
