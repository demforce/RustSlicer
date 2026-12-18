"""Measure dense face crossings and per-layer deposition on L and T sections."""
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
from fixtures import loft, save
from reference_suite import reference


def cases():
    for shape in ("L", "T"):
        for arm in (3, 3.5, 4, 4.5, 5, 5.25, 5.5, 6, 7):
            yield f"{shape}-{arm}", shape, arm, {}
        for angle in (90, 180, 270):
            yield f"{shape}-scan{angle}", shape, 5, dict(solid_infill_direction=angle)
        for loops in (1, 3):
            yield f"{shape}-walls{loops}", shape, 5, dict(wall_loops=loops)
        yield f"{shape}-classic", shape, 5, dict(wall_generator="classic")
        yield f"{shape}-straight", shape, 5, dict(detect_narrow_internal_solid_infill=0)
        yield f"{shape}-scaled", shape, 5, dict(filament_shrink="96%",
                                              filament_shrinkage_compensation_z="95%")


def model(shape, arm):
    lo = 10 if shape == "L" else 17-arm/2
    hi, step = lo+arm, 10+arm
    outline = [(10, 10), (24, 10), (24, step), (hi, step), (hi, 24), (lo, 24)]
    if lo > 10:
        outline += [(lo, step), (10, step)]
    return loft([[(*p, z) for p in outline] for z in (0, 2)], (lo+arm/2, 10+arm/2))


def sample(layers, settings, shift):
    feed, rows = Counter(), []
    scale = 100/float(settings["filament_shrink"].rstrip("%"))
    for i, layer in enumerate(layers):
        axis = (settings["solid_infill_direction"]//90 + i) % 2
        # Probe near each end and through the center of the original STL.
        # Only probe perpendicular to the actual raster.
        for (role, width, _, e), segment in zip(layer.beads, layer.segments, strict=True):
            feed[i, role] += e
            if role not in ("Bottom surface", "Top surface"):
                continue
            (a, b), (u, v) = ((p[0]-shift,p[1]-shift) if not axis else
                              (p[1]-shift,p[0]-shift) for p in segment)
            for x in (11.5, 17.0, 21.7):
                t = x*scale
                if min(a, u) <= t < max(a, u):
                    rows.append((i, x, b+(v-b)*(t-a)/(u-a), width))
    if not rows or not feed:
        raise ValueError("Missing surface rows")
    return sorted(rows), feed


def compare(actual, target):
    (ours, feed), (theirs, ref) = actual, target
    # Match each crossing at most once, including at the short arm.
    choices = list(ours)
    matched = 0
    for i, x, y, w in theirs:
        for index, (j, t, z, v) in enumerate(choices):
            if (i, x) == (j, t) and abs(y-z) < .02 and abs(w-v) < .01:
                matched += 1
                choices.pop(index)
                break
    delta = abs(feed.total()/ref.total()-1)*100
    l1 = sum(abs(feed[k]-ref[k]) for k in feed.keys() | ref.keys())/ref.total()*100
    return matched, max(len(ours), len(theirs)), delta, l1


def run(args):
    common = json.loads(Path("examples/material.json").read_text()) | dict(
        filament_shrink="100%", filament_shrinkage_compensation_z="100%")
    programs = [args.inspect.resolve()]
    if args.baseline:
        programs.insert(0, args.baseline.resolve())
    elapsed = [[] for _ in range(len(programs)+1)]
    scores = [[] for _ in programs]
    print("case     crossings  E_diff%  layer_role_L1%  ms   (reference last)")
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        folder = Path(tmp).resolve()
        fixture, profile = folder/"part.stl", folder/"profile.json"
        for label, shape, arm, overrides in cases():
            save(fixture, model(shape, arm))
            settings = common | overrides
            profile.write_text(json.dumps(settings))
            times = []
            for _ in range(args.repeats):
                ref = reference(args.orca.resolve(), fixture, settings.get("wall_generator","arachne"),
                                folder, timings=times, overrides=settings | dict(slow_down_for_layer_cooling=0))
            elapsed[-1].append(median(times))
            target = sample(ref, settings, 83)
            columns = []
            for i, program in enumerate(programs):
                previous, times = None, []
                for _ in range(args.repeats):
                    start = time.perf_counter()
                    text = subprocess.run([program, fixture, "--profile", profile], check=True,
                                          text=True, capture_output=True).stdout
                    times.append(1000*(time.perf_counter()-start))
                    if previous is not None and text != previous:
                        raise ValueError(f"{label} changed between runs")
                    previous = text
                elapsed[i].append(median(times))
                rust = parse(text, False)
                if len(rust) != len(ref):
                    raise ValueError(f"{label} layer count differs")
                score = compare(sample(rust, settings, 0), target)
                scores[i].append(score)
                columns.append("%3d/%3d %8.4f %8.4f %6.2f" % (*score, median(times)))
            print(f"{label:14}", " | ".join(columns), f"| {elapsed[-1][-1]:6.2f}", flush=True)
    for program, results, ms in zip(programs, scores, elapsed):
        matched, count, total, roles = zip(*results)
        passed = sum(e <= 1 and m == n and r <= 2 for m, n, e, r in results)
        print(f"{program.name} crossings={sum(matched)}/{sum(count)} "
              f"median_E={median(total):.4f}% median_layer_role_L1={median(roles):.4f}% "
              f"passed={passed}/{len(results)} median_ms={median(ms):.2f}/{median(elapsed[-1]):.2f}")
    if args.strict and passed != len(results):
        raise SystemExit(1)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("orca", type=Path)
    cli.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    cli.add_argument("--baseline", type=Path)
    cli.add_argument("--repeats", type=int, default=1)
    cli.add_argument("--strict", action="store_true")
    args = cli.parse_args()
    if args.repeats < 1:
        cli.error("--repeats must be positive")
    check_version(args.orca.resolve())
    run(args)
