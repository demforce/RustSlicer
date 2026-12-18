"""Measure Adaptive Cubic and Support Cubic infill against the OrcaSlicer 2.5.4 CLI."""
import argparse
import json
from pathlib import Path

from bridge_support_benchmark import check_version
from infill_benchmark import ROLE, check_voids
from separated_benchmark import run
from honeycomb_benchmark import periodic_cases

PATTERNS = ("adaptivecubic", "supportcubic")


def cases(mode):
    base = json.loads(Path("examples/adaptivecubic.json").read_text())
    for key in PATTERNS:
        opts = base | dict(sparse_infill_pattern=key)
        if mode == "settings":
            for density in (10, 20, 35, 60):
                yield f"{key}_density_{density}", "process", ROLE, opts | dict(sparse_infill_density=f"{density}%")
            for width in (.36, .44, "125%"):
                yield f"{key}_width_{width}", "process", ROLE, opts | dict(sparse_infill_line_width=width)
            for lines in (2, 3):
                yield f"{key}_group_{lines}", "process", ROLE, opts | dict(fill_multiline=lines)
        elif mode == "depth":
            for density in (15, 25, 40):
                for anchor in (0, 20):
                    yield f"{key}_core_{density}_{anchor}", "core", ROLE, opts | dict(
                        sparse_infill_density=f"{density}%", infill_anchor_max=anchor)
        elif mode == "timings":
            for name in ("cube", "process", "core"):
                yield f"{key}_{name}", name, ROLE, opts
        else:
            yield from periodic_cases(mode, key, opts)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--strict", action="store_true")
    group = parser.add_mutually_exclusive_group()
    for mode in ("depth", "settings", "anchors", "shapes", "timings", "voids"):
        group.add_argument("--"+mode, dest="mode", action="store_const", const=mode)
    args = parser.parse_args()
    if args.mode == "voids":
        for grouped in (False, True):
            check_voids(args.inspect, multiline=grouped, patterns=PATTERNS)
    else:
        check_version(args.orca.resolve())
        run(args.orca.resolve(), args.inspect.resolve(), args.mode or "cube", args.strict, cases)
