"""Measure only the inner perimeter of bored parts against OrcaSlicer v2.5.4."""
import argparse
import json
import math
from pathlib import Path
import statistics
import subprocess
import time
import tempfile

from compare_reference import parse
from reference_suite import reference


def radii(path):
    # Both slicers leave a seam gap. Close it only for radial measurements.
    segments = list(zip(path, path[1:] + path[:1]))
    for i in range(180):
        t = i*math.tau/180
        u, v = math.cos(t), math.sin(t)
        for (x, y), (a, b) in segments:
            d = u*(b-y) - v*(a-x)
            if abs(d) > 1e-10:
                k = (v*x-u*y)/d
                r = (x*b-y*a)/d
                if -1e-8 <= k <= 1+1e-8 and r > 0:
                    yield r
                    break
        else:
            raise ValueError(f"No wall at {i*2}°")


def bore(layer):
    x, y, a, b = layer.bounds()
    cx, cy = (x+a)/2, (y+b)/2
    path = []
    length = filament = area = 0.
    for ((x, y), (a, b)), (role, width, distance, e) in zip(layer.segments, layer.beads):
        if role != "Outer wall" or math.hypot(x-cx, y-cy) > 7:
            continue
        if not path:
            path.append((x-cx, y-cy))
        elif math.dist(path[-1], (x-cx, y-cy)) > .002:
            raise ValueError("Discontinuous bore perimeter")
        path.append((a-cx, b-cy))
        length += distance
        filament += e
        area += width*distance
    if path:
        return list(radii(path)), length, filament, area/length


def compare(case, rust, ref):
    if len(rust) != len(ref):
        raise ValueError(f"{case}: layer counts {len(rust)} vs {len(ref)}")
    radius = worst = width = actual = expected = 0.
    count = 0
    for i, (a, b) in enumerate(zip(rust, ref)):
        if abs(a.z-b.z) > .00001:
            raise ValueError(f"{case}: Z mismatch at {i+1}")
        if "Outer wall" not in a.roles and "Outer wall" not in b.roles:
            continue
        left, right = bore(a), bore(b)
        if bool(left) != bool(right):
            raise ValueError(f"{case}: missing hole at {i+1}")
        if left is None:
            continue
        count += 1
        radius = max(radius, *(abs(l-r) for l, r in zip(left[0], right[0])))
        width = max(width, abs(left[3]-right[3]))
        worst = max(worst, abs(left[1]/right[1]-1), abs(left[2]/right[2]-1))
        actual += left[1]
        expected += right[1]
    if not count:
        raise ValueError(f"{case}: no hole found")
    # Report the 0.03 mm target separately from the sum of the two
    # slicers' configured chord tolerances. No case-specific exceptions.
    bound = .01 if case.startswith("fine_") else .05
    target = min(.03, bound)
    print(case, count, f"{actual:.3f}/{expected:.3f}", f"{radius:.4f}", f"{width:.4f}",
          f"{worst:.2%}", "over_target" if radius > target else "checked", flush=True)
    if radius > bound or width > .001 or worst > .01:
        raise ValueError(f"{case}: bore outside tolerance")
    return radius <= target


def run(orca, inspect, strict):
    profile = json.loads(Path("examples/polyholes.json").read_text())
    enabled, twist = "hole_to_polyhole", "hole_to_polyhole_twisted"
    threshold, cap = "hole_to_polyhole_threshold", "hole_to_polyhole_max_edges"
    cases = [
        ("off", "tube", {enabled: 0}),
        ("twisted", "tube", {}),
        ("fixed", "tube", {twist: 0}),
        ("classic", "tube", {"wall_generator": "classic"}),
        ("cap", "tube", {cap: 6}),
        ("larger", "bushing", {}),
        ("profile", "bushing", profile),
        ("percent", "oval", {threshold: "2%"}),
        ("absolute", "oval", {threshold: .04}),
        ("reject", "oval", {threshold: .01}),
        ("octagon", "octagon", {}),
        ("shallow", "shallow", {}),
        ("blind", "blind", {}),
        ("first", "tube", {"elefant_foot_compensation": .15}),
        ("expand", "tube", {"xy_hole_compensation": .2}),
        ("shrink", "tube", {"xy_hole_compensation": -.2}),
        ("nozzle", "bushing", {"nozzle_diameter": .6}),
        ("raft", "tube", {"raft_layers": 3}),
        ("five", "tube", {cap: 5}),
        ("four", "tube", {cap: 4}),
        ("triangle", "tube", {cap: 3}),
    ]
    # Measure maximum-deviation sensitivity separately. With overhang
    # classification off, every segment of the bore has the same role.
    cases += [("fine_"+key, name, opts | {"wall_maximum_deviation": .005})
              for key, name, opts in cases]
    print("case layers length_mm radius_mm width_mm max_XY_or_E (Rust/Orca)")
    missed = []
    for case, name, changes in cases:
        options = {"detect_overhang_wall": 0, enabled: 1, "brim_type": "no_brim"} | changes
        fixture = Path("fixtures", name+".stl").resolve()
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            directory = Path(tmp).resolve()
            ref = reference(orca, fixture, "arachne", directory, overrides=options)
            path = directory/"polyholes.json"
            path.write_text(json.dumps(options))
            out = subprocess.run([inspect, fixture, "--profile", path], capture_output=True, text=True)
            if out.returncode:
                raise ValueError(f"{case}: {out.stderr}")
            if not compare(case, parse(out.stdout, False), ref):
                missed.append(case)

    # Time both CLIs, including file input and G-code output. Keep parsing
    # and verification outside the timer.
    fixture = Path("fixtures/long-tube.stl").resolve()
    times, reference_times = [], []
    previous = None
    for _ in range(3):
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            directory = Path(tmp).resolve()
            opts = profile | {"detect_overhang_wall": 0, "brim_type": "no_brim"}
            ref = reference(orca, fixture, "arachne", directory, timings=reference_times, overrides=opts)
            path = directory/"polyholes.json"
            path.write_text(json.dumps(opts))
            start = time.perf_counter()
            out = subprocess.run([inspect, fixture, "--profile", path], capture_output=True, check=True)
            times.append(1000*(time.perf_counter()-start))
            if previous is not None and out.stdout != previous:
                raise ValueError("Non-deterministic polyhole toolpaths")
            previous = out.stdout
    if len(ref) != 200 or not compare("long", parse(previous.decode(), False), ref):
        raise ValueError("Unexpected tall tube result")
    print(f"median CLI ms {statistics.median(times):.2f}/{statistics.median(reference_times):.2f}")
    if missed:
        print("Above radial target", ", ".join(missed))
        if strict:
            raise ValueError("Radial target missed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--strict", action="store_true", help="Enforce radial targets on all cases")
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect, args.strict)
