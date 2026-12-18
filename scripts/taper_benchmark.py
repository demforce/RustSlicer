"""Cross-section and deposition comparison for ribs whose thickness varies along their length."""
import argparse
from collections import Counter
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time

from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import loft, save
from reference_suite import reference


def cases():
    for a, b in [(.20, .58), (.28, .92), (.44, .78), (.50, .98), (.75, 1.05),
                 (.28, 1.30), (.50, 1.30), (.75, 1.25), (.85, 1.16), (.90, 1.39),
                 (.28, 1.60), (.88, 1.50), (1.18, 1.70), (1.24, 1.75)]:
        yield f"{a:.2f}-{b:.2f}", a, b, 15, 0, 0, {}
    for angle in (15, 37, 90, 125, 180, 239, 307):
        yield f"rotate-{angle}", .28, 1.30, 15, angle, 0, {}
    for length in (9, 12, 24, 40):
        yield f"span-{length}", .28, 1.30, length, 0, 0, {}
    for skew in (-1, -.5, .5, 1):
        yield f"skew-{skew}", .28, 1.30, 15, 0, skew, {}
    for pct in (25, 50, 150, 200, 300):
        yield f"ramp-{pct}", .28, 1.30, 15, 0, 0, dict(wall_transition_length=f"{pct}%")
    for pct in (65, 75, 90, 95):
        yield f"minimum-{pct}", .28, 1.30, 15, 0, 0, dict(
            min_bead_width=f"{pct}%", initial_layer_min_bead_width=f"{pct}%")
    yield "regular", .28, 1.30, 15, 0, 0, dict(precise_outer_wall=0)
    yield "one-loop", .28, .98, 15, 0, 0, dict(wall_loops=1)
    yield "mixed", .28, 1.45, 15, 0, 0, dict(outer_wall_line_width=.45, inner_wall_line_width=.42)


def rib(a, b, length, angle, skew):
    # Rotate about the rib midpoint. The CLI translates the bounding box
    # center to a different position, so record the actual center as well.
    c, s = math.cos(math.radians(angle)), math.sin(math.radians(angle))

    def point(x, y):
        return 30+x*c-y*s, 30+x*s+y*c

    l = length/2
    shape = [point(-l, -a/2), point(l, skew-b/2), point(l, skew+b/2), point(-l, a/2)]
    center = [(min(axis)+max(axis))/2 for axis in zip(*shape)]
    return loft([[(*p, z) for p in shape] for z in [0, 2]], point(0, skew/2)), center


def sample(layers, center, length, angle):
    c, s = math.cos(math.radians(angle)), math.sin(math.radians(angle))
    stations = [length*i/20 for i in range(-9, 10)]
    if len(layers) != 10:
        raise ValueError(f"Expected 10 layers, found {len(layers)}")
    result, totals = [], Counter()
    for layer in layers:
        transverse = [[] for _ in stations]
        for (role, width, _, e), segment in zip(layer.beads, layer.segments, strict=True):
            totals[role] += e
            lo, hi = sorted((x-center[0])*c + (y-center[1])*s for x, y in segment)
            for i, t in enumerate(stations):
                if lo <= t < hi:
                    transverse[i].append((role, width))
        if not all(transverse):
            raise ValueError(f"Missing extrusion at a station on layer Z={layer.z}")
        result.extend(sorted(v) for v in transverse)
    return result, totals


def measure(actual, expected):
    (ours, feed), (theirs, target) = actual, expected
    # Count and role must match at each station before comparing widths.
    differences = [max((abs(x-y) if r == s else math.inf for (r, x), (s, y)
                        in zip(a, b)), default=0.) if len(a) == len(b) else math.inf
                   for a, b in zip(ours, theirs, strict=True)]
    relative = abs(feed.total()/target.total()-1)*100
    by_role = sum(abs(feed[r]-target[r]) for r in feed.keys() | target.keys())/target.total()*100
    return sum(map(math.isfinite, differences)), sum(d <= .01 for d in differences), relative, by_role


def run(args):
    common = json.loads(Path("examples/material.json").read_text()) | dict(
        filament_shrink="100%", filament_shrinkage_compensation_z="100%", initial_layer_line_width=.4)
    programs = [args.inspect.resolve()]
    if args.baseline:
        programs.insert(0, args.baseline.resolve())
    elapsed = [[] for _ in range(len(programs)+1)]
    scores = [[] for _ in programs]
    print("case    count/role   width<=0.01   E_diff%   role_L1%  ms   (reference last)")
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        folder = Path(tmp).resolve()
        fixture, profile = folder/"wedge.stl", folder/"profile.json"
        for label, a, b, length, angle, skew, overrides in cases():
            model, center = rib(a, b, length, angle, skew)
            placed, paint_flags = fixture, []
            if args.paint:
                from paint_benchmark import annotation, project
                # Same two facets on the long side in each slicer. Rebase
                # around the build item, preserving the original orientation.
                placed, labels = folder/"wedge.3mf", folder/"paint.json"
                model = [[(x-center[0], y-center[1], z) for x, y, z in face] for face in model]
                mark = {2: 4, 3: 4}
                project(placed, model, [], 0, paint=mark)
                labels.write_text(annotation(model, mark))
                paint_flags = ["--seam-paint", labels, "--position-x=100", "--position-y=100"]
                center = [100, 100]
            save(fixture, model)
            settings = common | overrides
            profile.write_text(json.dumps(settings))
            times = []
            for _ in range(args.repeats):
                ref = reference(args.orca.resolve(), placed, "arachne", folder, timings=times,
                                overrides=settings | dict(slow_down_for_layer_cooling=0))
            elapsed[-1].append(median(times))
            target = sample(ref, [100, 100], length, angle)
            columns = []
            for i, program in enumerate(programs):
                previous, times = None, []
                for _ in range(args.repeats):
                    start = time.perf_counter()
                    text = subprocess.run([program, fixture, "--profile", profile, *paint_flags], check=True,
                                          text=True, capture_output=True).stdout
                    times.append(1000*(time.perf_counter()-start))
                    if previous is not None and text != previous:
                        raise ValueError(f"{label} changed between runs")
                    previous = text
                elapsed[i].append(median(times))
                measured = sample(parse(text, False), center, length, angle)
                score = measure(measured, target)
                scores[i].append(score)
                columns.append("%3d %3d %8.4f %8.4f %6.2f" % (*score, median(times)))
            print(f"{label:14}", " | ".join(columns), f"| {elapsed[-1][-1]:6.2f}", flush=True)
    for program, results, ms in zip(programs, scores, elapsed):
        count, width, total, roles = zip(*results)
        passed = sum(e <= 1 and w == 190 and r <= 2 for _, w, e, r in results)
        print(f"{program.name} count_roles={sum(count)} widths={sum(width)}/{190*len(results)} "
              f"median_E={median(total):.4f}% median_role_L1={median(roles):.4f}% "
              f"passed={passed}/{len(results)} median_ms={median(ms):.2f}/{median(elapsed[-1]):.2f}")
    if args.strict and passed != len(results):
        raise SystemExit(1)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("orca", type=Path)
    cli.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    cli.add_argument("--baseline", type=Path)
    cli.add_argument("--repeats", type=int, default=1)
    cli.add_argument("--paint", action="store_true", help="Enforce one long side of each tapered rib")
    cli.add_argument("--strict", action="store_true")
    args = cli.parse_args()
    if args.repeats < 1:
        cli.error("--repeats must be positive")
    check_version(args.orca.resolve())
    run(args)
