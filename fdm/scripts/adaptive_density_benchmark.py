"""Compare adaptive Gyroid, Schwarz D and Fischer-Koch S against OrcaSlicer 2.5.4."""
import argparse
import json
from pathlib import Path

from bridge_support_benchmark import check_version
from infill_benchmark import ROLE, check_voids
from separated_benchmark import run

PATTERNS = ("gyroid", "tpmsd", "tpmsfk")
MODES = ("distance_warp", "smooth_blend", "stepped_shells", "lobes", "normal_z", "normal_y", "normal_x")


def cases(mode):
    base = json.loads(Path("examples/adaptive_density.json").read_text())
    for method in MODES:
        config = base | dict(adaptive_infill_mode=method)
        if mode == "timings":
            yield method, "process", ROLE, config
        elif mode == "shapes":
            for name in ("bracket", "hole", "nested", "islands", "body-arch", "cylinder", "terrace"):
                yield f"{method}_{name}", name, ROLE, config
        elif mode == "settings":
            for label, change in (
                ("angle", dict(infill_direction=12)),
                ("combine", dict(infill_combination=1)),
                ("double", dict(fill_multiline=2)),
                ("denser", dict(adaptive_infill_interior_density="40%")),
                ("same", dict(adaptive_infill_interior_density="20%")),
                ("optimized", dict(gyroid_optimized=1)),
                ("anchors", dict(infill_anchor_max=20)),
                ("raft", dict(raft_layers=2, independent_support_layer_height=0)),
            ):
                yield f"{method}_{label}", "cube", ROLE, config | change
        elif mode == "depth":
            for pattern in PATTERNS:
                yield f"{method}_{pattern}", "core", ROLE, config | dict(sparse_infill_pattern=pattern)
        else:
            for pattern in PATTERNS:
                for gradient in ("linear", "quadratic", "exponential"):
                    yield f"{method}_{pattern}_{gradient}", "cube", ROLE, config | dict(
                        sparse_infill_pattern=pattern, adaptive_infill_gradient=gradient)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--strict", action="store_true")
    group = parser.add_mutually_exclusive_group()
    for mode in ("settings", "shapes", "depth", "timings", "voids"):
        group.add_argument("--"+mode, dest="mode", action="store_const", const=mode)
    args = parser.parse_args()
    if args.mode == "voids":
        for method in MODES:
            print(method)
            check_voids(args.inspect, patterns=("gyroid",), extra=("--adaptive-infill-mode", method))
    else:
        check_version(args.orca.resolve())
        run(args.orca.resolve(), args.inspect.resolve(), args.mode or "cube", args.strict, cases)
