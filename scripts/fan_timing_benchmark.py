"""Measure part fan event timing and verify the split Rust motion stream."""
import argparse
from dataclasses import dataclass
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from reference_suite import pair


def cases(models=False):
    base = json.loads(Path("examples/fan_timing.json").read_text())
    if models:
        for name in ("thin-wall", "slot", "split", "taper", "transition", "hole", "islands",
                     "bracket", "cylinder", "arch-0", "shelf", "window"):
            yield name, name, base
        for threshold in (0, 10, 25, 50, 75, 95):
            yield f"arch_{threshold}", "arch-0", base | dict(
                fan_speedup_overhangs=1, overhang_fan_threshold=f"{threshold}%")
        return
    for name, changes in (
        ("combined", {}),
        ("kick_only", dict(fan_speedup_time=0)),
        ("advance_only", dict(fan_kickstart=0)),
        ("negative", dict(fan_speedup_time=-.2)),
        ("only_overhangs", dict(fan_speedup_overhangs=1)),
        ("minimum_lead", dict(fan_speedup_time=.001, fan_kickstart=0)),
        ("relative", dict(use_relative_e_distances=1)),
        ("standard", dict(high_precision_gcode=0)),
        ("no_comments", dict(gcode_comments=0)),
        ("classic", dict(wall_generator="classic")),
        ("slow", dict(slow_down_for_layer_cooling=1)),
        ("auxiliary", dict(auxiliary_fan=1, additional_cooling_fan_speed=61, activate_air_filtration=1)),
        ("ramp", dict(full_fan_speed_layer=5)),
        ("pwm_floor", dict(full_fan_speed_layer=5, part_cooling_fan_min_pwm=35)),
        ("small_step", dict(fan_speedup_time=0, internal_bridge_fan_speed=45)),
        ("no_bridge", dict(enable_overhang_bridge_fan=0)),
        ("long_pulse", dict(fan_kickstart=1.5)),
        ("interrupted", dict(fan_kickstart=3, overhang_fan_threshold="0%")),
        ("outer", dict(overhang_fan_threshold="0%")),
        ("outer_relative", dict(overhang_fan_threshold="0%", use_relative_e_distances=1)),
        ("outer_standard", dict(overhang_fan_threshold="0%", high_precision_gcode=0)),
        ("outer_slow", dict(overhang_fan_threshold="0%", slow_down_for_layer_cooling=1)),
    ):
        yield name, "cube", base | changes
    for t in (.025, .04, .075, .1, .14, .3, .5, 1, 2):
        yield f"lead_{t}", "cube", base | dict(fan_speedup_time=t)


@dataclass
class Segment:
    layer: int
    start: tuple
    end: tuple
    speed: float
    delta: float


def parse(text, reference):
    # Use the same time origin as the layer cooling benchmark. Clocks
    # pause between the last XY move and the next layer's first extrusion.
    layer, speed, elapsed = -1, 0., 0.
    started = relative = ending = False
    pos = (0., 0., 0.)
    e = 0.
    changes, moves = [], []
    for line in text.splitlines():
        if line.startswith(";LAYER_CHANGE" if reference else ";LAYER:"):
            layer += 1
            started = False
        if line.startswith(";TYPE:Custom") and layer >= 0:
            ending = True
        words = line.partition(";")[0].split()
        if not words:
            continue
        cmd = words[0]
        if cmd == "M106":
            changes.append((tuple(words), elapsed))
        if ending:
            continue
        if cmd in ("M83", "M82"):
            relative = cmd == "M83"
        if cmd in ("G91", "G2", "G3"):
            raise ValueError(f"Expected absolute linear XYZ: {line}")
        if cmd not in ("G0", "G1", "G92"):
            continue
        values = {w[0]: float(w[1:]) for w in words[1:] if w[0] in "XYZEF"}
        if not all(map(math.isfinite, values.values())):
            raise ValueError(line)
        if cmd == "G92":
            e = values.get("E", e)
            continue
        speed = values.get("F", speed)
        delta = values.get("E", 0) if relative else values.get("E", e) - e
        e += delta
        end = tuple(values.get(k, v) for k, v in zip("XYZ", pos))
        if layer >= 0 and end != pos:
            if speed <= 0:
                raise ValueError("Invalid feedrate")
            moves.append(Segment(layer, pos, end, speed, delta))
            if "E" in values:
                started = True
            if started:
                elapsed += 60*math.dist(pos, end)/speed
        pos = end
    if not moves or not changes:
        raise ValueError("Missing G-code")
    return changes, moves


def verify(original, scheduled, resolution):
    """Match every original endpoint and the E sum of all its fragments."""
    cursor = 0
    worst = 0.
    for move in original:
        total = 0.
        previous = 0.
        d = math.dist(move.start, move.end)
        while True:
            part = scheduled[cursor]
            cursor += 1
            if part.layer != move.layer or part.speed != move.speed:
                raise ValueError("Speed or layer changed")
            t = sum((x-a)*(b-a) for a,b,x in zip(move.start, move.end, part.end)) / (d*d)
            projection = tuple(a + t*(b-a) for a,b in zip(move.start, move.end))
            if not previous < t <= 1+1e-8 or math.dist(projection, part.end) > resolution:
                raise ValueError("Path changed at fan event")
            previous = t
            total += part.delta
            if part.end == move.end:
                break
        worst = max(worst, abs(total - move.delta))
    if cursor != len(scheduled) or worst > 1e-8:
        raise ValueError(f"Extrusion changed by up to {worst} mm")
    return len(scheduled)-len(original)


def run(orca, inspect, repeats, models, strict):
    print("case events_R/O exact_sequence max_delta_ms Rust_splits CLI_median_ms_R/O")
    count = exact = passed = splits = 0
    elapsed = []
    for name, fixture, settings in cases(models):
        outputs, times = pair(orca, inspect, fixture, settings, repeats)
        elapsed.append(times)
        (left, moves), (right, _) = (parse(t, i) for i, t in enumerate(outputs))
        with tempfile.TemporaryDirectory() as folder:
            profile = Path(folder)/"baseline.json"
            profile.write_text(json.dumps(settings | dict(fan_speedup_time=0, fan_kickstart=0)))
            source = subprocess.run([inspect, Path("fixtures", fixture+".stl"), "--profile", profile],
                                    capture_output=True, check=True, text=True).stdout
        added = verify(parse(source, False)[1], moves, .0001 if settings["high_precision_gcode"] else .001)
        same = [c for c, _ in left] == [c for c, _ in right]
        drift = max(abs(a-b)*1000 for (_,a),(_,b) in zip(left, right)) if same else math.inf
        print(f"{name} {len(left)}/{len(right)} {int(same)} {drift:.3f} {added} "
              f"{times[0]:.3f}/{times[1]:.3f}", flush=True)
        passed += drift <= 5.
        exact += same
        count += 1
        splits += added
    print(f"commands={exact}/{count} within_5ms={passed}/{count} splits={splits} "
          f"CLI_ms={median(a for a, _ in elapsed):.3f}/{median(b for _, b in elapsed):.3f}")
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
