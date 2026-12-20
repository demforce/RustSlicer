"""Compare wipe segments, speed and the three retraction phases to OrcaSlicer 2.5.4."""
import argparse
from dataclasses import dataclass, field
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import time
import tempfile

from compare_reference import parse
from reference_suite import reference
from wall_benchmark import filament


@dataclass
class Wipe:
    before: float
    after: float = 0.
    restart: float = 0.
    legs: list = field(default_factory=list)


def events(text, open_path=False):
    result = []
    active = relative = False
    xy = (0., 0.)
    previous = None
    position = speed = before = 0.
    pending = None
    for line in text.splitlines():
        if line.startswith(";WIPE_START"):
            if active:
                raise ValueError("Nested wipe")
            active = True
            pending = Wipe(before)
            result.append(pending)
            before = 0.
        elif line.startswith(";WIPE_END"):
            if not active or not pending.legs:
                raise ValueError("Empty wipe")
            active = False
        words = line.partition(";")[0].split()
        if not words:
            continue
        command = words[0]
        if command in ("M82", "M83"):
            relative = command == "M83"
        if command not in ("G0", "G1", "G92"):
            continue
        args = {w[0]: float(w[1:]) for w in words[1:] if w[0] in "XYEF"}
        if command == "G92":
            position = args.get("E", position)
            continue
        speed = args.get("F", speed)
        delta = args.get("E", 0) if relative else args.get("E", position)-position
        position += delta
        if "X" in args or "Y" in args:
            end = (args.get("X", xy[0]), args.get("Y", xy[1]))
            if active:
                if delta > .00001:
                    raise ValueError("Extrusion within wipe")
                dx, dy = end[0]-xy[0], end[1]-xy[1]
                if open_path and not pending.legs:
                    # An open rib can print from either end. Its first wipe
                    # must retrace the last deposition, independent of order.
                    u, v = previous
                    if dx*u + dy*v >= 0 or abs(dx*v-dy*u) > .002*math.hypot(u, v):
                        raise ValueError("Wipe did not retrace the open path")
                pending.legs.append((dx, dy, speed, -delta))
            else:
                before = 0.
                if delta > 0:
                    previous = end[0]-xy[0], end[1]-xy[1]
                    pending = None
            xy = end
        elif delta < 0:
            if pending:
                pending.after -= delta
            else:
                before -= delta
        elif delta > 0:
            if pending:
                pending.restart += delta
                pending = None
            before = 0.
    if active:
        raise ValueError("Unterminated wipe")
    return result


def compare(case, a, b, diagnostic, report):
    def totals(wipes):
        legs = [leg for w in wipes for leg in w.legs]
        return len(wipes), len(legs), sum(math.hypot(*p[:2]) for p in legs), sum(p[3] for p in legs)
    if report:
        print(case, *(f"{x:.5f}/{y:.5f}" if i >= 2 else f"{x}/{y}"
                      for i, (x, y) in enumerate(zip(totals(a), totals(b)))),
              "diagnostic" if diagnostic else "checked", flush=True)
    if diagnostic:
        return
    if len(a) != len(b) or (not a and case not in ("disabled", "zero_distance")):
        raise ValueError(f"{case}: wipe count")
    for j, (ours, ref) in enumerate(zip(a, b)):
        for phase in ("before", "after", "restart"):
            if abs(getattr(ours, phase)-getattr(ref, phase)) > .000021:
                raise ValueError(f"{case} event {j}: {phase} {ours}/{ref}")
        if case == "hole":
            # The rounded bore has different corner tessellation.
            x, y = totals([ours]), totals([ref])
            if abs(x[2]-y[2]) > .002 or abs(x[3]-y[3]) > .000021 or any(
                    abs(p[2]-ref.legs[0][2]) > .01 for p in ours.legs + ref.legs):
                raise ValueError(f"{case} event {j}: {ours}/{ref}")
            continue
        if len(ours.legs) != len(ref.legs):
            raise ValueError(f"{case} event {j}: segments {ours}/{ref}")
        for x, y in zip(ours.legs, ref.legs):
            # Island order and seam angle can differ. The cube also checks direction.
            if (abs(math.hypot(*x[:2])-math.hypot(*y[:2])) > .002
                    or case.startswith("cube") and math.dist(x[:2], y[:2]) > .002
                    or abs(x[2]-y[2]) > .01 or abs(x[3]-y[3]) > .000021):
                raise ValueError(f"{case} event {j}: segment {x}/{y}")


def settings():
    profile = json.loads(Path("examples/wipe.json").read_text())
    base = {k: v[0] if isinstance(v, list) else int(v) if isinstance(v, bool) else v for k,v in profile.items()}
    base.update(sparse_infill_density="0%", top_shell_layers=0, bottom_shell_layers=0,
                resolution=.001, brim_type="no_brim", z_hop=0, reduce_infill_retraction=0,
                filament_max_volumetric_speed=12, outer_wall_speed=35, initial_layer_speed=18, use_relative_e_distances=0)
    return base


def run(orca, inspect):
    base = settings()
    cases = [
        ("cube_profile", "cube", {}), ("islands", "islands", {}), ("hole", "hole", {}),
        ("order_large", "order-large", {}),
        ("rib", "rib", {}), ("taper", "taper", {}), ("short_rib", "rib", {"wipe_distance": 25}),
        ("disabled", "cube", {"wipe": 0}), ("zero_distance", "islands", {"wipe_distance": 0}),
        ("cube_only", "cube", {"retraction_length": 0}),
        ("cube_relative", "cube", {"use_relative_e_distances": 1}),
        ("cube_precise", "cube", {"use_relative_e_distances": 1, "high_precision_gcode": 1}),
        ("cube_corner", "cube", {"wipe_distance": 9}),
        ("cube_clipped", "cube", {"wipe_distance": 50}),
        ("cube_seam", "cube", {"seam_gap": "0%"}),
        ("cube_terminal", "cube", {"retract_when_changing_layer": 0}),
        ("cube_capped", "cube", {"wipe_distance": .25, "wipe_speed": 80}),
        ("cube_slow", "cube", {"wipe_speed": 4}),
        ("cube_role", "cube", {"role_based_wipe_speed": 1}),
        ("cube_flow", "cube", {"role_based_wipe_speed": 1, "filament_max_volumetric_speed": 2}),
        ("cube_lift", "cube", {"z_hop": .4, "z_hop_types": "Slope Lift"}),
        ("cube_after", "cube", {"retract_after_wipe": "100%", "retract_before_wipe": "0%"}),
        ("cube_before", "cube", {"retract_before_wipe": "100%"}),
        ("cube_both", "cube", {"retract_before_wipe": "80%", "retract_after_wipe": "50%"}),
        ("cube_during", "cube", {"retract_after_wipe": "0%", "retract_before_wipe": "0%",
                                  "retraction_speed": 40}),
        ("cube_extra", "cube", {"retract_restart_extra": .045}),
        ("cube_override", "cube", {"wipe": 0, "filament_wipe": 1, "filament_wipe_distance": 1.25,
                                    "filament_retract_before_wipe": "60%", "filament_retract_after_wipe": "25%"}),
    ]
    diagnostics = [("thin", "thin-wall", {}), ("bracket", "bracket", {}),
                   ("linked", "hole", {"sparse_infill_density": "20%", "reduce_crossing_wall": 1})]
    print("case wipes segments XY_mm during_mm (Rust/Orca)")
    for case, name, changes in cases + diagnostics:
        options = base | changes
        cli = options.copy()
        if options["use_relative_e_distances"]:
            cli["layer_change_gcode"] = "G92 E0"
        fixture = Path("fixtures", name+".stl").resolve()
        times, ref_times = [], []
        repeats = 3 if case == "order_large" else 1
        for _ in range(repeats):
            with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
                directory = Path(tmp).resolve()
                ref = reference(orca, fixture, "arachne", directory, overrides=cli, timings=ref_times)
                path = directory/"wipe.json"
                path.write_text(json.dumps(options))
                start = time.perf_counter()
                code = subprocess.check_output([inspect, fixture, "--profile", path],
                                               stderr=subprocess.PIPE, text=True)
                times.append(1000*(time.perf_counter()-start))
                source = (directory/"plate_1.gcode").read_text()
            diagnostic = (case, name, changes) in diagnostics
            open_path = name in ("rib", "taper")
            compare(case, events(code, open_path), events(source, open_path), diagnostic, len(times) == repeats)
            if not diagnostic and abs(filament(parse(code, False), "Outer wall") / filament(ref, "Outer wall") - 1) > .005:
                raise ValueError(f"{case}: deposited filament")
        if repeats > 1:
            print(f"median_cli_ms {median(times):.2f}/{median(ref_times):.2f}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect.resolve())
