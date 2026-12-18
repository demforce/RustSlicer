"""Normal support placement and extrusion against the OrcaSlicer v2.5.4 CLI."""
import argparse
import json
import math
from pathlib import Path
import subprocess
import tempfile

from compare_reference import parse
from reference_suite import reference
from surface_benchmark import direction
from wall_benchmark import filament, metrics

BASE, CONTACT = "Support", "Support interface"


def extent(layer, role):
    points = [p for segment, (r, *_) in zip(layer.segments, layer.beads)
              if role == r for p in segment]
    # The CLIs use different bed origins. Compare both edges in each axis
    # relative to the center of the outer walls.
    x, y, a, b = layer.bounds()
    return [op(axis)-center for axis, center in zip(zip(*points), ((a+x)/2, (b+y)/2))
            for op in (min, max)]


def compare(case, rust, ref, diagnostic):
    if len(rust) != 20 or len(ref) != 20:
        raise ValueError(f"{case}: expected 20 layers")
    worst, envelope = 0., 0.
    for i, (a, b) in enumerate(zip(rust, ref), 1):
        if abs(a.z-b.z) > .00001:
            raise ValueError(f"{case}: Z mismatch at {i}")
        for role in (BASE, CONTACT):
            if (role in a.roles) != (role in b.roles):
                raise ValueError(f"{case}: {role} on different layers at {i}")
            if role not in a.roles:
                continue
            w, x = metrics([a], role)
            v, y = metrics([b], role)
            if abs(w-v) > .001:
                raise ValueError(f"{case}: {role} width mismatch at {i}")
            worst = max(worst, abs(x/y-1), abs(filament([a], role)/filament([b], role)-1))
            envelope = max(envelope, *(abs(l-r) for l, r in zip(extent(a, role), extent(b, role))))
            # A perimeter or a grid does not have a unique longest direction.
            if i > 1 and not diagnostic and case not in ("concentric", "zero_gap", "crossed"):
                left, right = direction(a, role), direction(b, role)
                # The two corner contacts are mirrored. The longest
                # diagonal can belong to either of them.
                mirrored = case == "skip_ledge" and abs(math.sin(left+right)) <= .002
                if not mirrored and abs(math.sin(left-right)) > .002:
                    raise ValueError(f"{case}: {role} direction mismatch at {i}")
    if not diagnostic and (worst > .05 or envelope > .5):
        raise ValueError(f"{case}: maximum layer delta {worst:.2%}, extent {envelope:.3f} mm")
    consumption = [f"{filament(rust, r):.3f}/{filament(ref, r):.3f}" for r in (BASE, CONTACT)]
    print(case, *consumption, f"{worst:.2%}", f"{envelope:.3f}",
          "diagnostic" if diagnostic else "checked")


def run(orca, inspect):
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        result = subprocess.run([orca, "--help"], cwd=tmp, capture_output=True, text=True)
    if "OrcaSlicer-2.5.4" not in result.stdout + result.stderr:
        raise ValueError("Expected OrcaSlicer v2.5.4")
    profile = json.loads(Path("examples/supports.json").read_text())
    print("case  base E(mm)  interface E(mm) [Rust/Orca]  max XY/E error  max extent error(mm)")
    checks = [
        ("snug", "arch-0", {}), ("vertical", "arch-90", {}), ("rotated", "arch-30", {}),
        ("skip_span", "arch-0", {"bridge_no_support": 1}),
        ("zero_gap", "arch-0", {"support_top_z_distance": 0}),
        ("large_gap", "arch-0", {"support_top_z_distance": .4, "support_interface_top_layers": 2}),
        ("no_interface", "arch-0", {"support_interface_top_layers": 0}),
        ("clearance", "arch-0", {"support_object_xy_distance": 1}),
        ("angle", "arch-0", {"support_angle": 90}),
        ("wider", "arch-0", {"support_line_width": .5}),
        ("flows", "arch-0", {"set_other_flow_ratios": 1, "support_flow_ratio": .9,
                              "support_interface_flow_ratio": .8}),
        ("alternating", "arch-0", {"support_base_pattern": "rectilinear-grid"}),
        ("dense", "arch-0", {"support_interface_spacing": 0}),
        ("rectilinear", "arch-0", {"support_interface_pattern": "rectilinear"}),
        ("crossed", "arch-0", {"support_interface_pattern": "grid"}),
        ("concentric", "arch-0", {"support_interface_pattern": "concentric"}),
        ("interlaced", "arch-0", {"support_interface_pattern": "rectilinear_interlaced"}),
        ("expansion", "arch-0", {"support_expansion": 1}),
        ("narrow_foot", "arch-0", {"raft_first_layer_expansion": 0}),
        ("ledge", "cantilever", {}),
        ("skip_ledge", "cantilever", {"bridge_no_support": 1}),
        ("plate_only", "window", {"support_on_build_plate_only": 1}),
        ("grid", "arch-0", {"support_style": "grid"}),
    ]
    diagnostics = [
        ("window", "window", profile),
        ("bottom_gap", "window", {"support_bottom_z_distance": .4, "support_interface_bottom_layers": -1}),
    ]
    for case, name, changes in checks + diagnostics:
        options = {"enable_support": 1, "support_style": "snug",
                   "initial_layer_line_width": .4} | changes
        fixture = Path("fixtures", name+".stl").resolve()
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            directory = Path(tmp).resolve()
            ref = reference(orca, fixture, "arachne", directory,
                            overrides=options | {"independent_support_layer_height": 0})
            path = directory/"support.json"
            path.write_text(json.dumps(options))
            out = subprocess.run([inspect, fixture, "--profile", path],
                                 check=True, capture_output=True, text=True)
            rust = parse(out.stdout, False)
            compare(case, rust, ref, (case, name, changes) in diagnostics)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect)
