"""Compare narrow solid beads beside L and T arms in actual exported G-code."""
import argparse
from collections import Counter
import json
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time

from bridge_support_benchmark import check_version
from compare_reference import parse
from concave_benchmark import model
from concave_clearance import check
from fixtures import save
from reference_suite import reference


def shoulders(layers, shift, shape, arm):
    # The arm is vertical. Inspect the two horizontal solid layers and
    # measure the bead crossing the middle of each projecting shoulder.
    # A regular raster spans the arm too, so require both endpoints on
    # the projecting side. This selects independently of the line width.
    if len(layers) != 10:
        raise ValueError("Expected 10 layers")
    lo = 10 if shape == "L" else 17-arm/2
    spans = [(lo+arm, 24)]
    if lo > 10:
        spans.append((10, lo))
    rows = {}
    for i in (2, 8):
        layer = layers[i]
        # A recovered line can connect to a loop at the arm, while its
        # outer tip is free. Exclude turns belonging to the main raster.
        # A closed loop can start at the outer corner. Its first and
        # last segments touch there even if they are far apart in G-code.
        solid = [(bead, segment) for bead, segment in zip(layer.beads, layer.segments, strict=True)
                 if bead[0] == "Internal solid infill"]
        degree = Counter(point for _, segment in solid for point in segment)
        for bead, segment in solid:
            _, width, length, _ = bead
            (x, y), (u, v) = segment
            if abs(y-v) > .02:
                continue
            left, right = min(x, u)-shift, max(x, u)-shift
            for side, (a, b) in enumerate(spans):
                mid = (a+b)/2
                if not a-.2 < left <= mid < right < b+.2:
                    continue
                outer_first = (x > u) == (side == 0)
                if degree[segment[0 if outer_first else 1]] != 1:
                    continue
                rows.setdefault((i, side), []).append(((y+v)/2-shift, width, length))
    return rows


def arms(layers, shift, shape, arm):
    """Sample each free arm 2 mm in from its cap in both scan directions."""
    probes = [(0, 22), (1, 22)]
    if shape == "T":
        probes.append((0, 12))
    rows = crossings(layers, shift, probes, (1, 2, 7, 8))
    if shift and len(rows) != len(probes)*4:
        raise ValueError(f"Missing reference lines on {shape}-{arm}")
    return rows


def stem(layers, shift, shape, arm):
    """Sample the long solid lines beyond a T junction, including side beads."""
    rows = crossings(layers, shift, [(1, 19)], (1, 7))
    # Layer 8 may use bridge flow. Layer 2 must always have solid fill.
    if shift and (1, 1, 19) not in rows:
        raise ValueError(f"Missing reference stem on {shape}-{arm}")
    return rows


def crossings(layers, shift, probes, indices):
    if len(layers) != 10:
        raise ValueError("Expected 10 layers")
    rows = {}
    for i in indices:
        layer = layers[i]
        for (role, width, _, _), (a, b) in zip(layer.beads, layer.segments, strict=True):
            if role != "Internal solid infill":
                continue
            for axis, point in probes:
                x, u = a[axis]-shift, b[axis]-shift
                if min(x, u) <= point < max(x, u):
                    y, v = a[1-axis]-shift, b[1-axis]-shift
                    pos = y+(v-y)*(point-x)/(u-x)
                    rows.setdefault((i, axis, point), []).append((pos, width))
    return rows


def compare(actual, target):
    matched = count = 0
    worst = [0., 0., 0.]
    for key in actual.keys() | target.keys():
        ours, theirs = sorted(actual.get(key, [])), sorted(target.get(key, []))
        count += max(len(ours), len(theirs))
        for a, b in zip(ours, theirs):
            errors = [abs(x-y) for x, y in zip(a, b)]
            for i, d in enumerate(errors):
                worst[i] = max(worst[i], d)
            matched += all(d <= tol for d, tol in zip(errors, (.01, .005, .1)))
    return matched, count, *worst


def run(args):
    common = json.loads(Path("examples/material.json").read_text()) | dict(
        filament_shrink="100%", filament_shrinkage_compensation_z="100%")
    common["solid_infill_direction"] = args.angle
    programs = [args.inspect] if not args.baseline else [args.baseline, args.inspect]
    results = [[] for _ in programs]
    elapsed = [[] for _ in programs]
    reference_ms = []
    measure = stem if args.stem else arms if args.arms else shoulders
    widths = ([i/20 for i in range(38, 57)] + [2.12, 2.13, 2.53, 2.54, 2.81, 2.82, 2.83]
              if args.arms else [i/20 for i in range(56, 108)])
    print("case  matched/max  max_pos  max_dW" + ("" if measure != shoulders else "  max_dLength") + "  E_diff%")
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        folder = Path(tmp).resolve()
        fixture, profile = folder/"part.stl", folder/"profile.json"
        profile.write_text(json.dumps(common))
        for shape in (("T",) if args.stem else ("L", "T")):
            for arm in sorted(widths):
                save(fixture, model(shape, arm))
                times = []
                for _ in range(args.repeats):
                    ref = reference(args.orca.resolve(), fixture, "arachne", folder, timings=times,
                                    overrides=common | dict(slow_down_for_layer_cooling=0))
                reference_ms.append(median(times))
                target = measure(ref, 83, shape, arm)
                total = sum(e for l in ref for _, _, _, e in l.beads)
                cols = []
                for i, program in enumerate(programs):
                    times, previous = [], None
                    for _ in range(args.repeats):
                        start = time.perf_counter()
                        output = subprocess.run([program, fixture, "--profile", profile], check=True,
                                                text=True, capture_output=True).stdout
                        times.append(1000*(time.perf_counter()-start))
                        if previous is not None and previous != output:
                            raise ValueError(f"{shape}-{arm} changed between runs")
                        previous = output
                    elapsed[i].append(median(times))
                    layers = parse(output, False)
                    check(layers, shape, arm)
                    feed = sum(e for l in layers for _, _, _, e in l.beads)
                    score = (*compare(measure(layers, 0, shape, arm), target),
                             abs(feed/total-1)*100)
                    results[i].append(score)
                    if measure != shoulders:
                        cols.append("%2d/%2d %8.4f %7.4f %8.4f" % (*score[:4], score[5]))
                    else:
                        cols.append("%2d/%2d %8.4f %7.4f %8.4f %8.4f" % score)
                print(f"{shape}-{arm:.2f}", " | ".join(cols), flush=True)
    for program, scores, times in zip(programs, results, elapsed):
        matched, count, dy, dw, dl, errors = zip(*scores)
        passed = sum(m == n for m, n in zip(matched, count))
        lengths = "" if measure != shoulders else f"max_dLength={max(dl):.4f} "
        print(f"{program.name} beads={sum(matched)}/{sum(count)} "
              f"max_pos={max(dy):.4f} max_dW={max(dw):.4f} {lengths}"
              f"median_E={median(errors):.4f}% max_E={max(errors):.4f}% "
              f"E_within_1%={sum(e <= 1 for e in errors)}/{len(errors)} passed={passed}/{len(scores)} "
              f"median_ms={median(times):.2f}/{median(reference_ms):.2f}")
    if args.strict and (passed != len(scores) or not sum(count) or max(errors) > 1):
        raise SystemExit(1)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("orca", type=Path)
    cli.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    cli.add_argument("--baseline", type=Path)
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--stem", action="store_true", help="compare longitudinal lines in the T stem")
    mode.add_argument("--arms", action="store_true", help="compare all terminal bead crossings on narrow arms")
    cli.add_argument("--angle", type=int, default=0, help="solid infill direction for --arms")
    cli.add_argument("--repeats", type=int, default=1)
    cli.add_argument("--strict", action="store_true")
    args = cli.parse_args()
    if args.repeats < 1:
        cli.error("--repeats must be positive")
    if args.angle and not args.arms:
        cli.error("--angle requires --arms")
    check_version(args.orca.resolve())
    run(args)
