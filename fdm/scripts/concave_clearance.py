"""Check exported Rust centerlines against both notches of an L or T part."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

from compare_reference import crosses, parse
from concave_benchmark import model
from fixtures import save


def check(layers, shape, arm):
    lo = 10 if shape == "L" else 17-arm/2
    voids = [(lo+arm, 10+arm, 24, 24)]
    if lo > 10:
        voids.append((10, 10+arm, lo, 24))
    if len(layers) != 10:
        raise ValueError("Missing layers")
    count = 0
    for layer in layers:
        for bead, (a, b) in zip(layer.beads, layer.segments, strict=True):
            inside = all(10 <= x <= 24 for x in (*a, *b))
            if not inside or any(crosses(a, b, rect) for rect in voids):
                raise ValueError(f"{bead[0]} at Z={layer.z} leaves material from {a} to {b}")
            count += 1
    return count


def run(inspect, arms=False):
    base = json.loads(Path("examples/material.json").read_text()) | dict(
        filament_shrink="100%", filament_shrinkage_compensation_z="100%")
    widths = ((1.90, 2.00, 2.12, 2.13, 2.15, 2.25, 2.40, 2.53, 2.54, 2.55, 2.65, 2.8, 2.83)
              if arms else (3, 3.5, 4, 4.5, 5, 5.25, 5.5, 6, 7))
    count = jobs = 0
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        fixture = Path(tmp)/"part.stl"
        profile = Path(tmp)/"profile.json"
        for shape in ("L", "T"):
            for arm in widths:
                save(fixture, model(shape, arm))
                for angle in (0, 17, 30, 45, 73, 90, 125, 155):
                    for precision in (0, 1):
                        settings = base | dict(solid_infill_direction=angle, infill_direction=angle,
                                               high_precision_gcode=precision)
                        profile.write_text(json.dumps(settings))
                        text = subprocess.run([inspect, fixture, "--profile", profile], check=True,
                                              capture_output=True, text=True).stdout
                        try:
                            count += check(parse(text, False), shape, arm)
                        except ValueError as error:
                            raise ValueError(f"{shape}-{arm}, {angle} degrees, precision={precision}") from error
                        jobs += 1
    print(f"{jobs} jobs, {count} segments within the L and T outlines")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    cli.add_argument("--arms", action="store_true", help="check the one-, two- and three-bead range")
    args = cli.parse_args()
    run(args.inspect, args.arms)
