"""Measure seam start coordinates and interlayer drift against OrcaSlicer v2.5.4."""
import argparse
import json
import math
from pathlib import Path
from statistics import median, mean
import struct
import subprocess
import tempfile
import time

from compare_reference import parse

from bridge_support_benchmark import check_version
from conical_benchmark import center, slice_pair
from plane_benchmark import paths


def cases():
    profile = json.loads(Path("examples/seams.json").read_text())
    for name in ("cube", "bracket", "cove", "low-cove", "fluted", "slope", "hole", "islands"):
        for position in ("aligned", "aligned_back", "back", "nearest"):
            yield name, position, profile | dict(seam_position=position)
    for name in ("cube", "bracket"):
        yield name, "stagger", profile | dict(wall_loops=3, staggered_inner_seams=1,
                                             only_one_wall_top=0, only_one_wall_first_layer=0)


def starts(layer, origin, roles):
    # All fixtures have zero seam gap and distinct, closed perimeters.
    # Match by footprint, independent of printing order and winding.
    loops = []
    for role in roles:
        points = []
        for a, b in paths(layer, origin, role):
            if points and a != points[-1]:
                raise ValueError(f"Open {role} at {layer.z}")
            points.append(b)
            if len(points) == 1:
                start = a
            if b == start:
                bounds = tuple((min(axis), max(axis)) for axis in zip(*points))
                loops.append((role, bounds, start))
                points = []
        if points:
            raise ValueError(f"Incomplete {role} at {layer.z}")
    if not loops:
        raise ValueError(f"No walls at {layer.z}")
    return sorted(loops)


def compare(rust, orca, stagger):
    roles = ["Outer wall", "Inner wall"] if stagger else ["Outer wall"]
    origins = center(rust), center(orca)
    previous = {}
    errors, changes = [], [[], []]
    for a, b in zip(rust, orca, strict=True):
        if abs(a.z-b.z) > .00001:
            raise ValueError("Mismatched Z")
        left, right = (starts(layer, origin, roles) for layer, origin in zip((a, b), origins))
        current = {}
        for i, ((role, bounds, p), (other, box, q)) in enumerate(zip(left, right, strict=True)):
            if (role != other or any(math.dist(u, v) > .1 for u, v in zip(bounds, box))):
                raise ValueError(f"Different outlines at {a.z}: {role, bounds} vs {other, box}")
            # A post disappears before its guard in cove, and vice versa
            # in low-cove. Never count that change as seam motion.
            # Match the closest previous footprint even when a nearby
            # island ends. No fixture edge shifts by more than 0.5 mm.
            same = [k for k, (old_role, old_box, _) in previous.items()
                    if role == old_role and all(math.dist(u, v) < .5 for u, v in zip(bounds, old_box))]
            if len(same) > 1:
                raise ValueError(f"Ambiguous loop at {a.z}")
            if same:
                for values, point, old in zip(changes, (p, q), previous.pop(same[0])[2]):
                    values.append(math.dist(point, old))
            current[i] = (role, bounds, (p, q))
            errors.append(math.dist(p, q))
        previous = current
    return errors, [max(v, default=0.) for v in changes]


def baseline_run(executable, name, options, repeats):
    times = []
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        profile = Path(tmp, "seams.json")
        profile.write_text(json.dumps(options))
        for _ in range(repeats):
            start = time.perf_counter()
            result = subprocess.run([executable, Path("fixtures", name+".stl"), "--profile", profile],
                                    check=True, text=True, capture_output=True)
            times.append(1000*(time.perf_counter()-start))
    return parse(result.stdout, False), times


def summary(errors):
    return f"{sum(x <= .4 for x in errors)}/{len(errors)} {mean(errors):.3f}"


def centered_fixture(name, directory):
    # Both CLIs see the exact same translated binary STL. Center before
    # slicing because nearest starts depend on travel from the origin.
    data = bytearray(Path("fixtures", name+".stl").read_bytes())
    count, = struct.unpack_from("<I", data, 80)
    if not count or len(data) != 84 + 50*count:
        raise ValueError(f"{name} must be a binary STL fixture")
    offsets = range(96, len(data), 50)
    for axis in (0, 4):
        positions = [i+j+axis for i in offsets for j in (0, 12, 24)]
        values = [struct.unpack_from("<f", data, i)[0] for i in positions]
        shift = 100 - (min(values)+max(values))/2
        for i, v in zip(positions, values):
            struct.pack_into("<f", data, i, v+shift)
    path = Path(directory).resolve()/(name+".stl")
    path.write_bytes(data)
    return str(path.relative_to(Path("fixtures").resolve()).with_suffix(""))


def run(orca, inspect, repeats, strict, baseline=None, centered=None):
    columns = "baseline_within baseline_mean_mm baseline_step_mm baseline_ms" if baseline else ""
    print("generator model mode within_0.4_mm mean_error_mm max_step_R/O_mm CLI_median_R/O_ms", columns)
    for mode in ("arachne", "classic"):
        total, previous = [], []
        for name, pos, options in cases():
            options["wall_generator"] = mode
            fixture = centered_fixture(name, centered) if centered else name
            rust, ref, times, timings = slice_pair(orca, inspect, fixture, mode, options, repeats)
            if centered and math.dist(center(rust), center(ref)) > .01:
                raise ValueError(f"{name} placement differs by more than 0.01 mm")
            errors, step = compare(rust, ref, pos == "stagger")
            total.extend(errors)
            before = ""
            if baseline:
                old, elapsed = baseline_run(baseline, fixture, options, repeats)
                prior, drift = compare(old, ref, pos == "stagger")
                previous.extend(prior)
                before = f" {summary(prior)} {drift[0]:.3f} {median(elapsed):.2f}"
            print(f"{mode} {name} {pos} {summary(errors)} "
                  f"{step[0]:.3f}/{step[1]:.3f} {median(times):.2f}/{median(timings):.2f}{before}",
                  flush=True)
            if strict:
                if name == "fluted" and pos != "nearest" and step[0] > .25:
                    raise ValueError("Excessive seam drift")
                original_nearest = name == "fluted" and pos == "nearest" and not centered
                if max(errors) > .4 and not original_nearest:
                    raise ValueError(f"{mode} {name} {pos} seam offset exceeds 0.4 mm")
        print(f"{mode} total {summary(total)}" + (f" baseline {summary(previous)}" if baseline else ""))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--baseline", type=Path, help="Previous inspect binary for a paired comparison")
    parser.add_argument("--centered", action="store_true", help="Center all input STLs at (100, 100) mm")
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    check_version(args.orca.resolve())
    with tempfile.TemporaryDirectory(dir="fixtures") as folder:
        run(args.orca.resolve(), args.inspect.resolve(), args.repeats, args.strict, args.baseline,
            folder if args.centered else None)
