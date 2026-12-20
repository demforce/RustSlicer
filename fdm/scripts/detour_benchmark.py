"""Measure obstacle crossings, routed XY length, retractions and lifts on v2.5.4."""
import argparse
import json
import math
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

from compare_reference import VOIDS, crosses, parse
from reference_suite import reference
from travel_benchmark import events
from wall_benchmark import filament


def inscribed_bore(a, b):
    # The bushing is generated with 48 sides on a circle of radius 3 mm.
    dx, dy = b[0]-a[0], b[1]-a[1]
    t = -(a[0]*dx+a[1]*dy)/max(1e-12, dx*dx+dy*dy)
    t = min(1., max(0., t))
    return math.hypot(a[0]+t*dx, a[1]+t*dy) < 3*math.cos(math.pi/48)


def legs(layer):
    x, y, u, v = layer.bounds()
    for a, b in layer.travel_segments:
        yield tuple((p[0]-(x+u)/2, p[1]-(y+v)/2) for p in (a, b))


def measure(code, source, model):
    layers = parse(code, source, record_travel=True)
    completed, _ = events(code, source, 0)
    if len(layers) != 10 or any(abs(l.z - i*.2) > 1e-5 for i, l in enumerate(layers, 1)):
        raise ValueError("Unexpected Z")
    count = 0
    if model in ("hole", "bracket"):
        count = sum(crosses(a, b, rect) for layer in layers
                    for a, b in legs(layer) for rect in VOIDS[model])
    elif model == "bushing":
        count = sum(inscribed_bore(a, b) for layer in layers for a, b in legs(layer))
    travel = sum(l.travel for l in layers)
    return layers, travel, count, completed


def run(orca, inspect):
    profile = json.loads(Path("examples/detour.json").read_text())
    base = dict(wall_loops=1, top_shell_layers=0, bottom_shell_layers=0,
                resolution=.001, brim_type="no_brim", sparse_infill_density="0%",
                retraction_length=.8, retraction_minimum_travel=.1,
                retract_when_changing_layer=0, z_hop=0, reduce_crossing_wall=1,
                max_travel_detour_distance=0, reduce_infill_retraction=0,
                use_relative_e_distances=0, infill_direction=0, gcode_comments=1,
                z_hop_types="Normal Lift", travel_speed=120)
    disabled = {"reduce_crossing_wall": 0}
    solid = {"sparse_infill_density": "100%"}
    sparse = {"sparse_infill_density": "20%"}
    precise = [
        ("direct", "cube", disabled),
        ("unlimited", "cube", {}),
        ("threshold", "cube", {"retraction_minimum_travel": .7}),
        ("short_cap", "cube", {"max_travel_detour_distance": .8}),
        ("long_cap", "cube", {"max_travel_detour_distance": 1}),
        ("solid", "cube", solid),
        ("corner", "bracket", {}),
        ("corner_limit", "bracket", {"max_travel_detour_distance": .5}),
        ("across", "islands", {}),
        ("direct_across", "islands", disabled),
        ("percent_10", "islands", {"max_travel_detour_distance": "10%"}),
        ("percent_80", "islands", {"max_travel_detour_distance": "80%"}),
        ("zero_percent", "islands", {"max_travel_detour_distance": "0%"}),
        ("no_pull", "islands", {"retraction_length": 0}),
        ("normal", "islands", {"z_hop": .4}),
        ("slope", "islands", {"z_hop": .4, "z_hop_types": "Slope Lift", "travel_slope": 45}),
        ("firmware", "islands", {"use_firmware_retraction": 1, "z_hop": .4}),
        ("nested", "nested", {}),
    ]
    # Different seams, infill endpoints or connections change the travel
    # problem itself. Require obstacle avoidance and invariant deposition.
    geometry = [
        ("profile", "hole", profile),
        ("profile_direct", "hole", profile | disabled),
        ("solid_bore", "hole", solid),
        ("solid_direct", "hole", solid | disabled),
        ("sparse_bore", "hole", sparse),
        ("sparse_direct", "hole", sparse | disabled),
        ("solid_corner", "bracket", solid),
        ("corner_direct", "bracket", solid | disabled),
        ("sparse_corner", "bracket", sparse),
        ("round_bore", "bushing", {}),
        ("top", "cube", solid | {"top_shell_layers": 1}),
    ]
    print("case XY_mm void_crossings retractions multi_leg lifts outer_E_mm (Rust/Orca)")
    results = {}
    for case, model, changes in precise + geometry:
        fixture = Path("fixtures", model+".stl").resolve()
        options = base | changes
        cli = {k: int(v) if isinstance(v, bool) else v for k, v in options.items()}
        rust_times, ref_times = [], []
        repeats = 3 if case == "profile" else 1
        for _ in range(repeats):
            with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
                directory = Path(tmp).resolve()
                reference(orca, fixture, "arachne", directory,
                          overrides=cli | {"wipe": 0}, timings=ref_times)
                source = (directory/"plate_1.gcode").read_text()
                path = directory/"detour.json"

                def simulate(values, timings=None):
                    path.write_text(json.dumps(values))
                    start = time.perf_counter()
                    code = subprocess.check_output([inspect, fixture, "--profile", path],
                                                   stderr=subprocess.PIPE, text=True)
                    if timings is not None:
                        timings.append(1000*(time.perf_counter()-start))
                    return code

                code = simulate(options, rust_times)
                direct = parse(simulate(options | disabled), False)
        rust, d, x, pulls = measure(code, False, model)
        ref, oracle, y, other = measure(source, True, model)
        # Absolute E rounds at different origins when a detour triggers G92.
        for l, r in zip(rust, direct, strict=True):
            if l.segments != r.segments or any(a[:3] != b[:3] or abs(a[3]-b[3]) > 1.01e-7
                                               for a, b in zip(l.beads, r.beads, strict=True)):
                raise ValueError(f"{case}: changed deposited segments")
        e, e_ref = (filament(layers, "Outer wall") for layers in (rust, ref))
        multi, multi_ref = (sum(len(t.xy) > 1 for t in items) for items in (pulls, other))
        lifts, lifts_ref = (sum(t.peak > .00051 for t in items) for items in (pulls, other))
        check = (case, model, changes) in precise
        voids = f"{x}/{y}" if model in ("hole", "bracket", "bushing") else "-"
        print(case, f"{d:.3f}/{oracle:.3f}", voids, f"{len(pulls)}/{len(other)}",
              f"{multi}/{multi_ref}", f"{lifts}/{lifts_ref}", f"{e:.4f}/{e_ref:.4f}",
              "checked" if check else "geometry", flush=True)
        if repeats > 1:
            print("median_cli_ms", f"{statistics.median(rust_times):.2f}/{statistics.median(ref_times):.2f}")
        if abs(e/e_ref-1) > .005:
            raise ValueError(f"{case}: outer wall material")
        if options["reduce_crossing_wall"] and (x or y):
            raise ValueError(f"{case}: crossed a void")
        if check and case not in ("solid", "nested", "slope"):
            for a, b in zip(rust, ref):
                for ours, theirs in zip(legs(a), legs(b), strict=True):
                    if any(math.dist(p, q) > .002 for p, q in zip(ours, theirs)):
                        raise ValueError(f"{case}: travel vertices {ours}/{theirs}")
        if check:
            if abs(d-oracle) > max(.01, .02*oracle):
                raise ValueError(f"{case}: travel length")
            if multi != multi_ref or lifts != lifts_ref:
                raise ValueError(f"{case}: travel routing")
            for a, b in zip(pulls, other, strict=True):
                if (a.layer, a.firmware) != (b.layer, b.firmware) or abs(a.peak-b.peak) > .00051:
                    raise ValueError(f"{case}: lift")
                if abs(a.distance-b.distance) > .000021 or abs(a.restart-b.restart) > .000021:
                    raise ValueError(f"{case}: retraction")
        results[case] = (d, x, y)
    for case in ("profile_direct", "solid_direct", "sparse_direct"):
        if min(results[case][1:]) == 0:
            raise ValueError("Expected direct paths across the hole")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect.resolve())
