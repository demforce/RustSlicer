"""Material compensation and deposition from two single-tool, linear G-code exports."""
import argparse
import json
import math
from pathlib import Path
from statistics import median
import struct

from bridge_support_benchmark import check_version
from compare_reference import parse
from reference_suite import pair


def cases(models):
    if models:
        for name in ("thin-wall", "rib", "medium", "slot", "split", "taper", "fin",
                     "transition", "hole", "bracket", "islands", "cylinder", "arch-0",
                     "shelf", "window"):
            yield name, name, {}
        return
    yield "example", "cube", {}
    yield "identity", "cube", dict(filament_shrink="100%", filament_shrinkage_compensation_z="100%")
    for xy in (50, 75, 90, 98, 99.5, 100, 105, 120, 150):
        yield f"xy-{xy}", "cube", dict(filament_shrink=f"{xy}%")
    for z in (50, 75, 90, 98, 99.5, 100, 105, 120, 150):
        yield f"z-{z}", "cube", dict(filament_shrinkage_compensation_z=f"{z}%")
    for coefficient in (0.25, 0.4157, 0.5, 1):
        yield f"pellet-{coefficient}", "cube", dict(
            pellet_modded_printer=1, pellet_flow_coefficient=coefficient)
    yield "fixed-Z", "cube", dict(precise_z_height=0)
    yield "classic", "cube", dict(wall_generator="classic")
    yield "brim", "cube", dict(brim_type="outer_only", brim_width=3)
    yield "diameter", "cube", dict(filament_diameter=2.85)
    yield "mass", "cube", dict(filament_density=2.1, filament_cost=250)
    yield "cost", "cube", dict(filament_cost=1000)


def translation(name):
    # The CLI translates the original STL center to (100, 100). Do not
    # recenter the compensated prints as that would hide placement errors.
    faces = struct.iter_unpack("<12fH", Path("fixtures", name+".stl").read_bytes()[84:])
    points = [face[i:i+2] for face in faces for i in (3, 6, 9)]
    return [100 - (min(axis)+max(axis))/2 for axis in zip(*points)]


def wall_bounds(layer):
    # Overhangs and recovered ribs can be the only perimeter on a layer.
    points = [p for bead, segment in zip(layer.beads, layer.segments)
              if bead[0] in ("Outer wall", "Inner wall", "Overhang wall") for p in segment]
    if not points:
        raise ValueError(f"No walls at Z={layer.z} in {layer.roles}")
    x, y = zip(*points)
    return min(x), min(y), max(x), max(y)


def totals(text):
    tags = ("filament used [mm]", "filament used [cm3]", "total filament used [g]",
            "total filament cost")
    return [float(next(line.split("=")[1] for line in text.splitlines()
                       if line.startswith("; "+tag+" = "))) for tag in tags]


def run(args):
    base = json.loads(Path("examples/material.json").read_text())
    inspect = Path("target/release/examples/inspect").resolve()
    results, elapsed = [], []
    for label, name, changes in cases(args.models):
        settings = base | changes
        extra = dict(slow_down_for_layer_cooling=0)
        if settings.get("pellet_modded_printer"):
            # Reproduce the diameter update made by the Orca desktop UI.
            extra["filament_diameter"] = math.sqrt(4/(math.pi*settings["pellet_flow_coefficient"]))
        texts, times = pair(args.orca.resolve(), inspect, name, settings,
                            args.repeats, reference_only=extra)
        elapsed.append(times)
        rust, ref = [parse(t, i, include_adhesion=True) for i, t in enumerate(texts)]
        shift = translation(name)*2
        xy = max(abs(a+d-b) for r, o in zip(rust, ref)
                 for a, b, d in zip(wall_bounds(r), wall_bounds(o), shift))
        z = max(abs(r.z-o.z) for r, o in zip(rust, ref))
        lengths = [sum(e for layer in job for _, _, _, e in layer.beads) for job in (rust, ref)]
        delta = abs(lengths[0]/lengths[1]-1)*100
        ours, other = map(totals, texts)
        # Reference statistics are rounded to two decimals.
        stats = all(abs(a-b) <= 0.0051 + b*0.01 for a, b in zip(ours, other))
        checks = (xy <= 0.01, len(rust) == len(ref) and z <= 0.00011,
                  delta <= 1 and abs(ours[0]-lengths[0]) <= 0.0005, stats)
        results.append(checks)
        print(f"{label:14} layers={len(rust)}/{len(ref)} xy={xy:.5f} z={z:.5f} "
              f"E={lengths[0]:.5f}/{lengths[1]:.5f} diff={delta:.4f}% "
              f"cm3={ours[1]:.6f}/{other[1]} g={ours[2]:.6f}/{other[2]} "
              f"cost={ours[3]:.6f}/{other[3]} ms={times[0]:.2f}/{times[1]:.2f} "
              + "".join("+" if c else "-" for c in checks), flush=True)
    total = sum(map(all, results))
    print(f"XY/Z/E/stats={list(map(sum, zip(*results)))} overall={total}/{len(results)} "
          "CLI median ms=%.2f/%.2f" % tuple(map(median, zip(*elapsed))))
    if args.strict and total != len(results):
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--models", action="store_true")
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--repeats", type=int, default=1)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    run(args)
