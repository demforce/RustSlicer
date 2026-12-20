"""Compare internal bridge selection, anchor layers and filament against OrcaSlicer 2.5.4."""
import argparse
import json
from pathlib import Path

from bridge_support_benchmark import check_version
from conical_benchmark import slice_pair
from wall_benchmark import filament

BRIDGE = "Internal Bridge"
SOLID = "Internal solid infill"
SPARSE = "Sparse infill"


def cases(ledges):
    if ledges:
        for name in ("ridge", "rim", "step", "terrace", "stair", "slope", "shelf", "lip", "arch-0"):
            yield name, name, {}
        return
    for label, widths, changes in [
        ("base", [3.34, 3.36, 3.6, 3.85, 3.88, 4], {}),
        ("strip", ["3.32x12", "3.36x12"], {}),
        ("thin", [2.1, 2.2, 2.4, 2.45], {"bridge_line_width": .2}),
        ("wide", [3.6, 4.2, 4.4], {"internal_solid_infill_line_width": .45}),
        ("walls", [4, 4.2, 4.4, 5], {"wall_loops": 2}),
        ("hollow", [2.4, 3.6, 4], {"sparse_infill_density": "0%"}),
        ("flat", [3.34, 3.6, 4], {"thick_internal_bridges": 0}),
        ("double", [3.34, 3.6, 4], {"enable_extra_bridge_layer": "internal_bridge_only"}),
        ("full", [4], {"sparse_infill_density": "100%"}),
        ("overlap", [3.36, 3.85, 4], {"infill_wall_overlap": "0%"}),
    ]:
        for width in widths:
            yield f"{label}_{width}", f"roof-{width}", changes
    yield "frame", "hole", {}
    yield "cube", "cube", {}


def layers(job, role):
    return [i for i, layer in enumerate(job, 1) if role in layer.roles]


def run(orca, inspect, ledges, strict):
    check_version(orca)
    profile = json.loads(Path("examples/internal_bridges.json").read_text())
    total = bridges = matched = accurate = 0
    failed = []
    print("case filter bridge_layers bridge_E solid_E sparse_E [Rust/Orca mm] max_delta")
    for case, name, changes in cases(ledges):
        for mode in ("disabled", "limited", "nofilter"):
            options = profile | changes | {"dont_filter_internal_bridges": mode}
            rust, ref, _, _ = slice_pair(orca, inspect, name, "arachne", options)
            if not ref or len(rust) != len(ref) or any(abs(a.z-b.z) > .00001 for a, b in zip(rust, ref)):
                raise ValueError(f"{case}_{mode}: different layers or Z")
            total += 1
            bridges += layers(rust, BRIDGE) == layers(ref, BRIDGE)
            same = True
            worst = 0.
            amounts = []
            for role in (BRIDGE, SOLID, SPARSE):
                same &= layers(rust, role) == layers(ref, role)
                x, y = filament(rust, role), filament(ref, role)
                amounts.append(f"{x:.4f}/{y:.4f}")
                if y:
                    worst = max(worst, abs(x/y-1))
            matched += same
            accurate += same and worst <= .10
            indices = "/".join(",".join(map(str, layers(job, BRIDGE))) or "-" for job in (rust, ref))
            delta = f"{worst:.2%}" if same else "different_layers"
            print(case, mode, indices, *amounts, delta)
            if not same or (strict and worst > .10):
                failed.append(f"{case}_{mode}")
    print(f"{bridges}/{total} bridge layers, {matched}/{total} layers by role, {accurate}/{total} including filament")
    if failed:
        raise ValueError(f"Outside tolerances: {', '.join(failed)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--ledges", action="store_true", help="Compare changes in cross section")
    parser.add_argument("--strict", action="store_true", help="Also require total E within 10%% per role")
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect, args.ledges, args.strict)
