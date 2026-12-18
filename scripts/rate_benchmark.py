"""Measure resonance avoidance and volumetric smoothing in simulated G-code."""
import argparse
from collections import defaultdict
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from reference_suite import pair

SLOPE = "max_volumetric_extrusion_rate_slope"
SEGMENT = SLOPE+"_segment_length"


def cases(models):
    base = json.loads(Path("examples/rates.json").read_text())
    if models:
        for name in ("thin-wall", "rib", "medium", "split", "slot", "taper", "fin", "transition",
                     "hole", "islands", "bracket", "cylinder", "arch-0", "shelf", "window"):
            yield name, name, base
        return
    off = base | {SLOPE: 0}
    for v in (60, 70, 80, 94, 95, 96, 110, 120, 130):
        yield f"wall_{v}", "cube", off | dict(outer_wall_speed=v)
    for name, changes in (
        ("disabled", dict(resonance_avoidance=0)),
        ("custom", dict(min_resonance_avoidance_speed=30, max_resonance_avoidance_speed=45,
                        outer_wall_speed=35)),
        ("cap_low", dict(filament_max_volumetric_speed=6, outer_wall_speed=125)),
        ("cap_high", dict(filament_max_volumetric_speed=7, outer_wall_speed=125)),
        ("initial", dict(initial_layer_speed=80)),
        ("small", dict(small_perimeter_threshold=40, small_perimeter_speed=82)),
        ("ramp", dict(slow_down_layers=4)),
    ):
        yield name, "cube", off | changes
    for name, changes in (
        ("combined", {}),
        ("external", dict(extrusion_rate_smoothing_external_perimeter_only=1)),
        ("relative", dict(use_relative_e_distances=1)),
        ("classic", dict(wall_generator="classic")),
        ("cooling", dict(slow_down_for_layer_cooling=1, slow_down_layer_time=5)),
        ("standard", dict(high_precision_gcode=0)),
        ("slow_outer", dict(outer_wall_speed=45)),
        ("fast_inner", dict(inner_wall_speed=115, outer_wall_speed=45)),
    ):
        yield name, "cube", base | changes
    for slope in (1, 5, 15, 30, 50, 100, 300, 350):
        yield f"slope_{slope}", "cube", base | {SLOPE:slope}
    for segment in (.5, 1, 1.5, 2, 4, 5):
        yield f"segment_{segment}", "cube", base | {SEGMENT: segment}


def read(text, reference):
    """Keep ordered speed runs and deposition time per layer and feature."""
    layer, role, speed, e = -1, None, 0., 0.
    pos = (0., 0.)
    relative = False
    moves = []
    rates = defaultdict(list)
    durations = defaultdict(float)
    for line in text.splitlines():
        if line.startswith(";LAYER_CHANGE" if reference else ";LAYER:"):
            layer += 1
        if line.startswith(";TYPE:"):
            role = line[6:].strip()
        words = line.partition(";")[0].split()
        if not words:
            continue
        cmd = words[0]
        if cmd in ("M83", "M82"):
            relative = cmd == "M83"
        if cmd in ("G91", "G2", "G3"):
            raise ValueError(f"Expected absolute linear XYZ: {line}")
        if cmd not in ("G0", "G1", "G92"):
            continue
        v = {w[0]:float(w[1:]) for w in words[1:] if w[0] in "XYEF"}
        if cmd == "G92":
            e = v.get("E", e)
            continue
        speed = v.get("F", speed)
        delta = v.get("E", 0) if relative else v.get("E", e) - e
        e += delta
        start = pos
        pos = v.get("X",pos[0]), v.get("Y",pos[1])
        if layer < 0 or role in (None, "Custom") or "E" not in v or start == pos:
            continue
        if speed <= 0 or delta < 0 or not all(map(math.isfinite, (*pos, delta, speed))):
            raise ValueError(line)
        key = layer, role
        moves.append((key, start, pos, delta))
        if not rates[key] or speed != rates[key][-1]:
            rates[key].append(speed)
        durations[key] += 60*math.dist(start, pos)/speed
    if not moves:
        raise ValueError("No extrusion")
    return rates, durations, moves


def verify(original, scheduled, tolerance):
    cursor = 0
    for key, start, end, amount in original:
        total = previous = 0.
        while True:
            feature, _, point, e = scheduled[cursor]
            cursor += 1
            total += e
            t = sum((x-a)*(b-a) for a,b,x in zip(start,end,point))/math.dist(start,end)**2
            proj = tuple(a+t*(b-a) for a,b in zip(start,end))
            if key != feature or not previous < t <= 1+1e-8 or math.dist(proj, point)>tolerance:
                raise ValueError(f"Path changed at {key}, {point}")
            previous = t
            if end == point:
                break
        if abs(total-amount)>1e-8:
            raise ValueError(f"Extrusion changed at {key}: {amount} to {total}")
    if cursor != len(scheduled):
        raise ValueError("Extra movements")


def run(orca, inspect, repeats, models, strict):
    print("case feed_runs_matched_by_layer_role duration_within_5ms max_delta_ms "
          "moves_R/O splits CLI_median_ms_R/O")
    count = passed = matches = groups = splits = accurate = 0
    elapsed = []
    for name, fixture, settings in cases(models):
        outputs, times = pair(orca, inspect, fixture, settings, repeats)
        elapsed.append(times)
        (a, da, moves), (b, db, other) = (read(t,i) for i,t in enumerate(outputs))
        with tempfile.TemporaryDirectory() as folder:
            profile = Path(folder)/"baseline.json"
            profile.write_text(json.dumps(settings | {SLOPE:0, "resonance_avoidance":0}))
            source = subprocess.run([inspect, Path("fixtures", fixture+".stl"), "--profile", profile],
                                    capture_output=True, check=True, text=True).stdout
        original = read(source,False)[2]
        verify(original, moves, .00015 if settings["high_precision_gcode"] else .0015)
        keys = a.keys() | b.keys()
        same = sum(len(a[k])==len(b[k]) and all(abs(x-y)<=1 for x,y in zip(a[k],b[k])) for k in keys)
        errors = [abs(da[k]-db[k])*1000 for k in keys]
        close = sum(e<=5 for e in errors)
        extra = len(moves)-len(original)
        print(f"{name} {same}/{len(keys)} {close}/{len(keys)} {max(errors):.3f} "
              f"{len(moves)}/{len(other)} {extra} {times[0]:.3f}/{times[1]:.3f}",flush=True)
        if not models:
            for k in sorted(keys):
                if len(a[k]) != len(b[k]):
                    print(f"  layer {k[0]+1} {k[1]} run counts {len(a[k])}/{len(b[k])}")
                else:
                    for index, (x, y) in enumerate(zip(a[k],b[k]), 1):
                        if abs(x-y)>1:
                            print(f"  layer {k[0]+1} {k[1]} run {index}: {x/60:.3f}/{y/60:.3f} mm/s")
        passed += same==close==len(keys)
        matches += same
        accurate += close
        groups += len(keys)
        count += 1
        splits += extra
    print(f"ordered_feed={matches}/{groups} duration={accurate}/{groups} passed={passed}/{count} "
          f"splits={splits} CLI_ms={median(a for a, _ in elapsed):.3f}/{median(b for _, b in elapsed):.3f}")
    if strict and passed != count:
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--models", action="store_true")
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--repeats", type=int, default=1)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    run(args.orca.resolve(), args.inspect.resolve(), args.repeats, args.models, args.strict)
