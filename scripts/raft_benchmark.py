"""Check raft layers and model placement against OrcaSlicer v2.5.4."""
import argparse
import json
import math
from pathlib import Path
import subprocess
import tempfile

from compare_reference import parse
from reference_suite import reference
from support_benchmark import BASE, CONTACT
from surface_benchmark import direction
from wall_benchmark import filament, metrics

IRON = "Ironing"


def edges(layer, role, model):
    # Plate origins differ. Keep the offsets from the first model wall.
    x, y, u, v = model.bounds()
    points = [p for segment, (r, *_) in zip(layer.segments, layer.beads)
              if role == r for p in segment]
    return [op(axis)-center for axis, center in zip(zip(*points), ((u+x)/2, (v+y)/2))
            for op in (min, max)]


def compare(case, count, rust, ref, diagnostic):
    if len(rust) != len(ref):
        raise ValueError(f"{case}: layer counts {len(rust)} vs {len(ref)}")
    first = next(i for i, layer in enumerate(ref) if "Outer wall" in layer.roles)
    if first < count or any("Outer wall" in layer.roles for layer in rust[:first]):
        raise ValueError(f"{case}: model starts inside raft")
    worst = extent = 0.
    for i, (a, b) in enumerate(zip(rust, ref)):
        if abs(a.z-b.z) > .00001:
            raise ValueError(f"{case}: Z mismatch at {i+1}")
        if i >= first:
            # First model layer is not the first print layer.
            if i == first:
                for role in ("Bottom surface", "Outer wall"):
                    if (role in a.roles) != (role in b.roles):
                        raise ValueError(f"{case}: missing {role}")
                    if role in b.roles and abs(filament([a], role)/filament([b], role)-1) > .025:
                        raise ValueError(f"{case}: first model layer {role} extrusion")
                if "Bottom surface" in b.roles and not diagnostic and case not in ("hole", "islands"):
                    if abs(math.sin(direction(a, "Bottom surface")-direction(b, "Bottom surface"))) > .002:
                        raise ValueError(f"{case}: first model infill angle")
            continue
        if not diagnostic and a.roles != b.roles:
            raise ValueError(f"{case}: layer {i+1} {a.roles} vs {b.roles}")
        for role in a.roles & b.roles:
            w, x = metrics([a], role)
            v, y = metrics([b], role)
            if abs(w-v) > .001:
                raise ValueError(f"{case}: {role} width {w} vs {v}")
            if role == IRON and (a.iron_heights != b.iron_heights
                                 or a.support_feeds[role] != b.support_feeds[role]):
                raise ValueError(f"{case}: ironing speed or bead height")
            if not diagnostic and (role != BASE or i > 0) and case != "direct":
                if abs(math.sin(direction(a, role)-direction(b, role))) > .002:
                    raise ValueError(f"{case}: {role} angle at layer {i+1}")
            worst = max(worst, abs(x/y-1), abs(filament([a], role)/filament([b], role)-1))
            extent = max(extent, *(abs(l-r) for l, r in zip(edges(a, role, rust[first]),
                                                           edges(b, role, ref[first]))))
    if not diagnostic and (worst > .02 or extent > .2):
        raise ValueError(f"{case}: XY or E delta {worst:.2%}, edge {extent:.3f} mm")
    usage = [f"{filament(rust[:first], r):.3f}/{filament(ref[:first], r):.3f}"
             for r in (BASE, CONTACT, IRON)]
    print(case, f"{rust[first].z:.3f}", *usage, f"{worst:.2%}", f"{extent:.3f}",
          "diagnostic" if diagnostic else "checked", flush=True)


def run(orca, inspect):
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        result = subprocess.run([orca, "--help"], cwd=tmp, capture_output=True, text=True)
    if "OrcaSlicer-2.5.4" not in result.stdout + result.stderr:
        raise ValueError("Expected OrcaSlicer v2.5.4")
    profile = json.loads(Path("examples/raft.json").read_text())
    cases = [(f"raft_{n}", "cube", {"raft_layers": n}) for n in range(1, 7)] + [
        ("rounded", "cube", {"independent_support_layer_height": 0}),
        ("gap", "cube", {"raft_contact_distance": .25}),
        ("zero", "cube", {"raft_contact_distance": 0}),
        ("direct", "cube", {"support_top_z_distance": 0}),
        ("density", "cube", {"raft_first_layer_density": "60%"}),
        ("expansion", "cube", {"raft_expansion": 4}),
        ("flange", "cube", {"raft_first_layer_expansion": 4}),
        ("first", "cube", {"initial_layer_print_height": .25, "initial_layer_line_width": .45}),
        ("width", "cube", {"support_line_width": .45}),
        ("spacing", "cube", {"support_base_pattern_spacing": 1.5}),
        ("interface", "cube", {"support_interface_spacing": .25}),
        ("solid", "cube", {"support_interface_spacing": 0}),
        ("iron", "cube", {"support_ironing": 1}),
        ("iron_2", "cube", {"raft_layers": 2, "support_ironing": 1}),
        ("snug", "cube", {"support_style": "snug"}),
        ("hole", "hole", {}), ("islands", "arch-0", {}),
        ("thin", "rib", {"support_style": "snug"}),
        ("arch_grid", "arch-0", {"enable_support": 1, "independent_support_layer_height": 0}),
    ]
    diagnostics = [
        ("angle", "cube", {"support_angle": 30}),
        ("arch", "arch-0", {"enable_support": 1, "support_style": "snug",
                            "independent_support_layer_height": 0}),
    ]
    print("case first_model_Z base_E interface_E iron_E max_XY_or_E edge_mm (Rust/Orca)")
    for case, name, changes in cases + diagnostics:
        options = profile | {"initial_layer_line_width": .4} | changes
        fixture = Path("fixtures", name+".stl").resolve()
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            directory = Path(tmp).resolve()
            ref = reference(orca, fixture, "arachne", directory, overrides=options)
            path = directory/"raft.json"
            path.write_text(json.dumps(options))
            out = subprocess.run([inspect, fixture, "--profile", path],
                                 check=True, capture_output=True, text=True)
            compare(case, options["raft_layers"], parse(out.stdout, False), ref,
                    (case, name, changes) in diagnostics)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect)
