"""Measure Cross Hatch infill against the OrcaSlicer 2.5.4 CLI."""
import argparse
import json
from pathlib import Path

from bridge_support_benchmark import check_version
from infill_benchmark import ROLE, check_voids
from separated_benchmark import run
from honeycomb_benchmark import periodic_cases

PATTERNS = ("crosshatch",)


def cases(mode):
    base = json.loads(Path("examples/crosshatch.json").read_text())
    key = base["sparse_infill_pattern"]
    if mode == "settings":
        # Probe both sides of the 30% change in vertical period and the
        # minimum straight section at very low densities.
        for density in (3, 5, 15, 29, 30, 31, 50, 80):
            yield f"{key}_density_{density}", "process", ROLE, base | dict(sparse_infill_density=f"{density}%")
        for lines in (1, 2, 3):
            for smooth in (0, 40, 100):
                yield f"{key}_group_{lines}_{smooth}", "process", ROLE, base | dict(
                    fill_multiline=lines, sparse_infill_smooth_factor=f"{smooth}%")
    else:
        yield from periodic_cases(mode, key, base)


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
            check_voids(args.inspect, multiline=grouped, patterns=PATTERNS, smooth=True)
    else:
        check_version(args.orca.resolve())
        run(args.orca.resolve(), args.inspect.resolve(), args.mode or "cube", args.strict, cases)
