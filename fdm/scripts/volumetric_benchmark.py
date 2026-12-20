"""Check automatic bridge speeds and explicit wall feeds against OrcaSlicer 2.5.4."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from compare_reference import parse
from reference_suite import pair
from wall_benchmark import filament

BRIDGE = "Internal Bridge"
WALL = "Outer wall"


def bridges():
    yield "profile", {}
    for label, change in (
        ("absolute_zero", dict(internal_bridge_speed=0)),
        ("disabled", dict(filament_adaptive_volumetric_speed=0)),
        ("empty", dict(volumetric_speed_coefficients="")),
        ("zeros", dict(volumetric_speed_coefficients="0 0 0 0 0 0")),
        ("short", dict(volumetric_speed_coefficients="1 2 3")),
        ("extra", dict(volumetric_speed_coefficients="0 0 0 0 0 1 2")),
        ("cap", dict(filament_max_volumetric_speed=1.5)),
        ("explicit", dict(internal_bridge_speed=28)),
        ("relative", dict(internal_bridge_speed="100%", bridge_speed=23)),
        ("internal_flow", dict(internal_bridge_flow=.8)),
        ("filament_flow", dict(filament_flow_ratio=.95)),
        ("print_flow", dict(print_flow_ratio=1.1)),
        ("two_layers", dict(enable_extra_bridge_layer="internal_bridge_only")),
    ):
        yield label, change
    for term in range(6):
        row = [0] * 6
        row[term] = 2
        yield f"term_{term}", dict(volumetric_speed_coefficients=" ".join(map(str, row)),
                                  thick_internal_bridges=0, bridge_line_width=.35)
    for thick in (0, 1):
        for label, change in (
            ("narrow", dict(bridge_line_width=.3)),
            ("wide", dict(bridge_line_width=.4)),
            ("scaled", dict(bridge_flow=.64)),
            ("fine", dict(layer_height=.1, initial_layer_print_height=.1)),
            ("coarse", dict(layer_height=.25, initial_layer_print_height=.25)),
            ("mixed", dict(bridge_flow=.81, internal_bridge_flow=.85, bridge_line_width=.35)),
        ):
            yield f"{label}_{thick}", change | dict(thick_internal_bridges=thick)


def cases(profile):
    for generator in ("arachne", "classic"):
        for label, options in bridges():
            yield BRIDGE, label, "cube", profile | options | dict(wall_generator=generator)
    for fixture in ("cube", "thin-wall", "rib", "medium", "split", "slot", "taper", "transition"):
        yield WALL, fixture, fixture, profile | dict(wall_generator="arachne",
                                                     small_perimeter_threshold=0, internal_bridge_speed=25)


def samples(job, role):
    # Compare the distinct (width, speed) pairs on each layer, independent
    # of seam placement, path direction, tessellation or command ordering.
    for i, layer in enumerate(job, 1):
        widths = [w for r, w, *_ in layer.beads if r == role]
        if not widths:
            continue
        if role == WALL:
            values = {(w, speed/60) for w, (_, _, speed, *_) in
                      zip(widths, layer.wall_motion, strict=True)}
        else:
            width, = set(widths)
            values = {(width, f/60) for f in layer.bridge_feeds[BRIDGE]}
        if not values or min(v for _, v in values) <= 0:
            raise ValueError(f"Bad feed on layer {i}")
        yield i, values


def compare(rust, ref, role):
    left, right = (dict(samples(job, role)) for job in (rust, ref))
    if not left or left.keys() != right.keys() or len(rust) != len(ref):
        raise ValueError(f"{role} layers differ {list(left)} / {list(right)}")
    errors = []
    for layer in left:
        if abs(rust[layer-1].z-ref[layer-1].z) > 1e-5:
            raise ValueError("Layer heights differ")
        for a, b in ((left[layer], right[layer]), (right[layer], left[layer])):
            for width, speed in a:
                errors.append(min((abs(speed-v) for w, v in b if abs(w-width) <= .00001),
                                  default=float("inf")))
    speeds = [[v for pairs in layers.values() for _, v in pairs] for layers in (left, right)]
    return dict(layers=len(left), rust_pairs=len(speeds[0]), orca_pairs=len(speeds[1]),
                rust_max_mm_s=max(speeds[0]), orca_max_mm_s=max(speeds[1]),
                max_delta_mm_s=max(errors), rust_E_mm=filament(rust, role), orca_E_mm=filament(ref, role))


def run(args):
    check_version(args.orca.resolve())
    profile = json.loads(Path("examples/volumetric.json").read_text())
    rows = []
    for role, name, model, options in cases(profile):
        # A bare --option= makes Orca consume the following flag as its value.
        # Pass an empty quoted string for an empty coStrings entry.
        quoted = {"volumetric_speed_coefficients": '""'} if name == "empty" else None
        texts, times = pair(args.orca.resolve(), args.inspect, model, options, args.repeats,
                            reference_only=quoted)
        expected = f'; filament_max_volumetric_speed = {options["filament_max_volumetric_speed"]}'
        if expected not in texts[1].splitlines():
            raise ValueError(f"{name} reference lost the filament maximum")
        rust, ref = [parse(text, index == 1) for index, text in enumerate(texts)]
        row = dict(role=role, case=name, generator=options["wall_generator"],
                   **compare(rust, ref, role), rust_cli_ms=times[0], orca_cli_ms=times[1])
        if role == WALL:
            control, _ = pair(args.orca.resolve(), args.inspect, model,
                              options | dict(filament_adaptive_volumetric_speed=0), 1)
            for i, job in enumerate((rust, ref)):
                if dict(samples(job, role)) != dict(samples(parse(control[i], i == 1), role)):
                    raise ValueError(f"{name} explicit feed changed when enabling the fit")
        row["matched"] = row["max_delta_mm_s"] <= .001
        rows.append(row)
        print(name, row["generator"], f'{row["rust_max_mm_s"]:.5f}/{row["orca_max_mm_s"]:.5f}',
              f'{row["max_delta_mm_s"]:.6f}', flush=True)
    if args.csv:
        with args.csv.open("w", newline="") as stream:
            writer = csv.DictWriter(stream, fieldnames=rows[0])
            writer.writeheader()
            writer.writerows(rows)
    for role in (BRIDGE, WALL):
        subset = [r for r in rows if r["role"] == role]
        print(role, f'{sum(r["matched"] for r in subset)}/{len(subset)}',
              "layers", sum(r["layers"] for r in subset),
              "max_delta_mm_s", max(r["max_delta_mm_s"] for r in subset))
    print("median_CLI_ms", *(round(median(r[k + "_cli_ms"] for r in rows), 3) for k in ("rust", "orca")))
    if args.strict and not all(r["matched"] for r in rows):
        raise ValueError("Width or speed outside tolerance")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("orca", type=Path)
    cli.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    cli.add_argument("--strict", action="store_true")
    cli.add_argument("--csv", type=Path)
    cli.add_argument("--repeats", type=int, default=1)
    args = cli.parse_args()
    if args.repeats < 1:
        cli.error("--repeats must be positive")
    run(args)
