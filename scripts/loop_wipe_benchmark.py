"""Measure non-extruding external seam strokes and their following wipes."""
import argparse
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
from wipe_benchmark import events


def strokes(text):
    xy = None
    moves = []
    feed = 0.
    for line in text.splitlines():
        command, _, comment = line.partition(";")
        words = command.split()
        if not words or words[0] not in ("G0", "G1"):
            continue
        args = {w[0]: float(w[1:]) for w in words[1:] if w[0] in "XYEF"}
        feed = args.get("F", feed)
        if "X" not in args or "Y" not in args:
            continue
        end = args["X"], args["Y"]
        if comment.strip().startswith("move inwards before"):
            if "E" in args or xy is None:
                raise ValueError(f"Unexpected seam move {line}")
            moves.append(("exit" if "travel" in comment else "entry",
                          end[0]-xy[0], end[1]-xy[1], feed))
        xy = end
    return moves


def compare(case, code, source, aggregate):
    a, b = strokes(code), strokes(source)
    ours, ref = events(code), events(source)

    def totals(moves, wipes):
        return (*(sum(m[0] == key for m in moves) for key in ("entry", "exit")),
                len(wipes), sum(len(w.legs) for w in wipes),
                sum(math.hypot(*p[:2]) for w in wipes for p in w.legs))

    print(case, *(f"{x}/{y}" if i < 4 else f"{x:.4f}/{y:.4f}"
                  for i, (x, y) in enumerate(zip(totals(a, ours), totals(b, ref)))),
          "aggregate" if aggregate else "checked", flush=True)
    if len(a) != len(b) or len(ours) != len(ref):
        raise ValueError(f"{case}: different move counts")

    if aggregate:
        # Curve tessellation and seam choices differ. Check the physical
        # result of each pull independently of how it was segmented.
        for key in ("entry", "exit"):
            if sum(m[0] == key for m in a) != sum(m[0] == key for m in b):
                raise ValueError(f"{case}: {key} count")
        for i, (x, y) in enumerate(zip(ours, ref)):
            def metrics(w):
                return (sum(math.hypot(*p[:2]) for p in w.legs), sum(p[3] for p in w.legs),
                        w.before, w.after, w.restart)
            u, v = metrics(x), metrics(y)
            if abs(u[0]-v[0]) > .003 or any(abs(c-d) > .0003 for c,d in zip(u[1:],v[1:])):
                raise ValueError(f"{case}: wipe {i} {u}/{v}")
            if any(abs(p[2]-y.legs[0][2]) > .1 for p in x.legs+y.legs):
                raise ValueError(f"{case}: inconsistent speed on wipe {i}")
        return

    def rotations(v):
        # The twelve square islands have different starting corners in
        # the two tours. Preserve handedness, allowing quarter turns.
        x, y = v
        return [v, (-y, x), (-x, -y), (y, -x)] if case == "order-large" else [v]

    for x, y in zip(a, b):
        if x[0] != y[0] or min(math.dist(p, y[1:3]) for p in rotations(x[1:3])) > .002 or abs(x[3]-y[3]) > .1:
            raise ValueError(f"{case}: seam {x} / {y}")
    for i, (x, y) in enumerate(zip(ours, ref)):
        if len(x.legs) != len(y.legs):
            raise ValueError(f"{case}: wipe {i} {x} / {y}")
        # All segments of a wipe must agree under the same rotation.
        choices = range(len(rotations(x.legs[0][:2])))
        for p, q in zip(x.legs, y.legs):
            choices = [j for j in choices if math.dist(rotations(p[:2])[j], q[:2]) <= .002]
            if not choices or abs(p[2]-q[2]) > .1 or abs(p[3]-q[3]) > .000021:
                raise ValueError(f"{case}: leg {i} {p} / {q}")
        for key in ("before", "after", "restart"):
            if abs(getattr(x, key)-getattr(y, key)) > .000021:
                raise ValueError(f"{case}: {key} {i} {x} / {y}")


def run(orca, inspect):
    profile = json.loads(Path("examples/loop_wipe.json").read_text())
    base = {k: v[0] if isinstance(v, list) else int(v) if isinstance(v, bool) else v
            for k, v in profile.items()}
    base.update(sparse_infill_density="0%", top_shell_layers=0, bottom_shell_layers=0,
                resolution=.001, brim_type="no_brim", z_hop=0, reduce_infill_retraction=0,
                outer_wall_speed=35, inner_wall_speed=50, initial_layer_speed=18,
                filament_max_volumetric_speed=12, use_relative_e_distances=0)
    offset = {"wipe_on_loops": 0, "wipe_before_external_loop": 0}
    cases = {
        "profile": {}, "order-large": {}, "islands": {},
        "entry": {"wipe_on_loops": 0, "wipe_inward": 0},
        "exit": {"wipe_before_external_loop": 0, "wipe_inward": 0},
        "no_pull": {"retraction_length": 0, "wipe": 0},
        "terminal": {"retraction_minimum_travel": 50, "retract_when_changing_layer": 0},
        "inward": offset,
        "quarter": offset | {"wipe_inward_distance": "25%"},
        "full": offset | {"wipe_inward_distance": "100%"},
        "literal": offset | {"wipe_inward_distance": .2},
        "disabled": {"wipe_inward_distance": 0},
        "cap": offset | {"wipe_inward_distance": .6},
        "outer_first": offset | {"wall_sequence": "outer wall/inner wall",
                                  "wipe_inward_distance": "100%"},
        "sandwich": offset | {"wall_sequence": "inner-outer-inner wall", "wall_loops": 3,
                               "wipe_inward_distance": "100%"},
        "one_wall": {"wall_loops": 1},
        "zero_gap": {"seam_gap": "0%"},
        "zero_offset": offset | {"seam_gap": "0%"},
        "clockwise": {"wall_direction": "cw"},
        "back": {"seam_position": "back"},
        "relative": {"use_relative_e_distances": 1, "high_precision_gcode": 1},
        "normal_lift": {"z_hop": .4, "z_hop_types": "Normal Lift"},
        "corner": offset | {"wipe_distance": 9},
        "short": offset | {"wipe_distance": .15},
        "three": {"wall_loops": 3},
        "four": {"wall_loops": 4, "wall_sequence": "inner-outer-inner wall"},
        "outer_first_all": {"wall_sequence": "outer wall/inner wall"},
        "outer_gap": {"seam_gap": "20%"},
        "overlap": {"wipe_inward_distance": "10%"},
        "extra": {"retract_restart_extra": .03},
        "role": {"role_based_wipe_speed": 1},
        "wide": {"line_width": .48, "initial_layer_line_width": .48, "outer_wall_line_width": .48,
                 "inner_wall_line_width": .48},
        "narrow": {"line_width": .36,"initial_layer_line_width": .36, "outer_wall_line_width": .36,
                   "inner_wall_line_width": .36},
        "inner_wide": {"inner_wall_line_width": .46, "initial_layer_line_width": .4},
        "coarse": {"nozzle_diameter": .6,"line_width": .6,"initial_layer_line_width": .6,
                   "outer_wall_line_width": .6,"inner_wall_line_width": .6},
        "low": {"wipe_distance":.7, "retraction_speed":12},
        "precision": {"high_precision_gcode": 0},
        "max_offset": {"wipe_inward_distance": "100%"},
        "no_gap_cw": {"seam_gap": 0, "wall_direction": "cw"},
        "two_sandwich": {"wall_sequence":"inner-outer-inner wall"},
    }
    aggregates = {"hole", "bracket", "tube", "thin-wall", "fin"}
    print("case entries exits wipes legs wipe_mm (Rust/Orca)")
    for case, changes in list(cases.items()) + [(name, {}) for name in sorted(aggregates)]:
        aggregate = case in aggregates
        fixture = Path("fixtures", (case if aggregate or case in ("order-large", "islands") else "cube") + ".stl").resolve()
        options = base | changes
        cli = options | {"slow_down_for_layer_cooling": 0}
        if options["use_relative_e_distances"]:
            cli["layer_change_gcode"] = "G92 E0"
        times, ref_times = [], []
        previous = None
        for _ in range(3 if case == "order-large" else 1):
            with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
                directory = Path(tmp).resolve()
                ref = reference(orca, fixture, "arachne", directory, overrides=cli, timings=ref_times)
                path = directory/"seam.json"
                path.write_text(json.dumps(options))
                start = time.perf_counter()
                code = subprocess.check_output([inspect, fixture, "--profile", path],
                                               stderr=subprocess.PIPE, text=True)
                times.append(1000*(time.perf_counter()-start))
                source = (directory/"plate_1.gcode").read_text()
            if previous is not None and previous != code:
                raise ValueError(f"{case}: inconsistent Rust output")
            previous = code
            if not aggregate:
                rust = parse(code, False)
                for role in ("Outer wall", "Inner wall"):
                    x, y = filament(rust, role), filament(ref, role)
                    if abs(x-y) > max(.0001, .005*y):
                        raise ValueError(f"{case}: deposited filament {role} {x}/{y}")

        compare(case, code, source, aggregate)
        if len(times) > 1:
            print(f"median_cli_ms {median(times):.2f}/{median(ref_times):.2f}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect.resolve())
