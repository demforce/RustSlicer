"""Measure non-depositing moves on ten-layer models against OrcaSlicer 2.5.4."""
import argparse
from dataclasses import dataclass, field
import json
import math
from pathlib import Path
import subprocess
import tempfile

from compare_reference import parse
from reference_suite import reference
from wall_benchmark import filament


@dataclass
class Event:
    layer: int
    distance: float
    speed: float
    firmware: bool
    restart: float = 0.
    restart_speed: float = 0.
    peak: float = 0.
    xy: list = field(default_factory=list)
    lifts: list = field(default_factory=list)


def events(text, source, offset):
    result = []
    layer = -1
    e = feed = z = 0.
    relative = False
    current = None
    for line in text.splitlines():
        if line.startswith(";LAYER_CHANGE" if source else ";LAYER:"):
            layer += 1
        words = line.partition(";")[0].split()
        if not words:
            continue
        command = words[0]
        if command in ("M82", "M83"):
            relative = command == "M83"
        if command not in ("G0", "G1", "G92", "G10", "G11"):
            continue
        args = {w[0]: float(w[1:]) for w in words[1:] if w[0] in "XYZEF"}
        if command == "G92":
            e = args.get("E", e)
            continue
        feed = args.get("F", feed)
        z = args.get("Z", z)
        de = args.get("E", 0) if relative else args.get("E", e)-e
        e += de
        if layer < 0:
            continue
        xy = "X" in args or "Y" in args
        nominal = .2*(layer+1)+offset
        if command == "G10" or (not xy and de < -1e-8):
            if current:
                raise ValueError("Double retraction")
            current = Event(layer, -de, 0 if command == "G10" else feed, command == "G10")
        elif command == "G11" or (not xy and de > 1e-8):
            if not current or current.firmware != (command == "G11"):
                raise ValueError("Unpaired restart")
            if abs(z-nominal) > .00051:
                raise ValueError(f"Restart at Z{z}, expected {nominal}")
            current.restart = de
            current.restart_speed = 0 if command == "G11" else feed
            result.append(current)
            current = None
        elif current:
            if "Z" in args:
                # Orca repeats the apex Z on the flat approach.
                if z > nominal+current.peak+.00001:
                    current.lifts.append((xy, feed, z-nominal))
                current.peak = max(current.peak, z-nominal)
            if xy:
                current.xy.append((args["X"], args["Y"], feed))
                if abs(de) > .00001:
                    raise ValueError("Unexpected extrusion while travelling")
    if layer != 9:
        raise ValueError("Expected ten layers")
    return result, current  # The last pull has no matching restart.


def compare(case, a, b, diagnostic):
    ours, end = a
    ref, final = b
    if bool(end) != bool(final):
        raise ValueError(f"{case}: terminal pull")
    print(case, f"{len(ours)}/{len(ref)}",
          f"{sum(x.peak > .00051 for x in ours)}/{sum(x.peak > .00051 for x in ref)}",
          f"{sum(x.distance for x in ours):.4f}/{sum(x.distance for x in ref):.4f}",
          "diagnostic" if diagnostic else "checked", flush=True)
    if diagnostic:
        return
    if len(ours) != len(ref):
        raise ValueError(f"{case}: retraction count")
    pairs = list(zip(ours, ref))
    if end:
        pairs.append((end, final))
    for j, (x, y) in enumerate(pairs):
        if (x.layer, x.firmware) != (y.layer, y.firmware):
            raise ValueError(f"{case}: event {j} layer/firmware")
        for key in ("distance", "restart", "speed", "restart_speed", "peak"):
            first, second = getattr(x, key), getattr(y, key)
            if abs(first-second) > (.00051 if key == "peak" else .000021):
                raise ValueError(f"{case} event {j}: {key} {first}/{second}")
        if x is end:
            continue
        if x.xy and y.xy and abs(x.xy[-1][2]-y.xy[-1][2]) > .01:
            raise ValueError(f"{case} event {j}: travel feed {x.xy[-1][2]}/{y.xy[-1][2]}")
        if j and x.peak > .00051 and y.lifts:
            if x.lifts[0][:2] != y.lifts[0][:2]:
                raise ValueError(f"{case} event {j}: lift type or speed")
            if case.startswith("spiral"):
                if len(x.lifts) != len(y.lifts):
                    raise ValueError(f"{case} event {j}: spiral segments {len(x.lifts)}/{len(y.lifts)}")
                # Ignore rotations and translations, compare rise and chord length.
                for k, (p, q) in enumerate(zip(x.lifts, y.lifts)):
                    if abs(p[2]-q[2]) > .0011:
                        raise ValueError(f"{case} event {j}: spiral rise")
                    if k and k < len(x.lifts)-1:
                        chords = [math.dist(t.xy[k-1][:2], t.xy[k][:2]) for t in (x,y)]
                        if abs(chords[0]-chords[1]) > .003:
                            raise ValueError(f"{case} event {j}: spiral chord")


def run(orca, inspect):
    profile = json.loads(Path("examples/retraction.json").read_text())
    base = {k: v[0] if isinstance(v, list) else int(v) for k,v in profile.items()}
    base.update(sparse_infill_density="0%", top_shell_layers=0, bottom_shell_layers=0,
                resolution=.001, brim_type="no_brim", z_hop_types="Normal Lift",
                use_relative_e_distances=0)
    cases = [
        ("profile", "islands", {"z_hop_types": "Slope Lift", "use_relative_e_distances": 1}),
        ("normal", "cube", {}), ("bore", "hole", {}), ("two", "islands", {}),
        ("no_force", "cube", {"retract_when_changing_layer": 0}),
        ("disabled", "islands", {"retraction_length": 0, "retract_restart_extra": 0}),
        ("minimum", "islands", {"retraction_minimum_travel": 500}),
        ("never", "islands", {"retraction_minimum_travel": 500, "retract_when_changing_layer": 0}),
        ("no_hop", "islands", {"z_hop": 0}),
        ("limits", "islands", {"retract_lift_above": .4, "retract_lift_below": .8,
                               "retraction_minimum_travel": .01}),
        ("limits_change", "cube", {"retract_lift_above": .4, "retract_lift_below": .8}),
        ("offset", "islands", {"z_offset": .02}),
        ("bottom", "islands", {"retract_lift_enforce": "Bottom Only"}),
        ("both", "islands", {"retract_lift_enforce": "Top and Bottom"}),
        ("top", "islands", {"retract_lift_enforce": "Top Only"}),
        ("firmware", "islands", {"use_firmware_retraction": 1}),
        ("standard", "islands", {"high_precision_gcode": 0}),
        ("relative", "islands", {"use_relative_e_distances": 1, "high_precision_gcode": 0}),
        ("reload", "hole", {"deretraction_speed": 0, "retraction_speed": 36,
                           "retraction_length": 1.2, "retract_restart_extra": -.045}),
        ("speed", "islands", {"initial_layer_travel_speed": 45, "travel_speed_z": 0}),
        ("slope", "islands", {"z_hop_types": "Slope Lift", "travel_slope": 40}),
        ("short", "cube", {"z_hop_types": "Slope Lift", "travel_slope": 3}),
        ("auto", "islands", {"z_hop_types": "Auto Lift"}),
        ("spiral", "islands", {"z_hop_types": "Spiral Lift", "travel_slope": 3}),
        ("spiral_coarse", "islands", {"z_hop_types": "Spiral Lift", "resolution": .01}),
        ("override", "hole", {"filament_retraction_length": .47, "filament_z_hop": .35,
                              "filament_retraction_speed": 27, "filament_deretraction_speed": 33}),
    ]
    ordinary = {"retract_when_changing_layer": 0}
    fill = ordinary | {"wall_loops": 2, "sparse_infill_density": "15%"}
    unlinked = fill | {"infill_anchor_max": 0, "retraction_minimum_travel": .1}
    cases += [("auto_order", "islands", ordinary), ("bore_order", "hole", ordinary),
              ("infill", "islands", fill), ("reduce", "islands", fill | {"reduce_infill_retraction": 1})]
    diagnostics = [("crossing", "hole", unlinked),
                   ("concealed", "hole", unlinked | {"reduce_infill_retraction": 1})]
    print("case completed lifts retracted_mm_excluding_end (Rust/Orca)")
    for case, name, changes in cases + diagnostics:
        options = base | changes
        cli = options | {"wipe": 0}
        if options["use_relative_e_distances"]:
            cli["layer_change_gcode"] = "G92 E0"
        fixture = Path("fixtures", name+".stl").resolve()
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            directory = Path(tmp).resolve()
            ref = reference(orca, fixture, "arachne", directory, overrides=cli)
            path = directory/"travel.json"
            path.write_text(json.dumps(options))
            code = subprocess.check_output([inspect, fixture, "--profile", path],
                                           stderr=subprocess.PIPE, text=True)
            rust = parse(code, False)
            if abs(filament(rust, "Outer wall") / filament(ref, "Outer wall") - 1) > .005:
                raise ValueError(f"{case}: deposited filament")
            source = (directory/"plate_1.gcode").read_text()
            offset = options.get("z_offset", 0)
            compare(case, events(code, False, offset), events(source, True, offset),
                    (case, name, changes) in diagnostics)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect.resolve())
