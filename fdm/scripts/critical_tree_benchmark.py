"""Compare automatic critical-region selection and tree material with OrcaSlicer v2.5.4."""
import argparse
import json
from pathlib import Path

from bridge_support_benchmark import BRIDGE, BOTTOM, check_version
from conical_benchmark import slice_pair
from support_benchmark import BASE, CONTACT
from wall_benchmark import filament


STYLES = ("organic", "tree_slim", "tree_strong", "tree_hybrid")


def tip_cases(profile):
    variants = [
        ("base", {}),
        ("ordinary", dict(support_critical_regions_only=0)),
        ("plate", dict(support_on_build_plate_only=1)),
        ("no_roof", dict(support_interface_top_layers=0)),
        ("fixed", dict(tree_support_branch_diameter_angle=0)),
        ("thin", dict(tree_support_branch_diameter=3)),
        ("single", dict(tree_support_wall_count=1)),
        ("brim", dict(tree_support_auto_brim=0, tree_support_brim_width=1)),
        ("gap", dict(support_top_z_distance=.4)),
        ("dense", dict(support_interface_spacing=.3)),
        ("wide", dict(support_line_width=.45)),
    ]
    for style in STYLES:
        for label, changes in variants:
            yield f"{style}_{label}", "floating-tip", profile | dict(support_style=style) | changes


def bridge_cases(profile, rotated):
    # A supported wall and the fill between the walls have different
    # spans. Probe each transition with the same 12 mm opening.
    for angle in ((30,) if rotated else (0, 90)):
        for count in (1, 2, 3):
            for limit in (12, 12.01, 12.41, 13.55, 13.6, 14.7, 15, 16):
                yield f"arch_{angle}_{count}_{limit}", f"arch-{angle}", profile | dict(
                    max_bridge_length=limit, wall_loops=count, support_critical_regions_only=0)
    if rotated:
        return
    for name in ("long-ledge", "ledge-6", "ledge-9", "cantilever"):
        for count in (1, 2, 3, 4):
            yield f"{name}_{count}", name, profile | dict(wall_loops=count)
    for label, changes in [
        ("off", dict(max_bridge_length=0)),
        ("below", dict(max_bridge_length=7.35)),
        ("above", dict(max_bridge_length=7.36)),
        ("zero_gap", dict(support_top_z_distance=0)),
        ("gap", dict(support_top_z_distance=.4)),
        ("no_bottom", dict(bottom_shell_layers=0)),
        ("large_tip", dict(tree_support_tip_diameter=1.2)),
        ("two_layers", dict(support_interface_top_layers=2)),
        ("expand", dict(support_expansion=1)),
        ("contract", dict(support_expansion=-1)),
    ]:
        yield label, "long-ledge", profile | changes
    for width in (.3, .35, .45, .5):
        yield f"width_{width}", "long-ledge", profile | dict(support_line_width=width)


def cases(sweep):
    profile = json.loads(Path("examples/critical_trees.json").read_text())
    if sweep == "angles":
        # Keep the anchored fill below the limit for every orientation.
        # Any remaining contact should come from the perimeter edges.
        for split in (0, 1):
            for angle in range(0, 91, 5):
                for count in (1, 2, 3):
                    yield f"split_{split}_{angle}_{count}", f"arch-{angle}", profile | dict(
                        max_bridge_length=20, wall_loops=count, support_critical_regions_only=0,
                        detect_overhang_wall=split)
        return
    if sweep in ("bridges", "rotated"):
        yield from bridge_cases(profile, sweep == "rotated")
        return
    if sweep == "tips":
        yield from tip_cases(profile)
        return
    for style in STYLES:
        for name in ("arch-0", "arch-30", "arch-90", "cantilever", "cantilever-30", "shelf",
                     "lip", "window", "tall-arch", "tall-ledge", "slope", "short-ledge",
                     "long-ledge", "floating-tip"):
            yield f"{style}_{name}", name, profile | dict(support_style=style)
    for enabled in (0, 1):
        for name in ("arch-0", "cantilever"):
            yield f"direct_{enabled}_{name}", name, profile | dict(
                support_critical_regions_only=enabled, max_bridge_length=0, support_top_z_distance=0)


def layers(job, roles):
    return [i for i, layer in enumerate(job, 1) if any(role in layer.roles for role in roles)]


def run(orca, inspect, strict, sweep=None):
    check_version(orca)
    print("case supported_layers branch_E interface_E [Rust/Orca mm] max_total_E_delta")
    total = selected = by_role = matched = 0
    failed = []
    for case, name, options in cases(sweep):
        rust, ref, _, _ = slice_pair(orca, inspect, name, "arachne", options)
        if not ref or len(rust) != len(ref) or any(abs(a.z-b.z) > .00001 for a, b in zip(rust, ref)):
            raise ValueError(f"{case}: different layer counts or Z")
        total += 1
        left, right = (layers(job, (BASE, CONTACT)) for job in (rust, ref))
        same = left == right
        if options.get("support_top_z_distance") == 0:
            same &= all(layers(rust, (role,)) == layers(ref, (role,)) for role in (BRIDGE, BOTTOM))
        selected += same
        split = True
        worst = 0.
        amounts = []
        for role in BASE, CONTACT:
            split &= layers(rust, (role,)) == layers(ref, (role,))
            x, y = filament(rust, role), filament(ref, role)
            amounts.append(f"{x:.3f}/{y:.3f}")
            worst = max(worst, abs(x/y-1) if y else float("inf") if x else 0.)
        by_role += same and split
        accurate = same and split and worst <= .10
        matched += accurate
        delta = f"{worst:.2%}" if split else "n/a"
        status = "matched" if accurate else "material" if same else "selection"
        print(case, f"{len(left)}/{len(right)}", *amounts, delta, status)
        # On suspended islands always check direct vs interface contacts.
        check_material = strict or name == "floating-tip"
        if not same or (sweep and not split) or (check_material and not accurate):
            failed.append(case)
    print(f"{selected}/{total} selection, {by_role}/{total} layers by role, "
          f"{matched}/{total} including roles and filament")
    if failed:
        raise ValueError(f"Outside tolerances: {', '.join(failed)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--strict", action="store_true",
                        help="Also require identical layers per role and total filament within 10%% per role")
    sweep = parser.add_mutually_exclusive_group()
    sweep.add_argument("--tips", dest="sweep", action="store_const", const="tips",
                       help="Check layers and total filament per role in the floating-tip settings sweep")
    sweep.add_argument("--bridges", dest="sweep", action="store_const", const="bridges",
                       help="Check support layers by role across wall and bridge length thresholds")
    sweep.add_argument("--rotated", dest="sweep", action="store_const", const="rotated",
                       help="Check the bridge thresholds on the 30 degree arch")
    sweep.add_argument("--angles", dest="sweep", action="store_const", const="angles",
                       help="Sweep 19 arch orientations with and without overhang wall detection")
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect, args.strict, args.sweep)
