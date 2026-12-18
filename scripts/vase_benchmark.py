"""Measure continuous vase turns, including zero-flow final moves, versus OrcaSlicer 2.5.4."""
import argparse
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time

from bridge_support_benchmark import check_version
from compare_reference import parse
from conical_benchmark import center
from reference_suite import reference


def cases():
    profile = json.loads(Path("examples/vase.json").read_text())
    for name in ("cube", "slope", "bracket", "cylinder", "hole", "islands"):
        yield name, name, profile.copy()
    for label, name, changes in [
        ("untapered", "cube", dict(spiral_starting_flow_ratio=1, spiral_finishing_flow_ratio=1)),
        ("zero", "cube", dict(spiral_starting_flow_ratio=0, spiral_finishing_flow_ratio=0)),
        ("absolute", "cube", dict(use_relative_e_distances=0, spiral_mode_smooth=0)),
        ("classic", "cube", dict(wall_generator="classic")),
        ("clockwise", "cube", dict(wall_direction="cw")),
        ("offset", "cube", dict(z_offset=.17)),
        ("one_floor", "cube", dict(bottom_shell_layers=1)),
        ("three_floor", "cube", dict(bottom_shell_layers=3)),
        ("single_turn", "cube", dict(bottom_shell_layers=9)),
        ("skirt", "cube", dict(skirt_height=4, skirt_loops=1)),
        ("fine", "cube", dict(layer_height=.1, initial_layer_print_height=.1)),
        ("unsmoothed", "slope", dict(spiral_mode_smooth=0)),
        ("limited", "slope", dict(spiral_mode_max_xy_smoothing=.05)),
        ("percent", "slope", dict(spiral_mode_max_xy_smoothing="50%")),
        ("smooth_mm", "slope", dict(spiral_mode_max_xy_smoothing=.2)),
        ("slope_cw", "slope", dict(wall_direction="cw")),
        ("slope_classic", "slope", dict(wall_generator="classic")),
    ]:
        yield label, name, profile | changes


def walls(text, is_reference, origin, start):
    # The common parser treats zero E as travel. Here the last XY move
    # of a relative taper can have exactly zero flow and must be retained.
    marker = ";LAYER_CHANGE" if is_reference else ";LAYER:"
    layers = []
    role, relative, z, e = "", False, 0., 0.
    for line in text.splitlines():
        if line.startswith(marker):
            layers.append([])
        if line.startswith(";TYPE:"):
            role = line[6:].strip()
        words = line.partition(";")[0].split()
        if not words:
            continue
        command = words[0]
        if command in ("M82", "M83"):
            relative = command == "M83"
        if command not in ("G1", "G92"):
            continue
        fields = {v[0]: float(v[1:]) for v in words[1:] if v[0] in "XYZE"}
        z = fields.get("Z", z)
        if "E" not in fields:
            continue
        if command == "G92":
            e = fields["E"]
            continue
        de = fields["E"] - (0 if relative else e)
        e += de
        if len(layers) <= start or role != "Outer wall" or not {"X", "Y"} <= fields.keys():
            continue
        if de >= -1e-8:
            layers[-1].append((fields["X"]-origin[0], fields["Y"]-origin[1], z, de))
    turns = layers[start:]
    # A single rising layer can leave a final marker without any rim moves.
    if is_reference and len(turns) == 2 and not turns[-1]:
        turns.pop()
    if not turns or not all(turns):
        raise ValueError("Missing wall turns")
    return turns


def pair(orca, inspect, name, settings, repeats=1):
    fixture = Path("fixtures", name+".stl").resolve()
    mode = settings.get("wall_generator", "arachne")
    cli = settings.copy()
    if settings["use_relative_e_distances"]:
        cli["layer_change_gcode"] = "G92 E0"
    times, timings = [], []
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        directory = Path(tmp).resolve()
        profile = directory/"vase.json"
        profile.write_text(json.dumps(settings))
        previous = None
        for _ in range(repeats):
            ref = reference(orca, fixture, mode, directory, timings=timings, overrides=cli)
            start = time.perf_counter()
            result = subprocess.run([inspect, fixture, "--profile", profile], check=True,
                                    capture_output=True, text=True)
            times.append(1000*(time.perf_counter()-start))
            if previous and previous != result.stdout:
                raise ValueError("Non-deterministic output")
            previous = result.stdout
        rust = parse(result.stdout, False)
        text = (directory/"plate_1.gcode").read_text()
        floor = max(settings["bottom_shell_layers"], settings.get("skirt_height", 1))
        a = walls(result.stdout, False, center(rust), floor)
        b = walls(text, True, center(ref), floor)
        return a, b, median(times), median(timings)


def measure(a, b):
    xy = z = e = total = 0.
    if len(a) != len(b):
        return (math.inf,)*4
    for u, v in zip(a, b):
        if any(t[2]+1e-6 < s[2] for s, t in zip(u, u[1:])):
            raise ValueError("Descending spiral")
        left, right = sum(m[3] for m in u), sum(m[3] for m in v)
        total = max(total, abs(left-right)/max(right, 1e-8)*100)
        if len(u) != len(v):
            xy = z = e = math.inf
        for p, q in zip(u, v):
            xy = max(xy, math.dist(p[:2], q[:2]))
            z = max(z, abs(p[2]-q[2]))
            e = max(e, abs(p[3]-q[3]))
    return xy, z, e, total


def run(orca, inspect, repeats, strict):
    print("case turns_R/O max_XY_mm max_Z_mm max_E_mm max_turn_E_error_pct CLI_median_R/O_ms")
    moves = volume = count = 0
    for label, name, settings in cases():
        a, b, rt, ot = pair(orca, inspect, name, settings, repeats)
        xy, z, e, total = measure(a, b)
        count += 1
        exact = xy <= .002 and z <= .0011 and e <= .00005
        moves += exact
        volume += total <= 1.
        print(f"{label} {len(a)}/{len(b)} {xy:.5f} {z:.6f} {e:.7f} {total:.3f} {rt:.2f}/{ot:.2f}",
              flush=True)
        if strict and (not exact or total > 1.):
            raise ValueError(f"{label} differs from the reference")
    print(f"within_move_tolerance {moves}/{count} within_1pct_filament_per_turn {volume}/{count}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--strict", action="store_true")
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    check_version(args.orca.resolve())
    run(args.orca.resolve(), args.inspect.resolve(), args.repeats, args.strict)
