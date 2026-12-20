"""Compare fuzzy wall shape and deposition with OrcaSlicer v2.5.4."""
import argparse
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time

from bridge_benchmark import loops
from compare_reference import parse
from reference_suite import reference


def cases():
    for gen in ("arachne", "classic"):
        for scope in ("disabled_fuzzy", "none", "external", "hole", "all", "allwalls"):
            yield gen, scope, "hole", dict(fuzzy_skin=scope)
        for scope in ("external", "hole", "all", "allwalls"):
            yield gen, "reverse_"+scope, "hole", dict(fuzzy_skin=scope, overhang_reverse=1,
                                                       overhang_reverse_threshold="100%",
                                                       overhang_reverse_internal_only=int(scope == "allwalls"))
        yield gen, "steep_bore", "hole", dict(fuzzy_skin="hole", overhang_reverse=1,
                                              overhang_reverse_threshold="10%",
                                              overhang_reverse_internal_only=0)
        for noise in ("classic", "perlin", "billow", "ridgedmulti", "voronoi", "ripple"):
            yield gen, noise, "cube", dict(fuzzy_skin_noise_type=noise)
        for mode in ("extrusion", "combined"):
            yield gen, mode, "cube", dict(fuzzy_skin_mode=mode)
        yield gen, "fine", "cube", dict(fuzzy_skin_first_layer=1, fuzzy_skin_point_distance=.15,
                                        fuzzy_skin_thickness=.1)
        yield gen, "coarse", "cube", dict(fuzzy_skin_point_distance=.5)
        yield gen, "scaled", "cube", dict(fuzzy_skin_noise_type="perlin", fuzzy_skin_scale=1.6,
                                          fuzzy_skin_octaves=3, fuzzy_skin_persistence=.7)
        yield gen, "span", "arch-0", dict(fuzzy_skin_thickness=.12, fuzzy_skin_point_distance=.2)
        yield gen, "phase", "cube", dict(fuzzy_skin_noise_type="ripple", fuzzy_skin_mode="combined",
                                         fuzzy_skin_ripples_per_layer=9, fuzzy_skin_ripple_offset="25%",
                                         fuzzy_skin_layers_between_ripple_offset=3)
    yield "arachne", "dense", "process", dict(fuzzy_skin="allwalls", fuzzy_skin_noise_type="perlin",
                                               fuzzy_skin_point_distance=.1, fuzzy_skin_thickness=.08)
    profile = json.loads(Path("examples/fuzzy.json").read_text())
    yield profile.pop("wall_generator"), "profile", "cube", profile


def check_ripple(layers, center, gen, cfg):
    # The upper edge runs from right to left in print direction. Its
    # midpoint is three quarters of a revolution from the left anchor.
    amplitude = cfg.get("fuzzy_skin_thickness", .2)
    cycles = cfg.get("fuzzy_skin_ripples_per_layer", 15)
    period = cfg.get("fuzzy_skin_layers_between_ripple_offset", 1)
    shift = float(cfg.get("fuzzy_skin_ripple_offset", "50%").strip("%")) / 100
    for i, layer in enumerate(layers[1:], 1):
        phase = i // period * shift * (-1 if gen == "arachne" else 1)
        errors = []
        for x, y in set(layer.walls):
            if y - center > 3 and abs(x - center) < 3:
                arc = 22.8 - (x - center)
                offset = amplitude * math.sin(math.tau * (arc * cycles / 30.4 + phase))
                errors.append(abs(center + 3.8 - y - offset))
        # A seam split or a trimmed endpoint can lie between samples.
        if len(errors) < 15 or median(errors) > .001:
            raise ValueError(f"{gen} phase or frequency at layer {i+1}: {errors}")


def check_scope(layers, center, scope):
    for i, layer in enumerate(layers):
        counts = [0, 0, 0]
        for (_, (x, y)), (role, *_) in zip(layer.segments, layer.beads):
            if role == "Outer wall":
                counts[int(max(abs(x-center), abs(y-center)) < 3)] += 1
            if role == "Inner wall":
                counts[2] += 1
        expected = [scope in ("external", "all", "allwalls"), scope in ("hole", "all", "allwalls"),
                    scope == "allwalls"] if i else [False]*3
        if [n > 25 for n in counts] != expected or min(counts) < 3:
            raise ValueError(f"{scope}: wrong wall selection on layer {i+1}: {counts}")


def check_span(layer, center):
    # The two horizontal walls over the clear 12 mm span stay straight.
    long = [(a, b) for (a, b), (role, *_) in zip(layer.segments, layer.beads)
            if role == "Overhang wall" and min(a[0], b[0]) < center - 5
            and max(a[0], b[0]) > center + 5 and abs(a[1]-b[1]) < .001]
    if len(long) != 2:
        raise ValueError(f"Expected two smooth bridge edges, got {long}")


def stats(layers, roles=("Outer wall", "Overhang wall")):
    beads = [b for layer in layers for b in layer.beads if b[0] in roles]
    length = sum(b[2] for b in beads)
    return length, sum(b[3] for b in beads), sum(b[1]*b[2] for b in beads)/length


def check(a, b, name, model, gen, cfg):
    if len(a) != len(b) or len(a) != (20 if model in ("arch-0", "process") else 10):
        raise ValueError(f"{name}: layer count")
    if any(abs(x.z-y.z) > .00001 for x, y in zip(a, b)):
        raise ValueError(f"{name}: layer heights")
    for job, center in ((a, 14), (b, 100)):
        if model == "hole":
            check_scope(job, center, cfg["fuzzy_skin"])
            if cfg.get("overhang_reverse"):
                for i, layer in enumerate(job):
                    # Classic and Arachne can choose different loop orders.
                    directions = {(r, d > 25): sign for r, _, sign, d in loops(layer)}
                    if i == 0:
                        baseline = directions
                    expected = {(r, contour): sign ^ bool(i % 2
                                and ((name == "steep_bore" and not contour)
                                     or (cfg["fuzzy_skin"] != "hole"
                                         and (contour or cfg["fuzzy_skin"] != "external")))
                                and (r == "Inner wall" or not cfg["overhang_reverse_internal_only"]))
                                for (r, contour), sign in baseline.items()}
                    if len(directions) != 4 or directions != expected:
                        raise ValueError(f"{name} layer {i+1}: {directions} vs {expected}")
        elif model == "arch-0":
            check_span(job[10], 40 if job is a else 100)
        else:
            if (len(job[0].walls) > 40) != bool(cfg.get("fuzzy_skin_first_layer")):
                raise ValueError(f"{name}: first layer")
            if cfg.get("fuzzy_skin_noise_type") == "ripple":
                check_ripple(job, center, gen, cfg)
            if name == "voronoi" and gen == "arachne" and not any("Overhang wall" in l.roles for l in job):
                raise ValueError("Missing overhangs on textured surface")
    start = 0 if cfg.get("fuzzy_skin_first_layer") else 1
    x, y = stats(a[start:]), stats(b[start:])
    errors = [abs(u/v-1) for u, v in zip(x, y)]
    if model in ("hole", "process"):
        u, v = (stats(job[start:], ("Inner wall",)) for job in (a, b))
        errors.extend(abs(r/s-1) for r, s in zip(u, v))
    print(gen+"_"+name, *(f"{u:.4f}/{v:.4f}" for u, v in zip(x, y)), f"{max(errors):.2%}", flush=True)
    # Random sampling differs on every reference run. Use aggregate
    # deposition and distance, plus the independent shape checks above.
    limit = .015 if cfg.get("fuzzy_skin_noise_type") == "ripple" else .05
    if max(errors) > limit:
        return gen+"_"+name


def run(orca, inspect):
    print("case length_mm filament_mm mean_width_mm max_delta (Rust/Orca)")
    failures = []
    for gen, name, model, extra in cases():
        cfg = dict(wall_loops=1 if model == "arch-0" else 2, top_shell_layers=0,
                   bottom_shell_layers=0, sparse_infill_density="0%", brim_type="no_brim",
                   fuzzy_skin="external", resolution=.001, initial_layer_line_width=.4,
                   retraction_length=0, wipe=0, high_precision_gcode=1)
        cfg.update({k: int(v) if isinstance(v, bool) else v for k, v in extra.items()})
        fixture = Path("fixtures", model+".stl").resolve()
        ours, times, previous = [], [], None
        for _ in range(3 if name in ("profile", "dense") else 1):
            with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
                folder = Path(tmp).resolve()
                ref = reference(orca, fixture, gen, folder, overrides=cfg, timings=times)
                profile = folder/"options.json"
                profile.write_text(json.dumps(cfg))
                start = time.perf_counter()
                code = subprocess.check_output([inspect, fixture, "--profile", profile,
                                                "--wall-generator", gen], text=True, stderr=subprocess.PIPE)
                ours.append((time.perf_counter()-start)*1000)
            if previous is not None and previous != code:
                raise ValueError("Non-deterministic Rust output")
            previous = code
        failure = check(parse(code, False), ref, name, model, gen, cfg)
        if failure:
            failures.append(failure)
        if len(ours) > 1:
            print(f"median_cli_ms {name} {median(ours):.2f}/{median(times):.2f}")
    if failures:
        raise ValueError("Mismatches: " + ", ".join(failures))


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("orca", type=Path)
    cli.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = cli.parse_args()
    run(args.orca.resolve(), args.inspect.resolve())
