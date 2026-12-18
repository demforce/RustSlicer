"""Check which parts of an overhang still need support against OrcaSlicer v2.5.4."""
import argparse
import json
from pathlib import Path
from statistics import median
import subprocess
import tempfile

from conical_benchmark import center, slice_pair
from support_benchmark import BASE, CONTACT
from wall_benchmark import filament, metrics

BRIDGE, BOTTOM = "Bridge", "Bottom surface"
ROLES = BASE, CONTACT, BRIDGE, BOTTOM


def cases():
    profile = json.loads(Path("examples/bridge_supports.json").read_text())
    yield "grid", "cantilever", dict(support_style="grid")
    for name in ("arch-0", "arch-90", "window", "cantilever", "shelf", "tall-ledge"):
        yield name, name, {}
    for name in ("arch-0", "cantilever", "shelf"):
        yield name+"_no_shell", name, dict(bottom_shell_layers=0)
        yield name+"_thick", name, profile
    for name in ("cantilever", "shelf"):
        yield name+"_narrow", name, dict(raft_first_layer_expansion=0)
        yield name+"_no_roof", name, dict(support_interface_top_layers=0)
        yield name+"_wide", name, dict(support_line_width=.5)
        yield name+"_overlap", name, dict(infill_wall_overlap="40%")
    contact = dict(bridge_no_support=0, support_top_z_distance=0)
    yield "direct", "arch-0", contact
    yield "direct_pair", "arch-0", contact | dict(wall_loops=2)
    yield "direct_half", "arch-0", contact | dict(bottom_surface_density="50%")
    yield "direct_thick", "arch-0", contact | dict(thick_bridges=1)
    yield "direct_ledge", "cantilever", contact
    yield "excluded", "arch-0", dict(support_top_z_distance=0)
    for flow in (.8, 1, 1.2):
        yield f"round_{flow}", "arch-0", dict(bridge_no_support=0, thick_bridges=1, bridge_flow=flow)


def wall_cases(name, sweep):
    variants = [("", {})]
    if sweep:
        variants.extend([
            ("_wide", dict(support_line_width=.5)),
            ("_tight", dict(support_interface_spacing=.3)),
            ("_overlap", dict(infill_wall_overlap="40%")),
            ("_thick", dict(thick_bridges=1)),
            ("_angled", dict(support_angle=45)),
            ("_vertical", dict(support_angle=90)),
        ])
    for count in (2, 3, 4):
        label = f"{name}_{count}"
        if count == 2:
            label = {"cantilever": "pair", "shelf": "frame"}.get(name, label)
        for tag, settings in variants:
            yield label+tag, name, dict(wall_loops=count) | settings


def edges(layer, role, origin):
    points = [p for segment, (r, *_) in zip(layer.segments, layer.beads) if r == role for p in segment]
    return [op(axis)-c for axis, c in zip(zip(*points), origin) for op in (min, max)]


def compare(case, rust, ref, diagnostic, roles=ROLES):
    if not ref or len(rust) != len(ref):
        raise ValueError(f"{case}: different layer counts")
    origins = center(rust), center(ref)
    worst, envelope, width = 0., 0., 0.
    missing = []
    for i, (a, b) in enumerate(zip(rust, ref), 1):
        if abs(a.z-b.z) > .00001:
            raise ValueError(f"{case}: Z mismatch at {i}")
        for role in roles:
            if i == 1 and role == BOTTOM:
                continue
            if (role in a.roles) != (role in b.roles):
                missing.append(f"{role}@{i}")
                continue
            if role not in a.roles:
                continue
            w, x = metrics([a], role)
            v, y = metrics([b], role)
            width = max(width, abs(w-v))
            worst = max(worst, abs(x/y-1), abs(filament([a], role)/filament([b], role)-1))
            left, right = edges(a, role, origins[0]), edges(b, role, origins[1])
            envelope = max(envelope, *(abs(l-r) for l, r in zip(left, right)))
    quantities = []
    for role in roles:
        start = int(role == BOTTOM)
        quantities.append(f"{filament(rust[start:], role):.3f}/{filament(ref[start:], role):.3f}")
    errors = ("n/a",) * 3 if missing else (f"{worst:.2%}", f"{envelope:.3f}", f"{width:.5f}")
    print(case, *quantities, *errors, "diagnostic" if diagnostic else "checked", *missing)
    return not missing and width <= .001 and worst <= .05 and envelope <= .5


def check_version(orca):
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        result = subprocess.run([orca, "--help"], cwd=tmp, capture_output=True, text=True)
    if "OrcaSlicer-2.5.4" not in result.stdout + result.stderr:
        raise ValueError("Expected OrcaSlicer v2.5.4")


def run(orca, inspect, strict, sweep):
    check_version(orca)
    diagnostics = [
        ("lip", "lip", {}),
        ("rotated", "cantilever-30", {}),
        ("diagonal", "arch-30", {}),
    ]
    checks = [*cases(), *wall_cases("cantilever", sweep), *wall_cases("shelf", sweep)]
    if sweep:
        checks.extend(wall_cases("cantilever-30", True))
    failed = []
    print("case base_E interface_E bridge_E bottom_E_after_first [Rust/Orca mm] max_XY/E extent_mm width_mm")
    for mode in ("arachne", "classic"):
        options = dict(enable_support=1, support_style="snug", bridge_no_support=1,
                       independent_support_layer_height=0, initial_layer_line_width=.4,
                       wall_generator=mode, bottom_shell_layers=3, top_shell_layers=3,
                       sparse_infill_density="100%")
        for label, name, changes in checks + diagnostics:
            case = mode+"_"+label
            repeats = 3 if label == "tall-ledge" else 1
            rust, ref, times, timings = slice_pair(orca, inspect, name, mode, options | changes, repeats)
            diagnostic = (label, name, changes) in diagnostics
            if not compare(case, rust, ref, diagnostic) and (strict or not diagnostic):
                failed.append(case)
            if repeats > 1:
                print("median CLI ms", case, f"{median(times):.2f}/{median(timings):.2f}")
    if failed:
        raise ValueError(f"Outside tolerances: {', '.join(failed)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--strict", action="store_true", help="Apply the same gates to diagnostics")
    parser.add_argument("--sweep", action="store_true",
                        help="Also vary support spacing, width, overlap, bridge thickness and angle, including rotated ledges")
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect, args.strict, args.sweep)
