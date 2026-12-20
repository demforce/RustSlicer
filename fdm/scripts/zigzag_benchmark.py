"""Measure Zig Zag, Cross Zag, Locked Zag and Line against the OrcaSlicer 2.5.4 CLI."""
import argparse
import json
from pathlib import Path

from bridge_support_benchmark import check_version
from infill_benchmark import ROLE, check_voids
from separated_benchmark import run

PATTERNS = ("zigzag", "crosszag", "lockedzag", "line")


def cases(mode):
    base = json.loads(Path("examples/lockedzag.json").read_text())
    for key in PATTERNS:
        opts = base | dict(sparse_infill_pattern=key)
        if mode == "settings":
            if key != "line":
                for mirror in (0, 1):
                    for step in ((0.0, 0.25, 1.0) if key != "zigzag" else (0.0,)):
                        yield f"{key}_{mirror}_{step}", "process", ROLE, opts | dict(
                            symmetric_infill_y_axis=mirror, infill_shift_step=step, infill_anchor_max=20)
            if key == "lockedzag":
                for name, changes in (
                    ("skin", dict(skin_infill_depth=4)),
                    ("core", dict(skin_infill_depth=0, infill_lock_depth=0)),
                    ("solid_skin", dict(skin_infill_density="100%")),
                    ("solid_core", dict(skeleton_infill_density="100%")),
                    ("solid_both", dict(skin_infill_density="100%", skeleton_infill_density="100%")),
                    ("depth", dict(skin_infill_depth=1.5, infill_lock_depth=0.25)),
                    ("density", dict(skin_infill_density="40%", skeleton_infill_density="15%")),
                    ("widths", dict(skin_infill_line_width="125%", skeleton_infill_line_width=.36)),
                    ("joined", dict(skin_infill_line_width=.44, skeleton_infill_line_width=.52,
                                    skin_infill_density="15%", infill_anchor_max=20)),
                ):
                    yield f"{key}_{name}", "process", ROLE, opts | changes
        elif mode == "timings":
            for name in ("cube", "process"):
                yield f"{key}_{name}", name, ROLE, opts
        elif mode == "shapes":
            for name in ("bracket", "hole", "nested", "islands", "body-arch", "cylinder", "terrace", "process"):
                for angle in (30, 45):
                    yield f"{key}_{name}_{angle}", name, ROLE, opts | dict(infill_direction=angle, separated_infills=1)
        elif mode == "anchors":
            for angle in (0, 30, 45):
                for lines in (1, 3):
                    for limit in (0, 20):
                        yield f"{key}_{angle}_{lines}_{limit}", "cube", ROLE, opts | dict(
                            infill_direction=angle, fill_multiline=lines, infill_anchor_max=limit)
        else:
            for angle in (0, 30, 45, 90):
                for density in (10, 20, 35, 60):
                    profile = opts
                    if key == "lockedzag":
                        profile = opts | dict(skin_infill_density=f"{density}%", skeleton_infill_density=f"{density}%")
                    yield f"{key}_{angle}_{density}", "cube", ROLE, profile | dict(
                        infill_direction=angle, sparse_infill_density=f"{density}%")
            for label, change in (
                ("combine", dict(infill_combination=1)),
                ("width", dict(sparse_infill_line_width=.48)),
                ("rotate", dict(sparse_infill_rotate_template="0,17,45")),
                ("raft", dict(raft_layers=2, independent_support_layer_height=0)),
                ("fine", dict(layer_height=.1, initial_layer_print_height=.1)),
            ):
                yield f"{key}_{label}", "cube", ROLE, opts | change


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--strict", action="store_true")
    group = parser.add_mutually_exclusive_group()
    for mode in ("settings", "anchors", "shapes", "timings", "voids"):
        group.add_argument("--"+mode, dest="mode", action="store_const", const=mode)
    args = parser.parse_args()
    if args.mode == "voids":
        for grouped in (False, True):
            check_voids(args.inspect, multiline=grouped, patterns=PATTERNS)
    else:
        check_version(args.orca.resolve())
        run(args.orca.resolve(), args.inspect.resolve(), args.mode or "cube", args.strict, cases)
