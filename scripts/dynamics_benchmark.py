"""Compare complete ordered motion command streams with OrcaSlicer on the same cube."""
import argparse
import json
from itertools import zip_longest
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from reference_suite import pair

COMMANDS = {"M201", "M202", "M203", "M204", "M205", "M207", "M566", "M593",
            "SET_VELOCITY_LIMIT", "SET_INPUT_SHAPER"}


def cases():
    profile = json.loads(Path("examples/dynamics.json").read_text())
    for name, changes in (
        ("base", {}),
        ("no_header", dict(emit_machine_limits_to_gcode=0)),
        ("shaper", dict(input_shaping_emit=1, input_shaping_type="MZV",
                        input_shaping_freq_x=53.2, input_shaping_freq_y=36.3,
                        input_shaping_damp_x=.135, input_shaping_damp_y=.215)),
        ("disable_shaper", dict(input_shaping_emit=1, input_shaping_type="Disable")),
        ("long_travel", dict(retraction_minimum_travel=0)),
        ("caps", dict(machine_max_acceleration_x=750, machine_max_acceleration_y=650,
                      machine_max_jerk_x=4, machine_max_jerk_y=3, machine_max_speed_z=18,
                      machine_max_speed_e=84, machine_max_junction_deviation=.006)),
        ("decel", dict(accel_to_decel_factor="60%", initial_layer_travel_acceleration=588,
                       initial_layer_travel_jerk=4.5)),
        ("no_decel", dict(accel_to_decel_enable=0, initial_layer_jerk=0, initial_layer_acceleration=0)),
        ("no_accel", dict(default_acceleration=0)),
        ("no_jerk", dict(default_jerk=0)),
    ):
        for flavor in ("marlin", "marlin2", "klipper", "reprapfirmware", "repetier"):
            yield name, flavor, profile | changes | dict(gcode_flavor=flavor, use_relative_e_distances=0)


def stream(text, upstream):
    marker = ";LAYER_CHANGE" if upstream else ";LAYER:"
    layer = -1
    for line in text.splitlines():
        if line.startswith(marker):
            layer += 1
            yield layer, "layer"
        if line.startswith(";TYPE:") and line.strip() != ";TYPE:Custom":
            yield layer, line.strip()
        parts = line.partition(";")[0].split()
        if parts and parts[0] in COMMANDS:
            yield layer, " ".join(parts)
    if layer != 9:
        raise ValueError(f"Expected 10 layers, found {layer+1}")


def roles(text, upstream):
    marker = ";LAYER_CHANGE" if upstream else ";LAYER:"
    layer, role, e = -1, "", 0.
    accel, jerk = 0., (0., 0.)
    states = {}
    for line in text.splitlines():
        if line.startswith(marker):
            layer += 1
        if line.startswith(";TYPE:"):
            role = line[6:].strip()
        parts = line.partition(";")[0].split()
        if not parts:
            continue
        if parts[0] == "M83":
            raise ValueError("Expected absolute extrusion")
        if parts[0] not in ("M204", "M205", "G92", "G1", "G2", "G3"):
            continue
        params = {w[0]: float(w[1:]) for w in parts[1:] if w[0] in "PXYE"}
        if parts[0] == "M204" and "P" in params:
            accel = params["P"]
        if parts[0] == "M205" and "X" in params:
            jerk = params["X"], params["Y"]
        if "E" in params:
            increase = params["E"] > e
            e = params["E"]
            if increase and parts[0] != "G92" and layer >= 0 and ("X" in params or "Y" in params):
                states.setdefault((layer, role), set()).add((accel, *jerk))
    return states


def models(orca, inspect, repeats, strict):
    """Check Marlin 2 print settings at actual extrusion moves, independent of travel order."""
    print("model layer_roles_R/O matching CLI_median_R/O_ms")
    profile = json.loads(Path("examples/dynamics.json").read_text())
    profile["use_relative_e_distances"] = 0
    count = passed = 0
    for fixture in ("cube", "cylinder", "hole", "arch-0", "bracket", "islands", "tube",
                    "thin-wall", "shelf", "taper", "fin", "window", "slot"):
        settings = profile if fixture != "slot" else profile | dict(wall_generator="classic", wall_loops=1)
        result, times = pair(orca, inspect, fixture, settings, repeats)
        ours, ref = [roles(text, i) for i, text in enumerate(result)]
        keys = ours.keys() | ref.keys()
        if not ref:
            raise ValueError(f"No reference extrusions for {fixture}")
        diff = [k for k in sorted(keys) if ours.get(k) != ref.get(k)]
        passed += len(keys)-len(diff)
        count += len(keys)
        print(fixture, f"{len(ours)}/{len(ref)}", len(keys)-len(diff), "%.2f/%.2f" % times, flush=True)
        for k in diff:
            print("  mismatch_R/O", k, ours.get(k), ref.get(k))
    print(f"same_extrusion_limits_per_role_and_layer {passed}/{count}")
    if strict and passed != count:
        raise ValueError("Extrusion limit mismatch")


def run(orca, inspect, repeats, strict):
    print("case flavor commands_R/O exact CLI_median_R/O_ms")
    passed = count = 0
    elapsed = []
    for name, flavor, settings in cases():
        output, times = pair(orca, inspect, "cube", settings, repeats)
        events = [list(stream(code, i)) for i, code in enumerate(output)]
        counts = [sum(cmd.split()[0] in COMMANDS for _, cmd in values) for values in events]
        diff = next(((a, b) for a, b in zip_longest(*events) if a != b), None)
        print(name, flavor, "%d/%d" % tuple(counts), int(diff is None), "%.2f/%.2f" % times, flush=True)
        if diff:
            print("  first_difference_R/O", *diff)
        elapsed.append(times)
        passed += diff is None
        count += 1
    print("median_of_medians_R/O_ms %.2f/%.2f" % tuple(map(median, zip(*elapsed))))
    print(f"same_ordered_commands_layers_and_roles {passed}/{count}")
    if strict and passed != count:
        raise ValueError("Motion command mismatch")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--models", action="store_true", help="Compare Marlin 2 per-layer, per-role print limits on varied models")
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    check_version(args.orca.resolve())
    compare = models if args.models else run
    compare(args.orca.resolve(), args.inspect.resolve(), args.repeats, args.strict)
