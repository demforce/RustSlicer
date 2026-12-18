"""Measure contour, hole and first-layer corrections against OrcaSlicer v2.5.4."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

from compare_reference import parse
from raft_benchmark import edges
from reference_suite import reference
from wall_benchmark import filament, metrics

WALL, SOLID = "Outer wall", "Internal solid infill"


def hole_spans(layer):
    # The fixture has two concentric square walls. Measure the span at
    # straight sides and the smallest span across the rounded corners.
    x, y, u, v = layer.bounds()

    def span(p):
        return max(abs(2*p[0]-x-u), abs(2*p[1]-y-v))

    sides = [span(a) for (a, b), (role, *_) in zip(layer.segments, layer.beads)
             if role == WALL and (a[0] == b[0] or a[1] == b[1])]
    return min(sides), min(map(span, layer.walls))


def compare(case, name, rust, ref, diagnostic):
    if len(rust) != len(ref):
        raise ValueError(f"{case}: layer counts {len(rust)} vs {len(ref)}")
    base, origin = (next(layer for layer in job if WALL in layer.roles) for job in (rust, ref))
    worst = edge = bore = width = 0.
    for i, (a, b) in enumerate(zip(rust, ref)):
        if abs(a.z-b.z) > .00001:
            raise ValueError(f"{case}: Z mismatch at {i+1}")
        roles = [WALL, "Skirt", "Brim"]
        if name == "cube":
            roles.append(SOLID)
        for role in roles:
            if (role in a.roles) != (role in b.roles):
                raise ValueError(f"{case}: missing {role} at {i+1}")
            if role not in a.roles:
                continue
            if role == WALL and name == "hole":
                bore = max(bore, *(abs(l-r) for l, r in zip(hole_spans(a), hole_spans(b))))
            if role != SOLID:
                edge = max(edge, *(abs(l-r) for l, r in zip(edges(a, role, base), edges(b, role, origin))))
            w, x = metrics([a], role)
            v, y = metrics([b], role)
            width = max(width, abs(w-v))
            worst = max(worst, abs(x/y-1), abs(filament([a], role)/filament([b], role)-1))
    first = [l.bounds()[2]-l.bounds()[0] for l in (base, origin)]
    print(case, f"{first[0]:.3f}/{first[1]:.3f}", f"{edge:.4f}", f"{bore:.4f}",
          f"{width:.4f}", f"{worst:.2%}", "diagnostic" if diagnostic else "checked", flush=True)
    if not diagnostic and (edge > .01 or bore > .01 or width > .001 or worst > .01):
        raise ValueError(f"{case}: outside dimensional tolerance")


def run(orca, inspect):
    profile = json.loads(Path("examples/dimensions.json").read_text())
    profile["brim_use_efc_outline"] = int(profile["brim_use_efc_outline"])
    c, h = "xy_contour_compensation", "xy_hole_compensation"
    foot, layers, density = ("elefant_foot_compensation", "elefant_foot_compensation_layers",
                             "elefant_foot_layers_density")
    brim = {foot: .2, "brim_type": "outer_only", "brim_width": 3}
    cases = [
        ("larger", "cube", {c: .15}),
        ("smaller", "cube", {c: -.1}),
        ("classic", "cube", {c: .1, "wall_generator": "classic"}),
        ("bore", "hole", {h: .15}),
        ("plug", "hole", {h: -.15}),
        ("wide", "hole", {h: .1, "initial_layer_line_width": .5, "outer_wall_line_width": .5}),
        ("fine", "hole", {h: -.1, "initial_layer_print_height": .12, "layer_height": .12,
                          "precise_z_height": 0}),
        ("grow", "hole", {c: .2, h: .1}),
        ("shrink", "hole", {c: -.1, h: -.2}),
        ("thicken", "hole", {c: .1, h: -.15}),
        ("thin", "hole", {c: -.1, h: .15}),
        ("first", "cube", {foot: .2}),
        ("three", "cube", {foot: .2, layers: 3}),
        ("combined", "cube", {c: .1, foot: .3, layers: 3}),
        ("frame", "hole", {foot: .2, layers: 2}),
        ("brim", "cube", brim),
        ("follow", "cube", brim | {"brim_use_efc_outline": 1}),
        ("skirt", "cube", {foot: .2, "skirt_loops": 1}),
        ("profile", "hole", profile),
        ("density", "cube", {layers: 4, density: "60%"}),
        ("ramp", "cube", {foot: .15, layers: 3, density: "75%"}),
        ("minimum", "cube", {density: "50%"}),
        ("rib", "rib", {foot: .2}),
        ("slot", "slot", {foot: .2}),
        ("narrow", "thin-wall", {foot: .2}),
        ("bracket", "bracket", {foot: .2}),
        ("islands", "islands", {c: .2}),
        ("raft", "cube", {foot: .2, "raft_layers": 3}),
    ]
    diagnostics = [
        ("fin", "fin", {foot: .2}),
        ("cylinder", "cylinder", {foot: .2}),
        ("nested", "nested", {c: .15, h: -.15, foot: .15}),
    ]
    print("case span_mm max_edge_mm max_bore_mm max_width_mm max_XY_or_E (Rust/Orca)")
    for case, name, changes in cases + diagnostics:
        options = {"brim_type": "no_brim"} | changes
        fixture = Path("fixtures", name+".stl").resolve()
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            directory = Path(tmp).resolve()
            ref = reference(orca, fixture, "arachne", directory, overrides=options, include_adhesion=True)
            path = directory/"dimensions.json"
            path.write_text(json.dumps(options))
            out = subprocess.run([inspect, fixture, "--profile", path],
                                 check=True, capture_output=True, text=True)
            compare(case, name, parse(out.stdout, False, True), ref, (case, name, changes) in diagnostics)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect)
