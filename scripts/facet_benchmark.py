"""Measure geometry, G-code size and seam placement on the rotating fluted shell."""
import argparse
import json
import math
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from conical_benchmark import center, slice_pair, wall
from seam_benchmark import baseline_run, compare
from wall_benchmark import filament


def measure(job, reference):
    origin, target = center(job), center(reference)
    errors, steps = compare(job, reference, False)
    stroke_count = equal = 0
    worst_xy = worst_e = 0.
    for layer, other in zip(job, reference, strict=True):
        left, right = wall(layer, origin), wall(other, target)
        stroke_count += len(left)
        equal += len(left) == len(right)
        # Compare both ways. Sample each chord near its center as well
        # as at the ends. Use a distance to the finite segment.
        for points, outline in ((left, right), (right, left)):
            segments = [(complex(*a), complex(*b)-complex(*a)) for a, b in outline if a != b]
            for a, b in points:
                for p in (complex(*a), (complex(*a)+complex(*b))/2):
                    best = math.inf
                    for q, d in segments:
                        v = p-q
                        t = (v/d).real
                        best = min(best, abs(v - d * min(1., max(0., t))))
                    worst_xy = max(worst_xy, best)
        worst_e = max(worst_e, abs(filament([layer], "Outer wall") / filament([other], "Outer wall")-1))
    return (stroke_count, equal, len(errors), worst_xy, worst_e, max(errors),
            sum(e <= .4 for e in errors), *steps)


def run(args):
    name = "fluted" if args.original else "fluted-centered"
    opts = json.loads(Path("examples/seams.json").read_text())
    print("build generator seam moves_R/O equal_counts max_XY_mm max_E_pct max_seam_mm "
          "within_0.4_mm max_step_R/O_mm median_ms_R/O")
    failed = []
    for mode in ("arachne", "classic"):
        for position in ("back", "aligned_back", "aligned", "nearest"):
            options = opts | dict(wall_generator=mode, seam_position=position)
            job, ref, times, other = slice_pair(args.orca.resolve(), args.inspect, name, mode,
                                               options, args.repeats)
            results = [("current", job, times)]
            if args.baseline:
                previous, before = baseline_run(args.baseline, name, options, args.repeats)
                results.insert(0, ("baseline", previous, before))
            origin = center(ref)
            if not args.original and math.dist(center(job), origin) > .01:
                raise ValueError(f"Different placements: {center(job)} vs {origin}")
            commands = sum(len(wall(l, origin)) for l in ref)
            for label, model, durations in results:
                moves, equal, n, xy, e, error, close, step, ref_step = measure(model, ref)
                print(f"{label} {mode} {position} {moves}/{commands} {equal}/{n} "
                      f"{xy:.5f} {100*e:.4f} {error:.4f} {close}/{n} "
                      f"{step:.4f}/{ref_step:.4f} {median(durations):.2f}/{median(other):.2f}", flush=True)
                if label == "current" and (xy > .025 or e > .005 or abs(moves - commands) > 2
                                           or (error > .025 and not (args.original and position == "nearest"))
                                           or (position != "nearest" and step > .25)):
                    failed.append((mode, position))
    if args.strict and failed:
        raise SystemExit(f"Outside tolerances: {failed}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--original", action="store_true", help="Use the historical off-center STL")
    parser.add_argument("--strict", action="store_true")
    options = parser.parse_args()
    if options.repeats < 1:
        parser.error("--repeats must be positive")
    check_version(options.orca.resolve())
    run(options)
