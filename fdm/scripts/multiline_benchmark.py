"""Measure grouped sparse infill against the OrcaSlicer 2.5.4 CLI."""
import argparse
import json
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from conical_benchmark import center, deviation, slice_pair
from infill_benchmark import PATTERNS, ROLE, chains, check_voids, compare, sparse
from wall_benchmark import filament


def cases(mode):
    base = json.loads(Path("examples/anchors.json").read_text())
    for pattern in PATTERNS + ("concentric",):
        profile = base | dict(sparse_infill_pattern=pattern)
        if mode == "timings":
            yield pattern, "process", profile | dict(fill_multiline=2, infill_direction=30)
        elif mode == "shapes":
            for fixture in ("nested", "hole", "bracket", "cylinder", "process", "terrace"):
                for n, angle, limit in ((2, 30, 0), (3, 0, 20)):
                    yield f"{pattern}_{fixture}_{n}", fixture, profile | dict(
                        fill_multiline=n, infill_direction=angle, infill_anchor_max=limit)
        else:
            for n in (2, 3):
                for angle in (0, 45):
                    yield f"{pattern}_{n}_{angle}", "cube", profile | dict(
                        fill_multiline=n, infill_direction=angle,
                        infill_anchor_max=20 if mode == "anchors" else 0)


def rings():
    base = json.loads(Path("examples/anchors.json").read_text())
    for name in ("cube", "process", "hole", "cylinder", "nested", "bracket", "terrace"):
        for density in (15, 20, 35, 70):
            yield f"{name}_{density}", name, base | dict(
                sparse_infill_pattern="concentric", sparse_infill_density=f"{density}%",
                fill_multiline=1, infill_anchor_max=0, infill_direction=0)


def smoothed_cases(mode):
    base = json.loads(Path("examples/anchors.json").read_text())
    for pattern in ("grid", "triangles", "tri-hexagon", "cubic", "concentric"):
        options = base | dict(sparse_infill_pattern=pattern, sparse_infill_smooth_factor="100%",
                              fill_multiline=2, infill_direction=30)
        if mode == "timings":
            yield pattern, "process", options
            if pattern == "cubic":
                yield "cubic_dense", "nested", options | dict(
                    infill_direction=17, sparse_infill_density="95%", infill_anchor_max=0)
        elif mode == "shapes":
            for name in ("nested", "hole", "bracket", "cylinder", "process", "terrace"):
                for n in ((1, 2, 3) if pattern == "concentric" else (2, 3)):
                    yield f"{pattern}_{name}_{n}", name, options | dict(
                        fill_multiline=n, infill_anchor_max=0)
        else:
            for n in ((1, 2, 3) if pattern == "concentric" else (2, 3)):
                for percent, angle, resolution in ((25, 0, .001), (50, 0, .001), (100, 0, .001),
                                                    (100, 45, .001), (100, 0, .01), (100, 0, .025)):
                    yield f"{pattern}_{n}_{percent}_{angle}_{resolution}", "cube", options | dict(
                        fill_multiline=n, infill_direction=angle, resolution=resolution,
                        infill_anchor_max=20 if mode == "anchors" else 0,
                        sparse_infill_smooth_factor=f"{percent}%")


def run(orca, inspect, mode, strict=False, smooth=False):
    count = passed = same = matched = 0
    timed = mode == "timings"
    geometry = mode in ("cube", "anchors")
    print("case sparse_E_mm total_travel_mm chains [Rust/Orca]",
          "median_ms" if timed else "max_width_mm max_XY max_E max_point_mm")
    suite = smoothed_cases if smooth else cases
    for label, name, options in (rings() if mode == "rings" else suite(mode)):
        rust, ref, times, timings = slice_pair(orca, inspect, name, "arachne", options,
                                                repeats=5 if timed else 1)
        count += 1
        u, v = [list(map(chains, job)) for job in (rust, ref)]
        same += u == v
        totals = (f"{filament(rust, ROLE):.5f}/{filament(ref, ROLE):.5f}",
                  f"{sum(l.travel for l in rust):.3f}/{sum(l.travel for l in ref):.3f}",
                  f"{sum(u)}/{sum(v)}")
        if timed:
            print(label, *totals, f"{median(times):.3f}/{median(timings):.3f}", flush=True)
            continue
        try:
            _, width, xy, e, _, _ = compare(rust, ref, False, 0)
        except ValueError as error:
            print(label, *totals, "outside", error, flush=True)
            continue
        dev = 0.
        if geometry:
            # Closed cells, curved rows and short stitches can be subdivided
            # differently. Compare positions in both directions.
            a, b = center(rust), center(ref)
            for x, y in zip(rust, ref, strict=True):
                left, right = sparse(x, a), sparse(y, b)
                if left:
                    dev = max(dev, deviation(left, right), deviation(right, left))
            matched += dev <= .02
        ok = width <= .001 and max(xy, e) <= .02
        passed += ok
        print(label, *totals, f"{width:.5f}", f"{xy:.3%}", f"{e:.3%}",
              f"{dev:.5f}" if geometry else "-", "ok" if ok else "outside", flush=True)
    if not timed:
        print(f"{same}/{count} matching path counts on every layer")
        if geometry:
            print(f"{matched}/{count} within 0.02 mm including stitches and anchors")
        print(f"{passed}/{count} within 2% XY and E, 0.001 mm width on every layer")
        if strict and passed != count:
            raise ValueError("Multiline infill outside tolerance")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--strict", action="store_true", help="fail on any width, XY or E mismatch")
    parser.add_argument("--smooth", action="store_true", help="measure sparse corner smoothing")
    group = parser.add_mutually_exclusive_group()
    for mode in ("anchors", "shapes", "timings", "voids"):
        group.add_argument("--"+mode, dest="mode", action="store_const", const=mode)
    group.add_argument("--rings", dest="mode", action="store_const", const="rings",
                       help="compare single concentric lines without smoothing")
    args = parser.parse_args()
    if args.mode == "rings" and args.smooth:
        parser.error("--rings checks the unsmoothed baseline")
    if args.mode == "voids":
        check_voids(args.inspect.resolve(), multiline=True, smooth=args.smooth)
    else:
        check_version(args.orca.resolve())
        run(args.orca.resolve(), args.inspect.resolve(), args.mode or "cube", args.strict, args.smooth)
