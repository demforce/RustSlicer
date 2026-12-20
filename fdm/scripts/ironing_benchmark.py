"""Measure support ironing, solid interfaces and short paths against OrcaSlicer v2.5.4."""
import argparse
import json
import math
from pathlib import Path
import subprocess
import tempfile

from compare_reference import parse
from reference_suite import reference
from support_benchmark import BASE, CONTACT, extent
from surface_benchmark import direction
from wall_benchmark import filament, metrics

IRON = "Ironing"


def compare(case, rust, ref, diagnostic):
    if len(rust) != 20 or len(ref) != 20:
        raise ValueError(f"{case}: expected 20 layers")
    worst, envelope, roof = 0., 0., 0.
    positions = []
    for i, (a, b) in enumerate(zip(rust, ref), 1):
        if abs(a.z-b.z) > .00001:
            raise ValueError(f"{case}: Z mismatch at {i}")
        for role in (IRON, CONTACT):
            if (role in a.roles) != (role in b.roles):
                raise ValueError(f"{case}: {role} on different layers at {i}")
        if case in ("speed", "absolute") and i > 1:
            for role in (BASE, CONTACT):
                if a.support_feeds.get(role) != b.support_feeds.get(role):
                    raise ValueError(f"{case}: {role} speed mismatch at {i}")
        if CONTACT in a.roles:
            roof = max(roof, abs(filament([a], CONTACT)/filament([b], CONTACT)-1))
        if IRON not in a.roles:
            continue
        positions.append(i)
        if a.iron_heights != b.iron_heights or None in a.iron_heights:
            raise ValueError(f"{case}: bead height {a.iron_heights} vs {b.iron_heights}")
        if a.support_feeds[IRON] != b.support_feeds[IRON]:
            raise ValueError(f"{case}: speed {a.support_feeds[IRON]} vs {b.support_feeds[IRON]}")
        w, x = metrics([a], IRON)
        v, y = metrics([b], IRON)
        if abs(w-v) > .001:
            raise ValueError(f"{case}: ironing width mismatch at {i}")
        if case != "concentric" and abs(math.sin(direction(a, IRON)-direction(b, IRON))) > .002:
            raise ValueError(f"{case}: ironing direction mismatch at {i}")
        worst = max(worst, abs(x/y-1), abs(filament([a], IRON)/filament([b], IRON)-1))
        envelope = max(envelope, *(abs(l-r) for l, r in zip(extent(a, IRON), extent(b, IRON))))
    if len(positions) != (0 if case in ("off", "loop") else 1):
        raise ValueError(f"{case}: unexpected contact layers {positions}")
    if not diagnostic and (worst > .01 or envelope > .15 or roof > .05):
        raise ValueError(f"{case}: ironing {worst:.2%}, extent {envelope:.3f}, interface {roof:.2%}")
    consumption = [f"{filament(rust, r):.4f}/{filament(ref, r):.4f}" for r in (IRON, CONTACT)]
    print(case, positions, *consumption, f"{worst:.2%}", f"{envelope:.3f}", f"{roof:.2%}",
          "diagnostic" if diagnostic else "checked", flush=True)


def run(orca, inspect):
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        result = subprocess.run([orca, "--help"], cwd=tmp, capture_output=True, text=True)
    if "OrcaSlicer-2.5.4" not in result.stdout + result.stderr:
        raise ValueError("Expected OrcaSlicer v2.5.4")
    profile = json.loads(Path("examples/support_ironing.json").read_text())
    short = {"small_support_perimeter_threshold": 100, "support_speed": 20,
             "support_interface_speed": 12}
    cases = [
        ("default", "arch-0", {}), ("vertical", "arch-90", {}), ("rotated", "arch-30", {}),
        ("flow", "arch-0", {"support_ironing_flow": "20%", "ironing_speed": 17}),
        ("dense", "arch-0", {"support_ironing_spacing": .05}),
        ("wide", "arch-0", {"support_ironing_spacing": .25}),
        ("angle", "arch-0", {"support_angle": 30}),
        ("concentric", "arch-0", {"support_ironing_pattern": "concentric"}),
        ("off", "arch-0", {"support_interface_top_layers": 0}),
        ("two", "arch-0", {"support_interface_top_layers": 2}),
        ("gap", "arch-0", {"support_top_z_distance": .4}),
        ("width", "arch-0", {"support_line_width": .5}),
        ("ratios", "arch-0", {"support_interface_flow_ratio": .75, "set_other_flow_ratios": 1}),
        ("speed", "arch-0", short | {"small_support_perimeter_speed": "25%"}),
        ("absolute", "arch-0", short | {"small_support_perimeter_speed": 7}),
        ("loop", "arch-0", {"support_interface_loop_pattern": 1, "support_ironing": 0}),
        ("grid", "arch-0", {"support_style": "grid"}),
        ("organic", "arch-0", {"support_type": "tree(auto)", "support_style": "organic"}),
        ("rectilinear", "arch-0", {"support_interface_pattern": "rectilinear"}),
        ("interlaced", "arch-0", {"support_interface_pattern": "rectilinear_interlaced"}),
    ]
    diagnostics = [
        ("rings", "arch-0", {"support_interface_pattern": "concentric"}),
        ("crossed", "arch-0", {"support_interface_pattern": "grid"}),
        ("bottom", "window", {"support_interface_bottom_layers": 2}),
        ("slim", "arch-0", {"support_type": "tree(auto)", "support_style": "tree_slim"}),
    ]
    print("case layer ironing_E interface_E max_XY_or_E extent_mm max_interface_E (Rust/Orca)")
    for case, name, changes in cases + diagnostics:
        options = profile | {"initial_layer_line_width": .4} | changes
        fixture = Path("fixtures", name+".stl").resolve()
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            directory = Path(tmp).resolve()
            ref = reference(orca, fixture, "arachne", directory,
                            overrides=options | {"independent_support_layer_height": 0})
            path = directory/"support.json"
            path.write_text(json.dumps(options))
            out = subprocess.run([inspect, fixture, "--profile", path],
                                 check=True, capture_output=True, text=True)
            compare(case, parse(out.stdout, False), ref, (case, name, changes) in diagnostics)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect)
