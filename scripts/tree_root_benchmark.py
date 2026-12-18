"""Measure non-organic tree base extents and layerwise filament against OrcaSlicer."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median
import tempfile

from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import arch, save
from reference_suite import reference
from support_benchmark import BASE, CONTACT, extent
from threemf_benchmark import run
from wall_benchmark import filament


def cases():
    for style in ("tree_slim", "tree_strong", "tree_hybrid"):
        for ledge in (False, True):
            for height in (2, 6, 10, 16, 24):
                for angle in (0, 30, 90):
                    yield style, ledge, height, angle, "default", {}
            for name, cfg in [
                ("narrow", dict(tree_support_branch_diameter=3)),
                ("broad", dict(tree_support_branch_diameter=7)),
                ("steep", dict(tree_support_branch_angle=20)),
                ("cylinder", dict(tree_support_branch_diameter_angle=0)),
                ("taper", dict(tree_support_branch_diameter_angle=10)),
                ("brim", dict(tree_support_auto_brim=0, tree_support_brim_width=1)),
                ("spacing", dict(tree_support_branch_distance=4)),
                ("single", dict(tree_support_wall_count=1))
            ]:
                yield style, ledge, 16, 0, name, cfg


def clearance_cases():
    """Exercise different XY distances at intermediate heights and rotations."""
    for style in ("tree_slim", "tree_strong", "tree_hybrid"):
        for ledge in (False, True):
            for height, angle in ((8, 17), (14, 45), (18, 73)):
                for gap in (.1, .6, 1.2):
                    yield style, ledge, height, angle, f"gap-{gap}", dict(support_object_xy_distance=gap)


def compare(layers, ref):
    if len(layers) != len(ref) or not ref:
        raise ValueError("Unexpected layer schedule")
    errors, e, total = [], 0., 0.
    roles = True
    for a, b in zip(layers, ref):
        if abs(a.z-b.z) > .00001:
            raise ValueError("Inconsistent layer Z")
        roles &= (a.roles & {BASE, CONTACT}) == (b.roles & {BASE, CONTACT})
        if BASE in a.roles and BASE in b.roles:
            errors.append(max(abs(x-y) for x, y in zip(extent(a, BASE), extent(b, BASE))))
        target = filament([b], BASE)
        e += abs(filament([a], BASE)-target)
        total += target
    if not errors or BASE not in layers[0].roles or BASE not in ref[0].roles:
        raise ValueError("No branch on plate")
    return dict(roles=int(roles), layers=len(errors), first_mm=errors[0],
                mean_mm=sum(errors)/len(errors), worst_mm=max(errors),
                base_e=filament(layers, BASE), interface_e=filament(layers, CONTACT),
                layer_error_pct=100*e/total)


def measure(args, folder, style, ledge, height, angle, name, changes):
    model = folder / "test.stl"
    profile = folder / "profile.json"
    save(model, arch(angle, cantilever=ledge, height=height))
    cfg = dict(enable_support=1, support_type="tree(auto)", support_style=style,
               high_precision_gcode=1, independent_support_layer_height=0,
               enable_arc_fitting=0, initial_layer_line_width=.4) | changes
    profile.write_text(json.dumps(cfg))
    ref = reference(args.orca, model, "arachne", folder, overrides=cfg)
    row = dict(style=style, model="ledge" if ledge else "arch", height=height,
               angle=angle, case=name, orca_base_e=filament(ref, BASE),
               orca_interface_e=filament(ref, CONTACT))
    for key, exe in (("", args.inspect), ("before_", args.baseline)):
        if exe:
            text, _ = run([exe, model, "--profile", profile])
            values = compare(parse(text, False), ref)
            row.update({key+k: round(v, 7) for k, v in values.items()})
    return row


def benchmark(args):
    check_version(args.orca)
    rows = []
    for case in clearance_cases() if args.clearance else cases():
        with tempfile.TemporaryDirectory(dir="fixtures") as d:
            row = measure(args, Path(d).resolve(), *case)
        rows.append(row)
        if not row["roles"]:
            print("Role mismatch", case, flush=True)
    if args.csv:
        with args.csv.open("w", newline="") as out:
            writer = csv.DictWriter(out, fieldnames=rows[0])
            writer.writeheader()
            writer.writerows(rows)
    for prefix in (["before_", ""] if args.baseline else [""]):
        for style in ("tree_slim", "tree_strong", "tree_hybrid", "all"):
            items = [r for r in rows if style in ("all", r["style"])]
            if not items:
                continue
            print(prefix or "current", style,
                  f"roles {sum(r[prefix+'roles'] for r in items)}/{len(items)}",
                  *(f"{k}={median(r[prefix+k] for r in items):.4f}"
                    for k in ("first_mm", "mean_mm", "layer_error_pct")))
    if args.strict:
        if not all(r["roles"] for r in rows):
            raise SystemExit("Different support roles")
        for key, limit in (("first_mm", 1.), ("mean_mm", 1.), ("layer_error_pct", 11.)):
            if median(r[key] for r in rows) > limit:
                raise SystemExit(f"Median {key} exceeds {limit}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--csv", type=Path)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--clearance", action="store_true", help="Vary XY clearance, rotation and height")
    parser.add_argument("--strict", action="store_true", help="Check support roles and median extent and filament errors")
    args = parser.parse_args()
    args.orca = args.orca.resolve()
    benchmark(args)
