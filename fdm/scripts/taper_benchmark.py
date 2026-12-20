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


def zero_cases():
    # Keep one copy of each rib when replacing the transition length.
    for name, a, b, length, angle, skew, settings in cases():
        if "wall_transition_length" not in settings:
            yield name, a, b, length, angle, skew, settings | dict(wall_transition_length="0%")
    for loops, a, b in [(2, .28, .8), (2, .28, 1.3), (2, .28, 1.65), (2, .8, 1.35),
                        (2, 1.2, 1.35), (2, 1.2, 1.65), (3, .28, 1.85), (3, .28, 2.1),
                        (3, .28, 2.3), (3, .65, 2.4), (4, .28, 3.15)]:
        for length in (12, 20, 30):
            yield f"{loops}-{a}-{b}-{length}", a, b, length, 0, 0, dict(
                wall_loops=loops, wall_transition_length="0%")


def wide_cases():
    # Include the steepest tapers to exercise both sides of the
    # transition angle, including isolated odd beads.
    for loops, ends in [
            (2, [1.9, 2.1, 2.35, 2.5]),
            (3, [1.9, 2.1, 2.35, 2.5, 2.8, 3.15]),
            (4, [2.35, 2.5, 2.8, 3.15, 3.5, 4.0]),
            (5, [3.15, 3.5, 4.0, 4.5]),
            (6, [4.0, 4.5])]:
        for a in (.28, .75, 1.25, 1.65):
            for b in ends:
                yield f"n{loops}-{a}-{b}", a, b, 20, 0, 0, dict(wall_loops=loops)
    for loops, a, b in [(3, .28, 2.4), (4, .28, 3.15), (4, 1.3, 3.15), (5, 1.2, 3.8),
                        (6, 2., 4.5), (3, .28, 1.9), (3, 1.25, 2.2)]:
        for count in (1, 2, 3, 4, 5, 8, 10):
            yield f"d{count}-{a}-{b}", a, b, 20, 0, 0, dict(
                wall_loops=loops, wall_distribution_count=count)
    for loops, b in [(3, 2.4), (4, 3.15), (2, 2.5)]:
        for angle in (15, 37, 90, 125, 180, 239, 307):
            yield f"r{loops}-{angle}", .28, b, 20, angle, 0, dict(wall_loops=loops)


def precision_cases():
    for resolution in (.005, .05, .1, .25, .4, .45, .5):
        for deviation in (.005, .01, .015, .02, .025, .04, .05):
            yield f"t{resolution}-{deviation}", .28, 3.15, 20, 0, 0, dict(
                wall_loops=4, wall_distribution_count=3,
                wall_maximum_resolution=resolution, wall_maximum_deviation=deviation)


def thickness_cases():
    for count in (3, 4, 5, 8):
        for delta in (0, .001, -.001, .005, -.005, .01, -.01, .05, -.05, .1, -.1):
            yield f"c{count}-{delta}", .28, 3.15 + delta, 20, 0, 0, dict(
                wall_loops=4, wall_distribution_count=count)


def gap_cases():
    # Keep full slots, clipped tips and nested inner walls in one sweep.
    for loops in (1, 2, 3):
        for a, b in [(.9, 1.46), (.65, 1.6), (.85, 1.7), (.95, 1.85), (.85, 2.),
                     (.95, 2.1), (.95, 2.2), (.85, 2.3), (.95, 2.5), (.95, 2.8), (1.6, 2.4)]:
            yield f"n{loops}-{a}-{b}", a, b, 15, 0, 0, dict(wall_loops=loops)
        for precise in (0, 1):
            a = 1. + (loops - 1)*.714
            yield f"p{loops}-{precise}", a, a+.1, 15, 0, 0, dict(
                wall_loops=loops, precise_outer_wall=precise)
    for length in (10, 15, 20):
        for a, b in [(.65, 1.), (.7, 1.03), (.735, 1.08), (.76, 1.1), (.78, 1.2),
                     (.79, 1.2), (.8, 1.1), (.804, 1.06), (.95, 1.1), (1.08, 1.1)]:
            yield f"s{length}-{a}", a, b, length, 0, 0, {}
    for a, b in [(1., 1.1), (1.1, 1.), (.8, 1.1), (.75, 1.1)]:
        for angle in (0, 15, 37, 75, 89, 90, 91, 105, 155, 180, 210, 270, 330):
            yield f"r{a}-{angle}", a, b, 15, angle, 0, {}
    for skew in (.2, .5, 1., 1.5, 2.):
        yield f"k{skew}", .95, 1.1, 15, 0, skew, {}
    for cutoff in (3., 3.5, 4.1):
        yield f"f3-{cutoff}", .95, 2.8, 15, 0, 0, dict(wall_loops=3, filter_out_gap_fill=cutoff)
    for cutoff in (14.19, 14.21):
        yield f"f1-{cutoff}", .95, 1.1, 15, 0, 0, dict(filter_out_gap_fill=cutoff)


def measure_gaps(actual, expected):
    # Compare every gap segment, allowing reversal and a translation
    # of the whole object. Include other roles in the filament check.
    def segments(layer, totals):
        x, y, u, v = layer.bounds()
        result = []
        for (role, width, _, e), segment in zip(layer.beads, layer.segments, strict=True):
            totals[role] += e
            if role == "Gap infill":
                a, b = sorted((i-(x+u)/2, j-(y+v)/2) for i, j in segment)
                result.append((a, b, width))
        return sorted(result)

    if len(actual) != 10 or len(expected) != 10:
        raise ValueError("Expected 10 layers")
    feed, target = Counter(), Counter()
    count = matched = 0
    for layer, ref in zip(actual, expected, strict=True):
        if abs(layer.z-ref.z) > 1e-5:
            raise ValueError("Layer height mismatch")
        a, b = segments(layer, feed), segments(ref, target)
        if len(a) == len(b):
            count += 1
            matched += all(max(math.dist(p, q), math.dist(r, s), abs(w-v)) <= .001
                           for (p, r, w), (q, s, v) in zip(a, b))
    gap = target["Gap infill"]
    gap_error = abs(feed["Gap infill"]-gap)*100/gap if gap else (100. if feed["Gap infill"] else 0.)
    total = abs(feed.total()/target.total()-1)*100
    roles = sum(abs(feed[r]-target[r]) for r in feed.keys() | target.keys())/target.total()*100
    return count, matched, total, roles, gap_error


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
        # Keep missing stations as failures, including in an older baseline.
        result.extend(sorted(v) for v in transverse)
    return result, totals


def measure(actual, expected):
    (ours, feed), (theirs, target) = actual, expected
    # Count and role must match at each station before comparing widths.
    differences = [max((abs(x-y) if r == s else math.inf for (r, x), (s, y)
                        in zip(a, b)), default=0.) if a and len(a) == len(b) else math.inf
                   for a, b in zip(ours, theirs, strict=True)]
    relative = abs(feed.total()/target.total()-1)*100
    by_role = sum(abs(feed[r]-target[r]) for r in feed.keys() | target.keys())/target.total()*100
    return sum(map(math.isfinite, differences)), sum(d <= .01 for d in differences), relative, by_role


def run(args):
    common = json.loads(Path("examples/material.json").read_text()) | dict(
        filament_shrink="100%", filament_shrinkage_compensation_z="100%", initial_layer_line_width=.4)
    gaps = args.suite is gap_cases
    if gaps:
        common.update(wall_generator="classic", wall_loops=1, detect_thin_wall=0)
    programs = [args.inspect.resolve()]
    if args.baseline:
        programs.insert(0, args.baseline.resolve())
    elapsed = [[] for _ in range(len(programs)+1)]
    scores = [[] for _ in programs]
    if gaps:
        print("case   layers/count  XY+width<=0.001  E_diff%  role_L1%  gap_E_diff%  ms  (reference last)")
    else:
        print("case    count/role   width<=0.01   E_diff%   role_L1%  ms   (reference last)")
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        folder = Path(tmp).resolve()
        fixture, profile = folder/"wedge.stl", folder/"profile.json"
        for label, a, b, length, angle, skew, overrides in args.suite():
            model, center = rib(a, b, length, angle, skew)
            placed, flags = fixture, []
            if args.arrange:
                # The CLI packs an inflated hull with square joins on
                # its default 200 mm bed. A rotated wedge's padded and
                # bare bounding boxes may have different centers.
                flags = ["--arrange=1"]
                center = [100, 100]
            if args.paint:
                from paint_benchmark import annotation, project
                # Same two facets on the long side in each slicer. Rebase
                # around the build item, preserving the original orientation.
                placed, labels = folder/"wedge.3mf", folder/"paint.json"
                model = [[(x-center[0], y-center[1], z) for x, y, z in face] for face in model]
                mark = {2: 4, 3: 4}
                project(placed, model, [], 0, paint=mark)
                labels.write_text(annotation(model, mark))
                flags = ["--seam-paint", labels, "--position-x=100", "--position-y=100"]
                center = [100, 100]
            save(fixture, model)
            settings = common | overrides
            if args.zero:
                settings["wall_transition_length"] = "0%"
            rust_settings = settings
            if args.arrange:
                rust_settings = settings | dict(printable_area=["0x0", "200x0", "200x200", "0x200"])
            profile.write_text(json.dumps(rust_settings))
            times = []
            for _ in range(args.repeats):
                ref = reference(args.orca.resolve(), placed, common.get("wall_generator", "arachne"),
                                folder, timings=times,
                                overrides=settings | dict(slow_down_for_layer_cooling=0))
            elapsed[-1].append(median(times))
            target = ref if gaps else sample(ref, [100, 100], length, angle)
            columns = []
            for i, program in enumerate(programs):
                previous, times = None, []
                for _ in range(args.repeats):
                    start = time.perf_counter()
                    text = subprocess.run([program, fixture, "--profile", profile, *flags], check=True,
                                          text=True, capture_output=True).stdout
                    times.append(1000*(time.perf_counter()-start))
                    if previous is not None and text != previous:
                        raise ValueError(f"{label} changed between runs")
                    previous = text
                elapsed[i].append(median(times))
                layers = parse(text, False)
                if gaps:
                    score = measure_gaps(layers, target)
                    columns.append("%3d %3d %8.4f %8.4f %8.4f %6.2f" % (*score, median(times)))
                else:
                    score = measure(sample(layers, center, length, angle), target)
                    columns.append("%3d %3d %8.4f %8.4f %6.2f" % (*score, median(times)))
                scores[i].append(score)
            print(f"{label:14}", " | ".join(columns), f"| {elapsed[-1][-1]:6.2f}", flush=True)
    for program, results, ms in zip(programs, scores, elapsed):
        count, width, total, roles, *extra = zip(*results)
        required = 10 if gaps else 190
        passed = sum(e <= 1 and w == required and r <= 2 and (not gaps or g[0] <= 1)
                     for _, w, e, r, *g in results)
        if gaps:
            valid = sum(w == 10 and e <= 1 for w, e in zip(width, extra[0]))
            print(f"{program.name} gaps={valid}/{len(results)} layers={sum(width)}/{10*len(results)}")
        print(f"{program.name} count_roles={sum(count)} widths={sum(width)}/{required*len(results)} "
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
    placement = cli.add_mutually_exclusive_group()
    placement.add_argument("--arrange", action="store_true", help="Match the reference automatic STL placement")
    placement.add_argument("--paint", action="store_true", help="Enforce one long side of each tapered rib")
    suite = cli.add_mutually_exclusive_group()
    cli.set_defaults(suite=cases)
    suite.add_argument("--gaps", dest="suite", action="store_const", const=gap_cases,
                       help="Compare Classic gap segments, widths and material on tapered ribs")
    cli.add_argument("--zero", action="store_true",
                     help="Set coincident Arachne transitions, optionally on the selected suite")
    suite.add_argument("--wide", dest="suite", action="store_const", const=wide_cases,
                       help="Test two to six loops and inner wall distribution")
    suite.add_argument("--precision", dest="suite", action="store_const", const=precision_cases,
                       help="Vary the resolution and deviation limits on a four-wall taper")
    suite.add_argument("--thickness", dest="suite", action="store_const", const=thickness_cases,
                       help="Vary the wide end around 3.15 mm with four distribution counts")
    cli.add_argument("--strict", action="store_true")
    args = cli.parse_args()
    if args.zero and args.suite is gap_cases:
        cli.error("--zero requires Arachne")
    if args.zero and args.suite is cases:
        args.suite = zero_cases
    if args.repeats < 1:
        cli.error("--repeats must be positive")
    check_version(args.orca.resolve())
    run(args)
