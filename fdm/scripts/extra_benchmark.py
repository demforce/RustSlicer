"""Measure overhang reinforcement, bridge preservation and remaining solid fill."""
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

WALL = "Overhang wall"
BRIDGE = "Bridge"
SOLID = "Internal solid infill"


def cases():
    profile = json.loads(Path("examples/overhangs.json").read_text())
    for name in ("arch-0", "arch-30", "arch-90", "cantilever-30"):
        yield name, "rot" if name.endswith("-30") else "span", {}
    for label, opts in (
        ("base", {}), ("off", dict(extra_perimeters_on_overhangs=0)),
        ("no_detection", dict(detect_overhang_wall=0)),
        ("profile", profile), ("three", dict(wall_loops=3)),
        ("sparse", dict(sparse_infill_density="15%", sparse_infill_pattern="rectilinear")),
        ("hollow", dict(sparse_infill_density="0%", top_shell_layers=0, bottom_shell_layers=0)),
        ("raster", dict(detect_narrow_internal_solid_infill=0)),
        ("long_rows", dict(solid_infill_direction=90)),
        ("first", dict(is_infill_first=1)),
        ("thick", dict(thick_bridges=1)), ("thin", dict(bridge_line_width=.32)),
        ("light", dict(bridge_flow=.8)), ("heavy", dict(bridge_flow=1.1)),
        ("ratio", dict(set_other_flow_ratios=1, overhang_flow_ratio=.85)),
        ("overlap", dict(infill_wall_overlap="25%")),
        ("flush", dict(infill_wall_overlap="0%")),
    ):
        yield "cantilever", label, opts
    for label, opts in (("base", {}), ("profile", profile), ("three", dict(wall_loops=3)),
                        ("thick", dict(thick_bridges=1)), ("light", dict(bridge_flow=.8))):
        yield "shelf", label, opts
    yield "lip", "closed", {}


def measure(layer, role):
    beads = [(w, d, e) for r, w, d, e in layer.beads if r == role]
    length = sum(d for _, d, _ in beads)
    width = sum(w*d for w, d, _ in beads)/length if length else 0
    return length, sum(e for _, _, e in beads), width


def check(model, name, rust, ref):
    idx = 9 if model in ("lip", "shelf") else 10
    bridge = model.startswith("arch") or name in ("off", "no_detection")
    starts = []
    for job in (rust, ref):
        if len(job) != 20:
            raise ValueError(f"{model} {name}: expected 20 layers")
        for role, expected in ((WALL, name != "no_detection"), (BRIDGE, bridge)):
            found = [i for i, layer in enumerate(job) if role in layer.roles]
            if found != ([idx] if expected else []):
                raise ValueError(f"{model} {name}: unexpected {role} on {found}")
        if not bridge:
            first = job[idx].beads[0][0]
            if first != (SOLID if name == "first" else WALL):
                raise ValueError(f"{model} {name}: unexpected first role {first}")
            if model.startswith("cantilever"):
                # The support is 4 mm wide along the long axis. Account for
                # OrcaSlicer's translation and a half-width wall inset.
                angle = math.radians(30 if model.endswith("-30") else 0)

                def project(p):
                    return p[0]*math.cos(angle) + p[1]*math.sin(angle)

                support = max(map(project, job[idx-1].walls)) + .2
                start = next(a for (a, _), bead in zip(job[idx].segments, job[idx].beads)
                             if bead[0] == WALL)
                starts.append(project(start)-support)
                # The reference can begin on the free end of the medial
                # stroke. Require a supported start for Rust in both poses.
                if job is rust and project(start) >= support:
                    raise ValueError(f"{model} {name}: starts beyond pillar")
    if any(abs(a.z-b.z) > .00001 for a, b in zip(rust, ref)):
        raise ValueError(f"{model} {name}: Z mismatch")
    a, b = rust[idx], ref[idx]
    if a.bridge_feeds.keys() != b.bridge_feeds.keys() or any(
            len(feeds) != 1 or len(b.bridge_feeds[r]) != 1 or
            abs(next(iter(feeds))-next(iter(b.bridge_feeds[r]))) > .01
            for r, feeds in a.bridge_feeds.items()):
        raise ValueError(f"{model} {name}: feed {a.bridge_feeds} vs {b.bridge_feeds}")
    results, errors = [], []
    for role in (WALL, BRIDGE, SOLID):
        x, y = measure(a, role), measure(b, role)
        results.extend(zip(x, y) if role == WALL else [(x[0], y[0])])
        for left, right in zip(x, y):
            errors.append(abs(left-right)/right if right else int(left != 0))
    return results, max(errors), starts


def run(orca, inspect, strict):
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        help_text = subprocess.run([orca, "--help"], cwd=tmp, capture_output=True, text=True)
    if "OrcaSlicer-2.5.4" not in help_text.stdout + help_text.stderr:
        raise ValueError("Expected OrcaSlicer v2.5.4")
    print("case  overhang_XY  overhang_E  width  bridge_XY  solid_XY  max_error  start_from_pillar (Rust/Orca)")
    failures = []
    for mode in ("arachne", "classic"):
        for model, name, changes in cases():
            options = dict(filament_max_volumetric_speed=2, extra_perimeters_on_overhangs=1, brim_type="no_brim", wipe=0,
                           retraction_length=0, high_precision_gcode=1, initial_layer_line_width=.4,
                           resolution=.001, wall_generator=mode) | changes
            fixture = Path("fixtures", model+".stl").resolve()
            label = f"{mode}_{model}_{name}"
            times, timings = [], []
            with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
                directory = Path(tmp).resolve()
                path = directory/"overhangs.json"
                path.write_text(json.dumps(options))
                for _ in range(3 if label == "arachne_cantilever_profile" else 1):
                    ref = reference(orca, fixture, mode, directory, timings=timings, overrides=options)
                    start = time.perf_counter()
                    out = subprocess.run([inspect, fixture, "--profile", path],
                                         capture_output=True, text=True, check=True)
                    times.append(1000*(time.perf_counter()-start))
                    rust = parse(out.stdout, False)
                    results, error, starts = check(model, name, rust, ref)
            print(label, *(f"{a:.4f}/{b:.4f}" for a, b in results), f"{error:.2%}",
                  "/".join(f"{x:.4f}" for x in starts) or "-",
                  *(["diagnostic"] if model == "lip" else []), flush=True)
            if error > .01 and (strict or model != "lip"):
                failures.append(label)
            if len(times) > 1:
                print("median CLI ms", f"{statistics.median(times):.2f}/{statistics.median(timings):.2f}")
    if failures:
        raise ValueError(f"Outside 1%: {failures}")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("orca", type=Path)
    cli.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    cli.add_argument("--strict", action="store_true", help="Apply the 1% gate to the narrow lip too")
    args = cli.parse_args()
    run(args.orca.resolve(), args.inspect, args.strict)
