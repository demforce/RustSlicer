"""Measure post-wipe travel on the same perforated frame in both slicers."""
import argparse
from dataclasses import dataclass
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from compare_reference import VOIDS, crosses, parse
from detour_benchmark import legs
from reference_suite import pair
from wipe_benchmark import events, settings


@dataclass
class Result:
    counts: list
    segments: int
    distance: float
    pull: float
    travel: float
    crossings: int
    phases: list
    angles: list
    outer: float


def measure(code, orca):
    layers = parse(code, orca, record_travel=True)
    if len(layers) != 10 or any(abs(l.z - i*.2) > 1e-5 for i, l in enumerate(layers, 1)):
        raise ValueError("Unexpected Z")
    chunks = code.split(";LAYER_CHANGE" if orca else ";LAYER:")[1:]
    counts = [chunk.count(";WIPE_START") for chunk in chunks]
    wipes = events(code)
    if not sum(counts) or sum(counts) != len(wipes):
        raise ValueError("Invalid wipe placement")
    phases = []
    angles = []
    for layer in layers:
        # The bore prints before the exterior. Measure the signed turn
        # of its first deposition relative to the frame center.
        x, y, u, v = layer.bounds()
        a, b = layer.segments[0]
        if math.dist(a, ((x+u)/2, (y+v)/2)) > 3.2:
            raise ValueError("Expected the bore first")
        angles.append((b[0]-a[0], b[1]-a[1]))
    for w in wipes:
        if any(abs(leg[2]-3600.) > .01 for leg in w.legs):
            raise ValueError("Wrong wipe speed")
        phases.append((sum(math.hypot(*p[:2]) for p in w.legs), w.before,
                       sum(p[3] for p in w.legs), w.after, w.restart))
    distance = sum(p[0] for p in phases)
    crossings = sum(crosses(a, b, VOIDS["hole"][0]) for l in layers for a, b in legs(l))
    outer = sum(e for l in layers for role, _, _, e in l.beads if role == "Outer wall")
    return Result(counts, sum(len(w.legs) for w in wipes), distance,
                  sum(p[2] for p in phases), sum(l.travel for l in layers)-distance,
                  crossings, phases, angles, outer)


def matches(a, b):
    return (a.counts == b.counts and not a.crossings and not b.crossings
            and abs(a.outer / b.outer - 1.) <= .005
            and all(math.dist(x, y) <= .002 for x, y in zip(a.angles, b.angles))
            and all(abs(x[0]-y[0]) <= .003 and max(abs(j-k) for j, k in zip(x[1:], y[1:])) <= .00003
                    for x, y in zip(a.phases, b.phases)))


def cases(sweep, dense=False):
    sweep = sweep or dense
    patterns = ("rectilinear", "alignedrectilinear", "grid", "crosshatch")
    if sweep:
        patterns += ("gyroid", "honeycomb", "cubic", "triangles")
    densities = range(10, 31, 1 if dense else 5) if sweep else (20,)
    for pattern in patterns:
        for density in densities:
            for winding in (("ccw",) if sweep else ("ccw", "cw")):
                for distance in ((2,) if sweep else (.5, 1, 2)):
                    yield dict(sparse_infill_pattern=pattern, sparse_infill_density=f"{density}%",
                               wall_direction=winding, wipe_distance=distance)


def run(args):
    check_version(args.orca.resolve())
    base = settings() | dict(wall_loops=1, infill_direction=0, reduce_crossing_wall=1,
                             max_travel_detour_distance=0, retraction_minimum_travel=2)
    print("pattern density winding wipe_mm | wipes segments wipe_XY_mm wipe_E_mm "
          "travel_mm crossings cli_ms (Rust/Orca) | same_phases_and_bore"
          + (" | old_wipes old_segments old_travel_mm old_pass" if args.baseline else ""))
    count = passed = old_passed = same_counts = total = crossings = 0
    before, after, reference, elapsed, ref_times = [], [], [], [], []
    for case in cases(args.sweep, args.dense):
        config = base | case
        (code, ref), (t, u) = pair(args.orca.resolve(), args.inspect.resolve(), "hole", config, args.repeats)
        a, b = measure(code, False), measure(ref, True)
        ok = matches(a, b)
        count += 1
        passed += ok
        same_counts += a.counts == b.counts
        crossings += a.crossings
        total += sum(a.counts)
        after.append(a.travel)
        reference.append(b.travel)
        elapsed.append(t)
        ref_times.append(u)
        line = (f"{sum(a.counts)}/{sum(b.counts)} {a.segments}/{b.segments} "
                f"{a.distance:.4f}/{b.distance:.4f} {a.pull:.5f}/{b.pull:.5f} "
                f"{a.travel:.3f}/{b.travel:.3f} {a.crossings}/{b.crossings} {t:.2f}/{u:.2f}")
        previous = ""
        if args.baseline:
            with tempfile.TemporaryDirectory() as d:
                profile = Path(d)/"settings.json"
                profile.write_text(json.dumps(config))
                old = measure(subprocess.run([args.baseline.resolve(), "fixtures/hole.stl",
                                              "--profile", profile], check=True,
                                             text=True, capture_output=True).stdout, False)
            before.append(old.travel)
            old_passed += matches(old, b)
            previous = f"| {sum(old.counts)} {old.segments} {old.travel:.3f} {int(matches(old,b))}"
        print(*case.values(), "|", line, "|", int(ok), previous, flush=True)
    print(f"pass={passed}/{count} matching_counts_by_layer={same_counts}/{count} "
          f"wipes={total} crossings={crossings} travel_mm={sum(after):.3f}/{sum(reference):.3f} "
          f"median_ms={median(elapsed):.2f}/{median(ref_times):.2f}")
    if before:
        print(f"baseline_pass={old_passed}/{count} baseline_travel_mm={sum(before):.3f} "
              f"travel_change={100*(sum(after)/sum(before)-1):+.2f}%")
    if crossings or (args.strict and passed != count):
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--strict", action="store_true")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--sweep", action="store_true")
    group.add_argument("--dense", action="store_true", help="All eight patterns at each density from 10 to 30%")
    run(parser.parse_args())
