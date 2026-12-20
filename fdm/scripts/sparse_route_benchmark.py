"""Measure the order and direction of sparse paths and the gaps between them."""
import argparse
from collections import Counter
from dataclasses import dataclass
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time

from bridge_support_benchmark import check_version
from compare_reference import VOIDS, crosses, parse
from conical_benchmark import center, deviation
from frame_wipe_benchmark import cases as wipe_cases, measure, matches
from infill_benchmark import ROLE, sparse
from reference_suite import pair


@dataclass
class LayerRoute:
    tips: list
    gap: float
    segments: list


def routes(code, orca, frame):
    layers = parse(code, orca)
    if len(layers) != (10 if frame else 20):
        raise ValueError("Unexpected layer count")
    origin = center(layers)
    result = []
    for i, layer in enumerate(layers, 1):
        if abs(layer.z - .2*i) > .00001:
            raise ValueError("Unexpected height")
        edges = sparse(layer, origin)
        if not edges:
            raise ValueError(f"No sparse strokes on layer {i}")
        # Measure from the last deposition, before detours or wipes.
        wall = layer.walls[-1]
        previous = (wall[0]-origin[0], wall[1]-origin[1])
        tips = []
        gap = 0.
        for a, b in edges:
            if frame and crosses(a, b, VOIDS["hole"][0]):
                raise ValueError("Infill crosses the bore")
            if not tips or a != previous:
                gap += math.dist(previous, a)
                tips.extend([a, b])
            else:
                tips[-1] = b
            previous = b
        result.append(LayerRoute(tips, gap, edges))
    return result, sum(layer.travel for layer in layers)


def same(a, b):
    return len(a.tips) == len(b.tips) and all(
        math.dist(x, y) <= .025 for x, y in zip(a.tips, b.tips))


def check_edges(now, old):
    # Reversing a path can retain the other endpoint of a segment under
    # the 0.001 mm per-axis export threshold. Verify any residual edges
    # in both directions. Count only exactly equal multisets as identical.
    def canonical(route):
        return Counter((min(a, b), max(a, b)) for a, b in route.segments)
    identical = 0
    worst = 0.
    for i, (a, b) in enumerate(zip(now, old, strict=True), 1):
        left, right = canonical(a), canonical(b)
        if left == right:
            identical += 1
            continue
        x, y = list((left-right).elements()), list((right-left).elements())
        if not x or not y:
            raise ValueError(f"Unmatched extrusion on layer {i}")
        worst = max(worst, deviation(x, y), deviation(y, x))
        if worst > .00142:
            raise ValueError(f"Deposited segments changed on layer {i} by {worst:.6f} mm")
    return identical, worst


def cases(args):
    if args.models:
        for pattern in ("rectilinear", "grid", "triangles", "cubic", "gyroid",
                        "honeycomb", "3dhoneycomb", "crosshatch"):
            for density in (15, 30, 45):
                yield dict(sparse_infill_pattern=pattern, sparse_infill_density=f"{density}%",
                           infill_anchor_max=0, infill_direction=17, reduce_crossing_wall=0,
                           retraction_length=0, wipe=0)
    elif args.sweep:
        yield from wipe_cases(True)
    else:
        for density in range(10, 31):
            yield dict(sparse_infill_pattern="gyroid", sparse_infill_density=f"{density}%")


def run(args):
    check_version(args.orca.resolve())
    profile = json.loads(Path("examples/frame_wipe.json").read_text())
    model = "process" if args.models else "hole"
    identical = worst = 0
    total = passed = layers = matched = old_matched = 0
    rust_gap = ref_gap = old_gap = 0.
    times, other, old_times = [], [], []
    total_travel = ref_travel = prior_travel = 0.
    print("pattern density paths_R/O same_order_layers all_layers gaps_mm_R/O travel_mm_R/O wipe_match CLI_ms_R/O"
          + (" old_same_order_layers old_gap_mm old_travel_mm old_CLI_ms" if args.baseline else ""))
    for case in cases(args):
        config = profile | case
        (code, ref), (t, u) = pair(args.orca.resolve(), args.inspect.resolve(), model, config, args.repeats)
        times.append(t)
        other.append(u)
        a, travel = routes(code, False, not args.models)
        b, oracle = routes(ref, True, not args.models)
        total_travel += travel
        ref_travel += oracle
        wipe = None
        if not args.models:
            current, expected = measure(code, False), measure(ref, True)
            if current.crossings:
                raise ValueError("Travel crossed the bore")
            wipe = matches(current, expected)
        equal = sum(map(same, a, b))
        x, y = (sum(l.gap for l in ls) for ls in (a, b))
        n, m = (sum(len(l.tips)//2 for l in ls) for ls in (a, b))
        rust_gap += x
        ref_gap += y
        total += 1
        passed += equal == len(a) and wipe is not False
        layers += len(a)
        matched += equal
        prior = ""
        if args.baseline:
            with tempfile.TemporaryDirectory() as d:
                path = Path(d)/"profile.json"
                path.write_text(json.dumps(config))
                old_ms = []
                for _ in range(args.repeats):
                    start = time.perf_counter()
                    before = subprocess.run([args.baseline, f"fixtures/{model}.stl", "--profile", path],
                                            check=True, capture_output=True, text=True).stdout
                    old_ms.append(1000*(time.perf_counter()-start))
            old_times.append(median(old_ms))
            old, before_xy = routes(before, False, not args.models)
            prior_travel += before_xy
            exact, dev = check_edges(a, old)
            identical += exact
            worst = max(worst, dev)
            count = sum(map(same, old, b))
            gap = sum(l.gap for l in old)
            old_matched += count
            old_gap += gap
            prior = f"{count} {gap:.4f} {before_xy:.4f} {old_times[-1]:.2f}"
        print(case["sparse_infill_pattern"], case["sparse_infill_density"], f"{n}/{m}",
              equal, len(a), f"{x:.4f}/{y:.4f}", f"{travel:.4f}/{oracle:.4f}", "-" if wipe is None else int(wipe),
              f"{t:.2f}/{u:.2f}", prior, flush=True)
    print(f"pass={passed}/{total} matched_layers={matched}/{layers} "
          f"gaps_mm={rust_gap:.3f}/{ref_gap:.3f} travel_mm={total_travel:.3f}/{ref_travel:.3f} "
          f"median_ms={median(times):.2f}/{median(other):.2f}")
    if args.baseline:
        print(f"prior_matched_layers={old_matched}/{layers} prior_gap_mm={old_gap:.3f} "
              f"gap_change={100*(rust_gap/old_gap-1):+.2f}% prior_travel_mm={prior_travel:.3f} "
              f"travel_change={100*(total_travel/prior_travel-1):+.2f}% prior_ms={median(old_times):.2f} "
              f"identical_edges={identical}/{layers} max_shift_mm={worst:.6f}")
    if args.strict and passed != total:
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--strict", action="store_true")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--sweep", action="store_true", help="Eight patterns on the square frame")
    group.add_argument("--models", action="store_true", help="Unanchored paths on the 30 mm cube footprint")
    run(parser.parse_args())
