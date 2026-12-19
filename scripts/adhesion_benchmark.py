"""Measure brim and skirt toolpaths with the official OrcaSlicer v2.5.4 CLI."""
import argparse
import json
import math
from pathlib import Path
import subprocess
import tempfile

from compare_reference import parse
from raft_benchmark import edges
from reference_suite import reference
from wall_benchmark import filament, metrics

SKIRT, BRIM = "Skirt", "Brim"


def starts(layer, role, model):
    segments = [seg for seg, bead in zip(layer.segments, layer.beads) if bead[0] == role]
    x, y, u, v = model.bounds()
    return [(p[0]-(x+u)/2, p[1]-(y+v)/2) for i, (p, _) in enumerate(segments)
            if not i or segments[i-1][1] != p]


def compare(case, rust, ref, diagnostic):
    if len(rust) != len(ref):
        raise ValueError(f"{case}: layer counts {len(rust)} vs {len(ref)}")
    base, origin = (next(layer for layer in job if "Outer wall" in layer.roles)
                    for job in (rust, ref))
    worst = edge = entry = 0.
    for i, (a, b) in enumerate(zip(rust, ref)):
        if abs(a.z-b.z) > .00001:
            raise ValueError(f"{case}: Z mismatch at {i+1}")
        for role in (SKIRT, BRIM):
            if (role in a.roles) != (role in b.roles):
                raise ValueError(f"{case}: {role} on different layers at {i+1}")
            if role not in a.roles:
                continue
            if a.support_feeds[role] != b.support_feeds[role]:
                raise ValueError(f"{case}: {role} speed at {i+1} {a.support_feeds} vs {b.support_feeds}")
            actual, expected = starts(a, role, base), starts(b, role, origin)
            if not diagnostic and len(actual) != len(expected):
                raise ValueError(f"{case}: {role} loops {len(actual)} vs {len(expected)}")
            if role == SKIRT and i == 0:
                entry = math.dist(actual[0], expected[0])
            w, x = metrics([a], role)
            v, y = metrics([b], role)
            if abs(w-v) > .001:
                raise ValueError(f"{case}: {role} width {w} vs {v}")
            worst = max(worst, abs(x/y-1), abs(filament([a], role)/filament([b], role)-1))
            edge = max(edge, *(abs(l-r) for l, r in zip(edges(a, role, base), edges(b, role, origin))))
    if not diagnostic and (worst > .01 or edge > .10 or entry > .20):
        raise ValueError(f"{case}: XY or E delta {worst:.2%}, edge {edge:.3f}, start {entry:.3f}")
    usage = [f"{filament(rust, r):.3f}/{filament(ref, r):.3f}" for r in (SKIRT, BRIM)]
    print(case, *usage, f"{worst:.2%}", f"{edge:.3f}", f"{entry:.3f}",
          "diagnostic" if diagnostic else "checked", flush=True)


def run(orca, inspect):
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        result = subprocess.run([orca, "--help"], cwd=tmp, capture_output=True, text=True)
    if "OrcaSlicer-2.5.4" not in result.stdout + result.stderr:
        raise ValueError("Expected OrcaSlicer v2.5.4")
    profile = json.loads(Path("examples/adhesion.json").read_text())
    outer = {"brim_type": "outer_only", "brim_width": 3}
    ears = {"brim_type": "brim_ears", "brim_width": 3}
    first = {"initial_layer_line_width": .5, "initial_layer_print_height": .25}
    cases = [
        ("skirt", "cube", {"skirt_loops": 1}),
        ("triple", "cube", {"skirt_loops": 3, "skirt_height": 3, "skirt_distance": 1.5}),
        ("touch", "cube", {"skirt_loops": 2, "skirt_distance": 0, "skirt_start_angle": 0}),
        ("shield", "cube", {"skirt_loops": 2, "draft_shield": "enabled", "single_loop_draft_shield": 1}),
        ("minimum", "cube", {"skirt_loops": 1, "min_skirt_length": 6}),
        ("speed", "cube", {"skirt_loops": 1, "skirt_speed": 12, "skirt_start_angle": 90}),
        ("fallback", "cube", {"skirt_loops": 1, "skirt_speed": 0, "initial_layer_infill_speed": 44}),
        ("first", "cube", first | {"skirt_loops": 2, "skirt_height": 2}),
        ("precise", "cube", first | {"precise_z_height": 1, "skirt_loops": 1}),
        ("taller", "cube", {"skirt_loops": 1, "initial_layer_print_height": .15,
                            "precise_z_height": 1, "max_layer_height": .21}),
        ("min_z", "cube", {"skirt_loops": 1, "initial_layer_print_height": .25,
                           "precise_z_height": 1, "min_layer_height": .2}),
        ("max_z", "cube", {"skirt_loops": 1, "initial_layer_print_height": .15,
                           "precise_z_height": 1, "max_layer_height": .2}),
        ("perobject", "islands", {"skirt_loops": 1, "skirt_type": "perobject"}),
        ("slope", "slope", {"skirt_loops": 1, "draft_shield": "enabled"}),
        ("off", "cube", {"skirt_height": 0, "skirt_loops": 1}),
        ("narrow", "cube", outer | {"brim_width": .5}),
        ("pair", "cube", outer | {"brim_width": .8}),
        ("outer", "cube", outer),
        ("inner", "hole", {"brim_type": "inner_only", "brim_width": 3}),
        ("both", "hole", {"brim_type": "outer_and_inner", "brim_width": 3}),
        ("gap", "cube", outer | {"brim_object_gap": .3}),
        ("flow", "cube", outer | {"brim_flow_ratio": .8, "initial_layer_speed": 12}),
        ("wide", "cube", outer | first),
        ("fine", "cube", outer | dict(nozzle_diameter=.2, layer_height=.1,
                                      initial_layer_print_height=.1, initial_layer_line_width=.25,
                                      line_width=.22, inner_wall_line_width=.22, outer_wall_line_width=.22,
                                      brim_object_gap=.15, brim_width=5)),
        ("closed", "cube", outer | {"seam_gap": "0%"}),
        ("auto", "post", {"brim_type": "auto_brim"}),
        ("ears", "cube", ears),
        ("threshold", "cube", ears | {"brim_ears_max_angle": 80}),
        ("ear_gap", "cube", ears | {"brim_width": 4, "brim_object_gap": .2}),
        ("corners", "bracket", ears),
        ("profile", "hole", profile),
        ("cylinder", "cylinder", outer | {"skirt_loops": 1}),
        ("bracket", "bracket", outer | {"skirt_loops": 2}),
        ("raft", "cube", outer | {"skirt_loops": 1, "raft_layers": 3}),
    ]
    diagnostics = [
        ("arch", "arch-0", outer | {"brim_width": 2, "skirt_loops": 1, "enable_support": 1,
                                    "support_style": "snug", "independent_support_layer_height": 0}),
        ("nested", "nested", outer | {"brim_type": "outer_and_inner", "skirt_loops": 1}),
        ("islands", "islands", outer | {"brim_width": 5, "skirt_loops": 1}),
    ]
    print("case skirt_E brim_E max_XY_or_E edge_mm start_mm (Rust/Orca)")
    for case, name, changes in cases + diagnostics:
        options = {"precise_z_height": 0, "initial_layer_line_width": .4, "filament_max_volumetric_speed": 20,
                   "brim_type": "no_brim", "skirt_loops": 0} | changes
        fixture = Path("fixtures", name+".stl").resolve()
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            directory = Path(tmp).resolve()
            ref = reference(orca, fixture, "arachne", directory,
                            overrides=options | {"slow_down_for_layer_cooling": 0},
                            include_adhesion=True)
            path = directory/"adhesion.json"
            path.write_text(json.dumps(options))
            out = subprocess.run([inspect, fixture, "--profile", path],
                                 check=True, capture_output=True, text=True)
            compare(case, parse(out.stdout, False, True), ref, (case, name, changes) in diagnostics)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect)
