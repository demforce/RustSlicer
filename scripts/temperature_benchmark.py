"""Compare thermal commands and P2/P3 fans in order relative to deposition."""
import argparse
import json
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from reference_suite import pair


def cases(models):
    def scalar(v):
        if isinstance(v, list):
            return v[0]
        return int(v) if isinstance(v, bool) else v

    base = {k: scalar(v) for k, v in json.loads(Path("examples/temperature.json").read_text()).items()}
    if models:
        for name in ("thin-wall", "rib", "medium", "split", "taper", "fin", "transition", "slot",
                     "hole", "islands", "bracket", "cylinder", "arch-0", "shelf", "window"):
            yield name, name, base
        return
    for count in (1, 2, 3, 6):
        yield f"layers_{count}", f"thermal-{count}", base
    for flavor in ("marlin", "marlin2", "klipper", "reprapfirmware", "repetier"):
        yield flavor, "cube", base | dict(gcode_flavor=flavor)
        yield flavor + "_steady", "cube", dict(gcode_flavor=flavor, nozzle_temperature=200)
    plates = {"cool": "Cool Plate", "hot": "High Temp Plate", "eng": "Engineering Plate",
              "textured": "Textured PEI Plate", "textured_cool": "Textured Cool Plate",
              "supertack": "Supertack Plate"}
    all_beds = {f"{key}_plate_temp{suffix}": start + i
                for i, key in enumerate(plates)
                for suffix, start in (("_initial_layer", 58), ("", 45))}
    for key, name in plates.items():
        yield key + "_stock", "cube", dict(curr_bed_type=name)
        yield key, "cube", base | all_beds | dict(curr_bed_type=name)
    for name, changes in (
        ("no_first_heat", dict(nozzle_temperature_initial_layer=0, textured_plate_temp_initial_layer=0)),
        ("zero_next", dict(nozzle_temperature=0, textured_plate_temp=0)),
        ("no_chamber", dict(support_chamber_temp_control=0)),
        ("disabled", dict(activate_chamber_temp_control=0)),
        ("cold", dict(chamber_temperature=0)),
        ("no_aux", dict(auxiliary_fan=0)),
        ("immediate_aux", dict(close_fan_the_first_x_layers=0)),
        ("placeholder_only", dict(close_additional_fan_first_x_layers=4,
                                  additional_fan_full_speed_layer=7, first_x_layer_fan_speed=8)),
        ("raft", dict(raft_layers=2)),
        ("no_comments", dict(gcode_comments=0)),
        ("relative", dict(use_relative_e_distances=1)),
        ("kickstart", dict(fan_kickstart=.2, fan_speedup_time=.2, fan_speedup_overhangs=0)),
    ):
        yield name, "cube", base | changes


def events(text, upstream):
    # Orca writes some fan commands ahead of the layer marker. Count layers
    # already depositing instead, so that a late command still fails.
    layer = ";LAYER_CHANGE" if upstream else ";LAYER:"
    started = False
    count = 0
    trace = []
    for line in text.splitlines():
        if line.startswith(layer):
            started = False
            count += 1
        words = line.partition(";")[0].split()
        if not words:
            continue
        cmd = words[0]
        if (count and not started and cmd in ("G0", "G1")
                and any(w.startswith(("X", "Y")) for w in words)
                and any(w.startswith("E") for w in words)):
            trace.append(f"layer {count}")
            started = True
        if (cmd in ("M104", "M109", "M116", "M140", "M141", "M190", "M191")
                or (cmd == "G10" and any(w.startswith("S") for w in words))
                or (cmd == "M106" and words[1] in ("P2", "P3"))):
            trace.append(" ".join(words))
    if not started or not any(c == "M104 S0" for c in trace):
        raise ValueError("Missing deposition or thermal shutdown")
    return trace, count


def run(args):
    passed = total = commands = 0
    timings = []
    print("case layers_R/O commands_R/O exact CLI_ms_R/O")
    for label, model, settings in cases(args.models):
        results, times = pair(args.orca.resolve(), args.inspect.resolve(), model, settings, args.repeats)
        (ours, n), (ref, m) = (events(s, i) for i, s in enumerate(results))
        same = ours == ref
        print(f"{label} {n}/{m} {len(ours)-n}/{len(ref)-m} {int(same)} "
              f"{times[0]:.3f}/{times[1]:.3f}", flush=True)
        if not same:
            print("  Rust", ours, "\n  Orca", ref)
        timings.append(times)
        passed += same
        commands += len(ref)-m
        total += 1
    print(f"passed={passed}/{total} reference_commands={commands} "
          f"CLI_ms={median(x for x, _ in timings):.3f}/{median(y for _, y in timings):.3f}")
    if args.strict and passed != total:
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--models", action="store_true")
    options = parser.parse_args()
    if options.repeats < 1:
        parser.error("--repeats must be positive")
    check_version(options.orca.resolve())
    run(options)
