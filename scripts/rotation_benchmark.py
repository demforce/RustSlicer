"""Compare layer-by-layer infill directions with the OrcaSlicer 2.5.4 CLI."""
import argparse
import json
import math
from pathlib import Path

from bridge_support_benchmark import check_version
from conical_benchmark import slice_pair
from surface_benchmark import direction
from wall_benchmark import filament

ROLES = ("Bottom surface", "Internal solid infill", "Sparse infill",
         "Internal Bridge", "Top surface", "Ironing")
SOLID = "solid_infill_rotate_template"
SPARSE = "sparse_infill_rotate_template"


def cases():
    solid = dict(sparse_infill_density="100%", top_shell_thickness=0, bottom_shell_thickness=0)
    sparse = json.loads(Path("examples/internal_bridges.json").read_text())
    yield "profile", json.loads(Path("examples/rotations.json").read_text())
    for name, template in [
        ("list", "0,30,60"), ("alternate", "15,45,75,105"),
        ("fractional", "0,15,2.5"), ("increment", "+5"), ("reverse", "-7.5"),
        ("step", "+5#5"), ("repeat", "15*3,45"), ("initial", "20*,+5"),
        ("once", "30!,+10"), ("two_once", "+10!,+20!"),
        ("repeat_ramp", "+30*2/2,90"), ("suffix", "+90/3*2,0"),
        ("shell", "+20B,-10T"), ("simple_shell", "30B,45T"),
        ("percent", "20%"), ("model", "+90/50%"), ("mm", "+90/0.8mm"),
        ("cm", "+90/0.08cm"), ("m", "+90/0.0008m"), ("inch", '+30/0.04"'),
        ("foot", "+60/0.004'"), ("nominal", "+90/4#"), ("backward", "+90/-4"),
    ]:
        yield name, solid | {SOLID: template}
    for c in "/NnZz$LlUuQq|#":
        yield f"curve_{c}", solid | {SOLID: f"+90{c}3"}
    for mode in ("rectilinear", "alignedrectilinear"):
        for i, template in enumerate(["0,30,60", "+5", "+5#5", "0,90,45", "+90/3", "+30/2,120"]):
            yield f"{mode}_{i}", sparse | {SPARSE: template, "sparse_infill_pattern": mode}
    for name, changes in [
        ("manual_bridge", dict(internal_bridge_angle=47)),
        ("relative_bridge", dict(internal_bridge_angle=10, relative_bridge_angle=1)),
        ("cross_bridge", dict(enable_extra_bridge_layer="internal_bridge_only")),
        ("override_faces", dict(bottom_layer_direction=87, top_layer_direction=17)),
        ("relative_iron", dict(ironing_type="top", ironing_angle=25, ironing_angle_fixed=0)),
        ("fixed_iron", dict(ironing_type="top", ironing_angle=25, ironing_angle_fixed=1)),
        ("face_iron", dict(ironing_type="top", ironing_angle=25,
                           ironing_angle_fixed=0, top_layer_direction=55)),
        ("raft", dict(raft_layers=2, independent_support_layer_height=0)),
    ]:
        yield name, sparse | {SPARSE: "+5", SOLID: "0,30,60,90"} | changes
    yield "solid_raft", solid | dict(raft_layers=3, independent_support_layer_height=0,
                                     solid_infill_rotate_template="+90/3")
    yield "aligned_faces", solid | dict(solid_infill_rotate_template="+30/2,120",
                                        top_surface_pattern="alignedrectilinear",
                                        bottom_surface_pattern="alignedrectilinear",
                                        internal_solid_infill_pattern="alignedrectilinear")
    yield "variable_first", solid | dict(initial_layer_print_height=.3, precise_z_height=1,
                                          solid_infill_rotate_template="+90/3")


def run(orca, inspect):
    check_version(orca)
    failed = []
    count = comparisons = 0
    print("case layers directions max_angle_deg max_role_E_delta")
    for name, options in cases():
        rust, ref, _, _ = slice_pair(orca, inspect, "cube", "arachne", options)
        if not ref or len(rust) != len(ref) or any(abs(a.z-b.z) > .00001 for a, b in zip(rust, ref)):
            raise ValueError(f"{name}: different layers or Z")
        count += 1
        errors = []
        for i, (layer, other) in enumerate(zip(rust, ref), 1):
            for role in ROLES:
                if (role in layer.roles) != (role in other.roles):
                    raise ValueError(f"{name}: different {role} on layer {i}")
                # This square support ring has equally long horizontal and
                # vertical sides, so there is no unique raster direction.
                if role == "Internal solid infill" and {role, "Sparse infill"} <= layer.roles:
                    for part in (layer, other):
                        edges = [(a, b) for (a, b), bead in zip(part.segments, part.beads)
                                 if bead[0] == role]
                        if not all(any(abs(a[k]-b[k]) > 6 for a, b in edges) for k in (0, 1)):
                            raise ValueError(f"{name}: missing anchor ring on layer {i}")
                    continue
                if role in layer.roles:
                    delta = direction(layer, role) - direction(other, role)
                    errors.append(abs(math.degrees(math.remainder(delta, math.pi))))
        comparisons += len(errors)
        worst = max(abs(filament(rust, r)/filament(ref, r) - 1) for r in ROLES if filament(ref, r))
        print(name, len(ref), len(errors), f"{max(errors):.5f}", f"{worst:.2%}")
        if max(errors) > .02 or worst > .02:
            failed.append(name)
    print(f"{count-len(failed)}/{count} cases, {comparisons} directions")
    if failed:
        raise ValueError(f"Direction or filament outside tolerance: {', '.join(failed)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect.resolve())
