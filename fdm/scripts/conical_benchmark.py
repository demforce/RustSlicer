"""Measure geometry modified by make_overhang_printable against OrcaSlicer v2.5.4."""
import argparse
import json
import math
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

from compare_reference import parse
from reference_suite import reference
from wall_benchmark import filament, metrics

WALL = "Outer wall"


def cases():
    profile = json.loads(Path("examples/conical.json").read_text())
    for name in ("shelf", "cantilever", "arch-0", "lip", "recess", "round-recess",
                 "arch-30", "cantilever-30", "arch-90", "tall-arch", "tall-ledge",
                 "slope", "window", "tube"):
        yield name, name, {}
    for angle in (0, 30, 45, 70, 89.999, 90):
        yield f"angle_{angle}", "shelf", dict(make_overhang_printable_angle=angle)
    yield "disabled", "shelf", dict(make_overhang_printable=0)
    yield "first", "shelf", dict(initial_layer_print_height=.3, precise_z_height=0)
    yield "fine", "shelf", dict(initial_layer_print_height=.1, layer_height=.1)
    yield "xy", "shelf", dict(xy_contour_compensation=.15)
    yield "foot", "shelf", dict(elefant_foot_compensation=.15, elefant_foot_compensation_layers=3)
    yield "square_below", "recess", dict(make_overhang_printable_hole_size=15.99)
    yield "square_profile", "recess", profile
    yield "square_above", "recess", dict(make_overhang_printable_hole_size=17)
    yield "square_xy", "recess", profile | dict(xy_hole_compensation=.15)
    yield "round_below", "round-recess", dict(make_overhang_printable_hole_size=12)
    yield "round_profile", "round-recess", profile


def center(layers):
    # Align the full model once to retain shifts of individual layers.
    return tuple((min(coords)+max(coords))/2 for coords in zip(
        *(p for layer in layers for p in layer.walls)))


def wall(layer, origin):
    def relative(p):
        return p[0]-origin[0], p[1]-origin[1]
    return [(relative(a), relative(b)) for (a, b), bead in zip(layer.segments, layer.beads)
            if bead[0] == WALL]


def distance(point, a, b):
    x, y = point[0]-a[0], point[1]-a[1]
    u, v = b[0]-a[0], b[1]-a[1]
    t = max(0, min(1, (x*u+y*v)/max(1e-20, u*u+v*v)))
    return math.hypot(x-u*t, y-v*t)


def deviation(left, right):
    # Include edge interiors. A chord through a bore can have valid endpoints.
    return max(min(distance(point, a, b) for a, b in right) for p, q in left
               for point in (p, q, ((p[0]+q[0])/2, (p[1]+q[1])/2)))


def compare(label, rust, ref):
    if len(rust) != len(ref):
        raise ValueError(f"{label}: different layer counts")
    r, o = center(rust), center(ref)
    error = width = xy = extrusion = 0.
    seen = set()
    for i, (a, b) in enumerate(zip(rust, ref), 1):
        if abs(a.z-b.z) > .00001:
            raise ValueError(f"{label}: Z mismatch at layer {i}")
        u, v = wall(a, r), wall(b, o)
        key = tuple(u), tuple(v)
        if key not in seen:
            error = max(error, deviation(u, v), deviation(v, u))
            seen.add(key)
        wa, da = metrics([a], WALL)
        wb, db = metrics([b], WALL)
        xy = max(xy, abs(da/db-1))
        width = max(width, abs(wa-wb))
        extrusion = max(extrusion, abs(filament([a], WALL)/filament([b], WALL)-1))
    first = [metrics([job[0]], WALL)[1] for job in (rust, ref)]
    print(label, f"{first[0]:.4f}/{first[1]:.4f}", f"{error:.5f}", f"{width:.5f}",
          f"{xy:.3%}", f"{extrusion:.3%}", flush=True)
    return error, width, xy, extrusion


def slice_pair(orca, inspect, name, mode, options, repeats=1):
    fixture = Path("fixtures", name+".stl").resolve()
    times, timings = [], []
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        directory = Path(tmp).resolve()
        profile = directory/"conical.json"
        profile.write_text(json.dumps(options))
        first = None
        for _ in range(repeats):
            ref = reference(orca, fixture, mode, directory, timings=timings, overrides=options)
            start = time.perf_counter()
            out = subprocess.run([inspect, fixture, "--profile", profile],
                                 capture_output=True, text=True, check=True)
            times.append(1000*(time.perf_counter()-start))
            if first is not None and first != out.stdout:
                raise ValueError(f"{mode}_{name}: non-deterministic output")
            first = out.stdout
        rust = parse(first, False)
    return rust, ref, times, timings


def check_supports(orca, inspect, sweep=False):
    # Compare layer indices as well as counts. A translated interface
    # changes the vertical clearance even if its total E is unchanged.
    profile = json.loads(Path("examples/supports.json").read_text())
    print("case support_layers interface_layers support_E_mm interface_E_mm max_delta_E [Rust/Orca]")
    names = ("arch-0", "cantilever", "shelf")
    angles = (50, 59, 60, 62, *range(64, 70), *range(71, 76), 78, 80, 85)
    if not sweep:
        names += ("tall-arch",)
        angles = (0, 30, 55, 70, 90)
    failures = []
    for name in names:
        for angle in angles:
            options = profile | dict(make_overhang_printable=1, make_overhang_printable_angle=angle,
                                     wall_generator="arachne", independent_support_layer_height=0,
                                     detect_overhang_wall=1, brim_type="no_brim", resolution=.001,
                                     initial_layer_line_width=.4, top_shell_layers=3, bottom_shell_layers=3,
                                     sparse_infill_density="100%", high_precision_gcode=1,
                                     retraction_length=0, wipe=0)
            repeats = 3 if name == "tall-arch" and angle == 70 else 1
            rust, ref, times, timings = slice_pair(orca, inspect, name, "arachne", options, repeats)
            if repeats > 1:
                print("median support CLI ms",
                      f"{statistics.median(times):.2f}/{statistics.median(timings):.2f}")
            if any(abs(a.z-b.z) > .00001 for a, b in zip(rust, ref, strict=True)):
                raise ValueError(f"{name} {angle}: different layer heights")
            roles = ("Support", "Support interface")
            changes = [f"{role}@{i}" for i, (a, b) in enumerate(zip(rust, ref), 1)
                       for role in roles if (role in a.roles) != (role in b.roles)]
            counts = [[sum(role in layer.roles for layer in job) for job in (rust, ref)]
                      for role in roles]
            amounts = [[filament(job, role) for job in (rust, ref)] for role in roles]
            error = max(abs(a-b)/max(b, 1.e-9) for a, b in amounts)
            label = f"{name}_{angle}"
            print(label, *(f"{a}/{b}" for a, b in counts),
                  *(f"{a:.3f}/{b:.3f}" for a, b in amounts), f"{error:.2%}",
                  ", ".join(changes) or "same_layers", flush=True)
            if changes or error > .15:
                failures.append(label)
    return failures


def run(orca, inspect, sweep):
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        result = subprocess.run([orca, "--help"], cwd=tmp, capture_output=True, text=True)
    if "OrcaSlicer-2.5.4" not in result.stdout + result.stderr:
        raise ValueError("Expected OrcaSlicer v2.5.4")
    print("case first_layer_XY_mm(Rust/Orca) max_point_mm max_width_mm max_XY max_E")
    failures = []
    for mode in ("arachne", "classic"):
        for case, name, changes in cases():
            options = dict(make_overhang_printable=1, detect_overhang_wall=0,
                           wall_generator=mode, brim_type="no_brim", resolution=.001,
                           initial_layer_line_width=.4, top_shell_layers=0, bottom_shell_layers=0,
                           sparse_infill_density="0%", high_precision_gcode=1, retraction_length=0,
                           wipe=0) | changes
            label = f"{mode}_{case}"
            repeats = 3 if label == "arachne_tall-arch" else 1
            rust, ref, times, timings = slice_pair(orca, inspect, name, mode, options, repeats)
            point, width, xy, extrusion = compare(label, rust, ref)
            if point > .05 or width > .001 or max(xy, extrusion) > .01:
                failures.append(label)
            if len(times) > 1:
                print("median CLI ms", f"{statistics.median(times):.2f}/{statistics.median(timings):.2f}")
    failures.extend(check_supports(orca, inspect))
    if sweep:
        failures.extend(check_supports(orca, inspect, sweep=True))
    if failures:
        raise ValueError(f"Outside tolerance: {failures}")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("orca", type=Path)
    cli.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    cli.add_argument("--sweep", action="store_true", help="Check layers and filament at 18 more angles")
    args = cli.parse_args()
    run(args.orca.resolve(), args.inspect, args.sweep)
