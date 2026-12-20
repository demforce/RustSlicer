"""Measure anchoring of the internal bridge at the terrace step against OrcaSlicer 2.5.4."""
import argparse
import json
import math
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from combined_infill_benchmark import check_heights
from conical_benchmark import slice_pair
from infill_benchmark import PATTERNS, ROLE
from surface_benchmark import direction
from wall_benchmark import filament, metrics

BRIDGE = "Internal Bridge"


def measure(a, b, role):
    if role not in a.roles or role not in b.roles:
        if role == ROLE and role not in a.roles and role not in b.roles:
            return 0., 0., 0.
        return math.inf, math.inf, math.inf
    wa, da = metrics([a], role)
    wb, db = metrics([b], role)
    return abs(wa-wb), abs(da/db-1), abs(filament([a], role)/filament([b], role)-1)


def passes(values):
    width, length, extrusion = values
    return width <= .001 and max(length, extrusion) <= .02


def run(orca, inspect, strict=False, combined=False):
    profile = json.loads(Path("examples/anchors.json").read_text())
    if combined:
        profile.update(infill_combination=1, infill_combination_max_layer_height="100%")
    count = heights = bridges = sparse = angles = matches = 0
    rust_ms, orca_ms = [], []
    print("case bridge_width_mm bridge_XY bridge_E sparse_width_mm sparse_XY sparse_E angle_deg [Rust/Orca]")
    for pattern in PATTERNS:
        for angle in (0, 15, 30, 45, 60, 90, 120, 135, 150):
            label = f"{pattern}_{angle}"
            options = profile | dict(sparse_infill_pattern=pattern, infill_direction=angle)
            rust, ref, t, u = slice_pair(orca, inspect, "terrace", "arachne", options)
            rust_ms.extend(t)
            orca_ms.extend(u)
            if len(rust) != 20 or len(ref) != 20 or any(abs(a.z-b.z) > .00001 for a, b in zip(rust, ref)):
                raise ValueError(f"{label}: different layer schedule")
            a, b = rust[7], ref[7]
            bridge = measure(a, b, BRIDGE)
            fill = measure(a, b, ROLE)
            same = True
            if combined:
                # The residual may move to layer nine, or keep separate passes.
                fill = tuple(map(max, fill, measure(rust[8], ref[8], ROLE)))
                try:
                    check_heights(rust, ref)
                except ValueError as error:
                    print(label, error)
                    same = False
                heights += same
            x, y = (math.degrees(direction(layer, BRIDGE)) % 180 for layer in (a, b))
            aligned = abs(math.remainder(x-y, 180)) <= .02
            ok = same and passes(bridge) and passes(fill) and aligned
            count += 1
            bridges += passes(bridge)
            sparse += passes(fill)
            angles += aligned
            matches += ok
            print(label, f"{bridge[0]:.5f} {bridge[1]:.3%} {bridge[2]:.3%}",
                  f"{fill[0]:.5f} {fill[1]:.3%} {fill[2]:.3%}",
                  f"{x:.3f}/{y:.3f}", "ok" if ok else "diff", flush=True)
    if combined:
        print(f"{heights}/{count} matching roles and heights, sparse measured on layers 8 and 9")
    print(f"{count} jobs: bridge {bridges}, sparse {sparse}, direction {angles}, all {matches}")
    print(f"median CLI ms [Rust/Orca] {median(rust_ms):.3f}/{median(orca_ms):.3f}")
    if bridges != count or (combined and heights != count) or (strict and matches != count):
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--strict", action="store_true", help="also require bridge direction and residual sparse fill")
    parser.add_argument("--combined", action="store_true", help="combine sparse layers and compare bead heights")
    args = parser.parse_args()
    check_version(args.orca.resolve())
    run(args.orca.resolve(), args.inspect.resolve(), args.strict, args.combined)
