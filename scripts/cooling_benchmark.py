"""Compare fan sequences, active PWM, feedrates, layer times and pressure advance."""
import argparse
from collections import defaultdict
import json
import math
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from flow_benchmark import commands
from reference_suite import pair


def cases(models):
    base = json.loads(Path("examples/cooling.json").read_text())
    aux = dict(auxiliary_fan=1, additional_cooling_fan_speed=61, activate_air_filtration=1)
    first = dict(close_fan_the_first_x_layers=0, initial_layer_fan_speed=10, full_fan_speed_layer=5)
    roles = dict(slow_down_for_layer_cooling=0, fan_max_speed=40, overhang_fan_speed=80,
                 internal_bridge_fan_speed=90)
    if models:
        for name in ("thin-wall", "rib", "medium", "split", "taper", "fin", "transition", "slot",
                     "hole", "islands", "bracket", "cylinder", "arch-0", "shelf", "window"):
            yield name, name, base
        for threshold in (0, 10, 25, 50, 75, 95):
            yield f"bridge_{threshold}", "arch-0", base | roles | dict(overhang_fan_threshold=f"{threshold}%")
        yield "support", "arch-0", base | roles | dict(
            enable_support=1, support_type="normal(auto)", support_material_interface_fan_speed=67)
        return
    for name, changes in (
        ("default", {}),
        ("no_slow", dict(slow_down_for_layer_cooling=0)),
        ("speed_ramp", dict(slow_down_for_layer_cooling=0, slow_down_layers=5)),
        ("fan_ramp", first),
        ("zero_start", first | dict(initial_layer_fan_speed=-1)),
        ("aux", aux | first),
        ("delayed", aux | first | dict(close_fan_the_first_x_layers=2)),
        ("after_only", aux | dict(activate_air_filtration_during_print=0, complete_print_exhaust_fan_speed=37)),
        ("during_only", aux | dict(activate_air_filtration_on_completion=0, during_print_exhaust_fan_speed=65)),
        ("no_filter", aux | dict(support_air_filtration=0)),
        ("pwm", first | dict(part_cooling_fan_min_pwm=40)),
        ("speed_floor", dict(fan_max_speed=61, slow_down_layer_time=10, slow_down_min_speed=20,
                             dont_slow_down_outer_wall=1)),
        ("keep_outer", dict(dont_slow_down_outer_wall=1)),
        ("proportional", dict(slow_down_min_speed=0)),
        ("always_on", dict(reduce_fan_stop_start_freq=1, fan_min_speed=43,
                           fan_cooling_layer_time=1, slow_down_layer_time=1)),
        ("short", dict(slow_down_layer_time=2.5, fan_cooling_layer_time=15)),
        ("bridges_off", roles | dict(enable_overhang_bridge_fan=0)),
        ("bridge_low", roles | dict(internal_bridge_fan_speed=5)),
        ("internal_off", roles | dict(internal_bridge_fan_speed=0)),
        ("outer", roles | dict(overhang_fan_threshold="0%")),
        ("ironing", roles | dict(overhang_fan_threshold="0%", ironing_type="top", ironing_fan_speed=1)),
        ("classic", dict(wall_generator="classic")),
        ("relative", dict(use_relative_e_distances=1)),
        ("cap", dict(filament_max_volumetric_speed=2)),
    ):
        yield name, "cube", base | changes


def read(text, upstream):
    # All fixtures use linear XYZ, no wipes or retractions. Compare the
    # state applied to material, independent of ;LAYER_CHANGE placement.
    marker = ";LAYER_CHANGE" if upstream else ";LAYER:"
    fans, seconds = [], []
    feeds, active = defaultdict(set), defaultdict(set)
    pos, role, fan, speed = None, None, None, None
    started = False
    for line in text.splitlines():
        if line.startswith(marker):
            seconds.append(0.)
            started = False
        if line.startswith(";TYPE:"):
            role = line[6:].strip()
        words = line.partition(";")[0].split()
        if not words:
            continue
        if words[0] == "M106":
            fans.append(tuple(words))
            if words[1].startswith("S"):
                fan = int(words[1][1:])
        if words[0] in ("G2", "G3", "G91"):
            raise ValueError(f"Expected linear absolute moves: {line}")
        if words[0] not in ("G0", "G1") or not seconds:
            continue
        v = {w[0]: float(w[1:]) for w in words[1:] if w[0] in "XYEF"}
        speed = v.get("F", speed)
        if "X" not in v and "Y" not in v:
            continue
        start = pos
        pos = v.get("X", pos and pos[0]), v.get("Y", pos and pos[1])
        if role == "Custom":
            continue
        if "E" in v:
            started = True
            key = len(seconds)-1, role
            feeds[key].add(speed)
            active[key].add(fan)
        if started:
            seconds[-1] += 60*math.dist(pos, start)/speed
    if not feeds or not fans or any(s <= 0 or not math.isfinite(s) for s in seconds):
        raise ValueError("Missing or invalid layer timing")
    return fans, active, feeds, seconds


def run(orca, inspect, repeats, models, strict):
    print("case layers_R/O M106_R/O fan_exact PA_exact rates_within_1mm_min max_rate_delta_pct max_duration_delta_s CLI_ms_R/O")
    elapsed = []
    matched = exact = pressure = total = rates = within = 0
    for name, fixture, settings in cases(models):
        outputs, times = pair(orca, inspect, fixture, settings, repeats)
        elapsed.append(times)
        (a, pa, va, sa), (b, pb, vb, sb) = (read(t, i) for i, t in enumerate(outputs))
        fan = a == b and pa == pb
        adv = list(commands(outputs[0], False)) == list(commands(outputs[1], True))
        errors = []
        close = 0
        for key in va.keys() | vb.keys():
            left, right = sorted(va[key]), sorted(vb[key])
            if len(left) != len(right):
                errors.append(float("inf"))
                continue
            close += max(abs(x-y) for x, y in zip(left, right)) <= 1
            errors.append(max(100*abs(x-y)/y for x, y in zip(left, right)))
        duration = max(abs(x-y) for x, y in zip(sa, sb)) if len(sa) == len(sb) else float("inf")
        print(f"{name} {len(sa)}/{len(sb)} {len(a)}/{len(b)} {int(fan)} {int(adv)} {close}/{len(errors)} "
              f"{max(errors):.3f} {duration:.4f} {times[0]:.3f}/{times[1]:.3f}", flush=True)
        rates += len(errors)
        within += close
        exact += fan
        pressure += adv
        matched += fan and adv and close == len(errors) and duration <= .005
        total += 1
    print(f"fan={exact}/{total} PA={pressure}/{total} rates={within}/{rates} passed={matched}/{total} "
          f"CLI_ms={median(x for x, _ in elapsed):.3f}/{median(y for _, y in elapsed):.3f}")
    if strict and matched != total:
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--models", action="store_true")
    args = parser.parse_args()
    check_version(args.orca.resolve())
    run(args.orca.resolve(), args.inspect.resolve(), args.repeats, args.models, args.strict)
