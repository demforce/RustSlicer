"""Measure normal grid support paths and contacts against OrcaSlicer v2.5.4."""
import argparse
from pathlib import Path
import tempfile

from bridge_support_benchmark import check_version, compare
from conical_benchmark import slice_pair
from fixtures import arch, save
from support_benchmark import BASE, CONTACT


def cases():
    variants = {
        "default": {},
        "skip": dict(bridge_no_support=1),
        "pair": dict(bridge_no_support=1, wall_loops=2),
        "four": dict(bridge_no_support=1, wall_loops=4),
        "wide": dict(support_line_width=.5),
        "tight": dict(support_interface_spacing=.3),
        "spacing": dict(support_base_pattern_spacing=2),
        "alt": dict(support_base_pattern="rectilinear-grid"),
        "narrow": dict(raft_first_layer_expansion=0),
        "vertical": dict(support_angle=90),
        "angled": dict(support_angle=45),
        "skip_angled": dict(bridge_no_support=1, support_angle=45),
        "skip_wide": dict(bridge_no_support=1, support_line_width=.5),
        "no_roof": dict(support_interface_top_layers=0),
        "clearance": dict(support_object_xy_distance=1),
        "expansion": dict(support_expansion=1),
        "rect": dict(support_interface_pattern="rectilinear"),
        "concentric": dict(support_interface_pattern="concentric"),
        "dense": dict(support_interface_spacing=0),
        "crossed": dict(support_interface_pattern="grid"),
    }
    for tag, overrides in variants.items():
        for name in ("arch-0", "cantilever", "shelf", "arch-90", "cantilever-30", "arch-30"):
            # With bridge exclusion the reference leaves an asymmetric strip
            # of support along one edge of the diagonal arch.
            diagnostic = name == "arch-30" and overrides.get("bridge_no_support") == 1
            yield f"{name}_{tag}", name, overrides, diagnostic


def wall_cases():
    for walls in (1, 2, 3, 4):
        for name in ("cantilever-30", "shelf", "cantilever", "tall-ledge"):
            for angle in (90, 45, 0):
                settings = dict(bridge_no_support=1, support_angle=angle, wall_loops=walls)
                yield f"{name}_{walls}_{angle}", name, settings, False


def angle_cases(directory):
    # Vary only the orientation of the STL. Keep the raster angle fixed.
    angles = sorted([*range(0, 91, 5), 29.9, 29.99, 29.999, 30.001, 30.01, 30.1])
    for angle in angles:
        name = f"arch-{angle}"
        save(directory / f"{name}.stl", arch(angle))
        yield name, str(directory / name), dict(bridge_no_support=1), True


def run(orca, inspect, strict, angles=False, walls=False):
    check_version(orca)
    failed = []
    total = matched = 0
    print("case base_E interface_E [Rust/Orca mm] max_XY/E extent_mm width_mm")
    modes = ("arachne",) if angles else ("arachne", "classic")
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        configurations = list(angle_cases(Path(tmp).resolve()) if angles else wall_cases() if walls else cases())
        for mode in modes:
            options = dict(enable_support=1, support_style="grid", independent_support_layer_height=0,
                           initial_layer_line_width=.4, wall_generator=mode, bottom_shell_layers=3,
                           top_shell_layers=3, sparse_infill_density="100%")
            for label, name, changes, diagnostic in configurations:
                case = f"{mode}_{label}"
                rust, ref, _, _ = slice_pair(orca, inspect, name, mode, options | changes)
                total += 1
                if compare(case, rust, ref, diagnostic, (BASE, CONTACT)):
                    matched += 1
                elif strict or not diagnostic:
                    failed.append(case)
    print(f"{matched}/{total} within tolerances including diagnostics")
    if failed:
        raise ValueError(f"Outside tolerances: {', '.join(failed)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--strict", action="store_true", help="Apply the same gates to diagnostics")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--walls", action="store_true",
                       help="Only run the grid sweep with 1–4 walls and 0, 45 or 90 degree support lines")
    group.add_argument("--angles", action="store_true",
                        help="Run only the Arachne bridge exclusion diagnostic at 25 arch rotations")
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect, args.strict, args.angles, args.walls)
