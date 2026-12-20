"""Measure exported small-area filament corrections and pressure advance vs OrcaSlicer."""
import argparse
import json
from pathlib import Path
from statistics import median

from arc_benchmark import paths
from bridge_support_benchmark import check_version
from reference_suite import pair

SOLIDS = {"Top surface", "Bottom surface", "Internal solid infill"}
PA = {"M900", "M572", "M233", "SET_PRESSURE_ADVANCE"}


def cases(models):
    profile = json.loads(Path("examples/flow.json").read_text())
    if models:
        for name in ("thin-wall", "rib", "medium", "split", "taper", "fin", "transition", "slot",
                     "hole", "islands", "bracket", "cylinder", "arch-0", "shelf", "window"):
            yield name, name, profile
        return
    for firmware in ("marlin", "marlin2", "klipper", "reprapfirmware", "repetier"):
        for adaptive in (0, 1):
            yield f"{firmware}_{adaptive}", "cube", profile | dict(gcode_flavor=firmware,
                                                                    adaptive_pressure_advance=adaptive)
    for pattern in ("rectilinear", "alignedrectilinear", "monotonic", "monotonicline", "concentric"):
        yield pattern, "cube", profile | dict(top_surface_pattern=pattern, bottom_surface_pattern=pattern,
                                              internal_solid_infill_pattern=pattern)
    for label, change in (
        ("linear", dict(small_area_infill_flow_compensation_model="0,0.2;8,1")),
        ("custom", dict(small_area_infill_flow_compensation_model="0,0;1,0.5;8,1")),
        ("short", dict(small_area_infill_flow_compensation_model="0,0;0.2,0.5;0.5,1")),
        ("one_curve", dict(adaptive_pressure_advance_model="0.05,1,1000\n0.04,3,1000\n0.03,5,1000")),
        ("three_curves", dict(adaptive_pressure_advance_model=profile["adaptive_pressure_advance_model"] +
                              "\n0.056,1,700\n0.033,4,700\n0.032,8,700")),
        ("low_cap", dict(filament_max_volumetric_speed=2)),
        ("relative", dict(use_relative_e_distances=1)),
        ("no_comments", dict(gcode_comments=0)),
        ("classic", dict(wall_generator="classic")),
        ("within", dict(adaptive_pressure_advance_overhangs=1)),
        ("no_pressure", dict(enable_pressure_advance=0)),
        ("no_comp", dict(small_area_infill_flow_compensation=0)),
    ):
        yield label, "cube", profile | change


def commands(text, upstream):
    marker = ";LAYER_CHANGE" if upstream else ";LAYER:"
    layer, role = -1, ""
    for line in text.splitlines():
        if line.startswith(marker):
            layer += 1
        if line.startswith(";TYPE:") and not line.startswith(";TYPE:Custom"):
            role = line[6:].strip()
        words = line.partition(";")[0].split()
        if words and words[0] in PA:
            yield layer, role, tuple(words)


def filament(text, upstream):
    layers = paths(text, upstream, "disabled", .0001)
    return {(i, role): sum(m.filament for m in layer if m.role == role)
            for i, layer in enumerate(layers) for role in SOLIDS
            if any(m.role == role for m in layer)}


def run(orca, inspect, repeats, strict, models):
    print("case PA_commands_R/O PA_exact solid_E_before_R/O_mm solid_E_after_R/O_mm "
          "max_factor_delta_pp CLI_median_R/O_ms")
    elapsed = []
    matched = passed = count = solid_cases = 0
    for name, fixture, settings in cases(models):
        # Keep both slicers at programmed speeds to isolate the flow model.
        extra = dict(slow_down_for_layer_cooling=0)
        base = settings | dict(small_area_infill_flow_compensation=0)
        before, _ = pair(orca, inspect, fixture, base, 1, reference_only=extra)
        after, times = pair(orca, inspect, fixture, settings, repeats, reference_only=extra)
        elapsed.append(times)
        streams = [[list(commands(text, i)) for i, text in enumerate(pair_text)] for pair_text in (before, after)]
        if streams[0] != streams[1]:
            raise ValueError(f"{name}: changing compensation also changed pressure advance")
        left, right = streams[-1]
        exact = left == right and bool(left) == bool(settings["enable_pressure_advance"])
        values = [[filament(text, i) for i, text in enumerate(outputs)] for outputs in (before, after)]
        old, new = values
        # Compare against each slicer's own uncompensated paths, with a penalty
        # for missing roles. Widths and individual segments may differ.
        keys = set().union(*old, *new)
        error = max((100*abs(new[0][k]/old[0][k]-new[1][k]/old[1][k])
                     if all(k in v for v in old+new) else 100. for k in keys), default=0.)
        if not models and not keys:
            raise ValueError(f"{name}: missing solid infill")
        print(name, f"{len(left)}/{len(right)}", int(exact),
              *("%.6f/%.6f" % tuple(sum(v.values()) for v in group) for group in values),
              f"{error:.5f}" if keys else "-", "%.2f/%.2f" % times, flush=True)
        if keys:
            solid_cases += 1
            passed += error <= .02
        matched += exact
        count += 1
    print("median_of_medians_R/O_ms %.2f/%.2f" % tuple(map(median, zip(*elapsed))))
    print(f"same_PA_commands_by_role_and_layer {matched}/{count}")
    print(f"within_0.02_percentage_points_per_solid_role_and_layer {passed}/{solid_cases}")
    if strict and (matched != count or passed != solid_cases):
        raise ValueError("Flow or pressure mismatch")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--models", action="store_true", help="Explore alignment on varied geometries")
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--repeats", type=int, default=1)
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    check_version(args.orca.resolve())
    run(args.orca.resolve(), args.inspect.resolve(), args.repeats, args.strict, args.models)
