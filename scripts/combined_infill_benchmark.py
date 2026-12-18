"""Check infill groups, deposition heights, directions and extrusion with OrcaSlicer 2.5.4."""
import argparse
import json
import math
from pathlib import Path

from bridge_support_benchmark import check_version
from conical_benchmark import slice_pair
from surface_benchmark import direction
from wall_benchmark import filament, metrics

SPARSE = "Sparse infill"
SOLID = "Internal solid infill"


def cases():
    profile = json.loads(Path("examples/combined_infill.json").read_text())
    for density in (20, 100):
        base = profile | {"sparse_infill_density": f"{density}%"}
        for label, change in [
            ("default", {}), ("off", dict(infill_combination=0)),
            ("zero", dict(infill_combination_max_layer_height=0)),
            ("cap", dict(infill_combination_max_layer_height="80%")),
            ("mm", dict(infill_combination_max_layer_height=.4)),
            ("odd_start", dict(bottom_shell_layers=2)), ("odd_end", dict(top_shell_layers=2)),
            ("walls", dict(wall_loops=2)), ("first", dict(initial_layer_print_height=.3, precise_z_height=1)),
            ("raft2", dict(raft_layers=2, independent_support_layer_height=0)),
            ("raft3", dict(raft_layers=3, independent_support_layer_height=0)),
            ("turn", dict(sparse_infill_rotate_template="0,30,60", solid_infill_rotate_template="+10", internal_solid_infill_line_width=.45)),
            ("fixed", dict(sparse_infill_pattern="alignedrectilinear",
                           internal_solid_infill_pattern="alignedrectilinear")),
        ]:
            yield f"{density}_{label}", "cube", base | change
        for height, limit in [(.1, "100%"), (.1, "75%"), (.1, .2), (.1, .19), (.125, 0), (.05, .3)]:
            yield f"{density}_{height}_{limit}", "cube", base | dict(
                layer_height=height, initial_layer_print_height=height,
                infill_combination_max_layer_height=limit)
        for name in ("process", "islands"):
            yield f"{density}_{name}", name, base
    for label, change in [
        ("width", dict(sparse_infill_line_width=.32)), ("wide", dict(sparse_infill_line_width=.48)),
        ("empty", dict(sparse_infill_density="0%")), ("light", dict(sparse_infill_density="10%")),
        ("dense", dict(sparse_infill_density="30%")), ("extra", dict(enable_extra_bridge_layer="internal_bridge_only")),
    ]:
        yield label, "cube", profile | change
    yield "small_area", "post", profile | dict(minimum_sparse_infill_area=15)
    yield "narrow", "post", profile | dict(sparse_infill_density="100%")
    yield "iron", "cube", profile | dict(sparse_infill_density="100%", ironing_type="solid")


def check_heights(rust, ref):
    if not ref or len(rust) != len(ref):
        raise ValueError("Different layer counts")
    combined = []
    for i, (a, b) in enumerate(zip(rust, ref)):
        if abs(a.z-b.z) > .00001 or a.roles != b.roles:
            raise ValueError(f"Z or roles on layer {i+1}: {a.roles ^ b.roles}")
        for role in (SPARSE, SOLID):
            if role not in b.roles:
                continue
            h, k = (sorted(layer.fill_heights[role]) for layer in (a, b))
            if len(h) != len(k) or any(abs(u-v) > .00001 for u, v in zip(h, k)):
                raise ValueError(f"{role} heights on layer {i+1}: {h} vs {k}")
            if max(k) > b.z - (ref[i-1].z if i else 0) + .00001:
                combined.append(i+1)
    return combined


def compare(rust, ref, narrow=False):
    combined = check_heights(rust, ref)
    worst = [0.] * 5
    for i, (a, b) in enumerate(zip(rust, ref)):
        for role in (SPARSE, SOLID):
            if role not in b.roles:
                continue
            w, x = metrics([a], role)
            v, y = metrics([b], role)
            e = abs(filament([a], role)/filament([b], role)-1)
            # Square anchor rings and narrow concentric passes have
            # two equally long perpendicular sides.
            angle = 0.
            if role == SOLID and (narrow or i+1 < len(ref) and "Internal Bridge" in ref[i+1].roles):
                for part in (a, b):
                    edges = [edge for edge, bead in zip(part.segments, part.beads) if bead[0] == role]
                    if not all(any(abs(u[k]-v[k]) > (1.8 if narrow else 5) for u, v in edges)
                               for k in (0, 1)):
                        raise ValueError(f"Missing anchor ring at layer {i+1}")
            else:
                delta = direction(a, role) - direction(b, role)
                angle = abs(math.degrees(math.remainder(delta, math.pi)))
            worst = list(map(max, worst, [abs(w-v), abs(w/v-1), abs(x/y-1), e, angle]))
    return combined, worst


def shapes(orca, inspect):
    """Enforce layer and height agreement. Report routing differences independently."""
    profile = json.loads(Path("examples/combined_infill.json").read_text())
    count = 0
    failed = []
    print("density shape max_E_delta sparse_E solid_E [Rust/Orca]")
    for density in (20, 100):
        for name in ("hole", "shelf", "lip", "step", "rim", "terrace", "arch-0", "slope",
                     "bracket", "tall-arch", "cylinder", "nested", "stair", "ridge",
                     "cantilever", "window", "tall-ledge", "post"):
            options = profile | dict(sparse_infill_density=f"{density}%")
            if density == 100 and name in ("nested", "cylinder"):
                # Orca rejects the 0.4 mm width with a 0.4 mm combined
                # layer when adjusted spacing yields a narrower bead.
                options["internal_solid_infill_line_width"] = .45
            count += 1
            rust, ref, _, _ = slice_pair(orca, inspect, name, "arachne", options)
            try:
                check_heights(rust, ref)
            except ValueError as error:
                print(density, name, error)
                failed.append(name)
                continue
            values = [(filament(rust, r), filament(ref, r)) for r in (SPARSE, SOLID)]
            worst = max((abs(a/b - 1) for a, b in values if b), default=0.)
            print(density, name, f"{worst:.2%}", *(f"{a:.4f}/{b:.4f}" for a, b in values))
    print(f"{count-len(failed)}/{count} matching heights")
    if failed:
        raise ValueError(f"Different heights: {', '.join(failed)}")


def run(orca, inspect):
    count = 0
    failed = []
    print("case combined_layers max_width_mm max_width_delta max_XY_delta max_E_delta max_angle_deg")
    for label, name, options in cases():
        count += 1
        rust, ref, _, _ = slice_pair(orca, inspect, name, "arachne", options)
        try:
            combined, (w, ratio, x, e, a) = compare(rust, ref, name == "post")
            print(label, ",".join(map(str, combined)) or "-", f"{w:.5f}", f"{ratio:.2%}", f"{x:.2%}", f"{e:.2%}", f"{a:.4f}")
            if max(ratio, x, e) > .02 or a > .02:
                failed.append(label)
        except ValueError as error:
            print(label, error)
            failed.append(label)
    print(f"{count-len(failed)}/{count} cases")
    if failed:
        raise ValueError(f"Outside tolerance: {', '.join(failed)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--shapes", action="store_true", help=shapes.__doc__)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    (shapes if args.shapes else run)(args.orca.resolve(), args.inspect.resolve())
