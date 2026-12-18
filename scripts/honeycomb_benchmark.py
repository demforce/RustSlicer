"""Measure honeycomb and lateral infill against the OrcaSlicer 2.5.4 CLI."""
import argparse
import json
from pathlib import Path

from bridge_support_benchmark import check_version
from infill_benchmark import ROLE, check_voids
from separated_benchmark import run

PATTERNS = ("honeycomb", "3dhoneycomb", "lateral-honeycomb", "lateral-lattice")


def cases(mode):
    base = json.loads(Path("examples/honeycomb.json").read_text())
    for key in PATTERNS:
        opts = base | dict(sparse_infill_pattern=key)
        if mode == "settings":
            if key == "lateral-lattice":
                for a, b in ((-75, 75), (0, 30), (-30, -15), (25, 25)):
                    yield f"{key}_{a}_{b}", "process", ROLE, opts | dict(
                        lateral_lattice_angle_1=a, lateral_lattice_angle_2=b)
            elif key == "lateral-honeycomb":
                for angle in (15, 30, 45, 75):
                    yield f"{key}_{angle}", "process", ROLE, opts | dict(infill_overhang_angle=angle)
            else:
                for lines in (1, 2):
                    for smooth in (0, 60):
                        for tops in ((0, 1) if key == "3dhoneycomb" else (0,)):
                            yield f"{key}_{lines}_{smooth}_{tops}", "process", ROLE, opts | dict(
                                fill_multiline=lines, sparse_infill_smooth_factor=f"{smooth}%", infill_complete_top=tops)
        else:
            yield from periodic_cases(mode, key, opts)


def periodic_cases(mode, key, opts):
    if mode == "timings":
        for name in ("cube", "process"):
            yield f"{key}_{name}", name, ROLE, opts
    elif mode == "shapes":
        for name in ("bracket", "hole", "nested", "islands", "body-arch", "cylinder", "terrace", "process"):
            for angle in (30, 45):
                yield f"{key}_{name}_{angle}", name, ROLE, opts | dict(infill_direction=angle, separated_infills=1)
    elif mode == "anchors":
        for angle in (0, 30, 45):
            for lines in (1, 2, 3):
                for limit in (0, 20):
                    yield f"{key}_{angle}_{lines}_{limit}", "cube", ROLE, opts | dict(
                        infill_direction=angle, fill_multiline=lines, infill_anchor_max=limit)
    else:
        for angle in (0, 30, 45, 90):
            for density in (10, 20, 35, 60):
                yield f"{key}_{angle}_{density}", "cube", ROLE, opts | dict(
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
            check_voids(args.inspect, multiline=grouped, patterns=PATTERNS[:2], smooth=True,
                        extra=("--infill-complete-top", "1"))
    else:
        check_version(args.orca.resolve())
        run(args.orca.resolve(), args.inspect.resolve(), args.mode or "cube", args.strict, cases)
