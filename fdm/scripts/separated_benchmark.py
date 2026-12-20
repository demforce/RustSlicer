"""Measure per-body infill phase and extrusion against OrcaSlicer 2.5.4."""
import argparse
import json
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from conical_benchmark import slice_pair
from infill_benchmark import PATTERNS, ROLE
from plane_benchmark import PATTERNS as CURVES, compare
from wall_benchmark import filament


def cases(mode):
    base = json.loads(Path("examples/separated_infills.json").read_text())
    if mode == "shells":
        for depth in range(1, 6):
            for walls, outer, inner in ((1, .4, .4), (2, .4, .4), (3, .4, .4),
                                        (1, .48, .4), (2, .4, .48)):
                yield f"{depth}_{walls}_{outer}_{inner}", "arch-0", ROLE, base | dict(
                    bottom_shell_layers=depth, wall_loops=walls, outer_wall_line_width=outer,
                    inner_wall_line_width=inner, sparse_infill_pattern="alignedrectilinear",
                    sparse_infill_density="32%", infill_direction=0)
        return
    for pattern in PATTERNS + CURVES + ("concentric",):
        opts = base | dict(sparse_infill_pattern=pattern)
        if mode == "timings":
            if pattern in ("grid", "cubic", "hilbertcurve", "archimedeanchords"):
                for separate in (0, 1):
                    yield f"{pattern}_{separate}", "order-large", ROLE, opts | dict(
                        separated_infills=separate)
        elif mode == "shapes":
            for name in ("order-scatter", "body-nested", "body-arch", "arch-0"):
                yield f"{pattern}_{name}", name, ROLE, opts
        elif mode == "interactions":
            for label, change in (
                ("anchor", dict(infill_anchor_max=20)),
                ("double", dict(fill_multiline=2)),
                ("triple", dict(fill_multiline=3, sparse_infill_smooth_factor="75%")),
                ("rotate", dict(sparse_infill_rotate_template="0,17,40")),
                ("combine", dict(infill_combination=1)),
            ):
                yield f"{pattern}_{label}", "islands", ROLE, opts | change
        elif mode == "surfaces":
            if pattern in CURVES:
                for scope in ("each_surface", "each_model", "each_assembly"):
                    for key, role in (("internal_solid_infill", "Internal solid infill"),
                                      ("top_surface", "Top surface"), ("bottom_surface", "Bottom surface")):
                        yield f"{pattern}_{key}_{scope}", "islands", role, opts | {
                            key+"_pattern": pattern, "center_of_surface_pattern": scope,
                            "solid_infill_direction": 30}
        else:
            for angle in (0, 30):
                for separate in (0, 1):
                    yield f"{pattern}_{angle}_{separate}", "islands", ROLE, opts | dict(
                        infill_direction=angle, separated_infills=separate)


def run(orca, inspect, mode, strict=False, scenarios=cases):
    timed = mode == "timings"
    print("case role E_mm [Rust/Orca]", "median_ms" if timed else "max_width_mm max_XY max_E geometry")
    passed = matched = total = 0
    for label, name, role, opts in scenarios(mode):
        rust, ref, times, timings = slice_pair(orca, inspect, name, "arachne", opts,
                                               repeats=5 if timed else 1)
        total += 1
        pair = f"{filament(rust, role):.5f}/{filament(ref, role):.5f}"
        if timed:
            print(label, role, pair, f"{median(times):.3f}/{median(timings):.3f}", flush=True)
            continue
        try:
            w, xy, e, aligned = compare(rust, ref, role, label, True)
        except ValueError as error:
            print(label, role, pair, "outside", error, flush=True)
            continue
        ok = w <= .001 and max(xy, e) <= .02
        passed += ok
        matched += aligned
        print(label, role, pair, f"{w:.5f}", f"{xy:.3%}", f"{e:.3%}",
              "yes" if aligned else "no", "ok" if ok else "outside", flush=True)
    if not timed:
        print(f"{passed}/{total} within 2% XY and E, 0.001 mm width on every layer")
        print(f"{matched}/{total} within 0.02 mm on sampled paths after aligning the assembly")
        if strict and min(passed, matched) != total:
            raise ValueError("Infill outside tolerance")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--strict", action="store_true")
    group = parser.add_mutually_exclusive_group()
    for mode in ("interactions", "surfaces", "shapes", "shells", "timings"):
        group.add_argument("--"+mode, dest="mode", action="store_const", const=mode)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    run(args.orca.resolve(), args.inspect.resolve(), args.mode or "islands", args.strict)
