"""Measure automatic/overridden bridge directions on open and enclosed undersides."""
import argparse
import csv
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time

from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import arch, save, tube
from reference_suite import reference
from surface_benchmark import direction
from wall_benchmark import filament, metrics


def sample(shape, angle):
    sn, cs = math.sin(math.radians(angle)), math.cos(math.radians(angle))

    def transform(x, y, z):
        if shape == "pocket":
            # Turn a blind elliptical bore upside down around X.
            x, y, z = x-20, 20-y, 4-z
        else:
            x, y = x-34, y-34
            if x > 0:
                x, shift = {"lip": (2, 0), "skew": (10, 4), "reverse": (12, -3)}[shape]
                y += shift
        return 40+x*cs-y*sn, 40+x*sn+y*cs, z

    faces = tube(5, 2, bottom=2, height=4) if shape == "pocket" else arch(0, cantilever=True)
    return [[transform(*p) for p in face] for face in faces]


def measure(layers):
    if len(layers) != 20 or [i for i, l in enumerate(layers) if "Bridge" in l.roles] != [10]:
        raise ValueError("Expected one bridge layer at 2.2 mm")
    layer = layers[10]
    if abs(layer.z - 2.2) > 1e-5:
        raise ValueError(f"Incorrect bridge height {layer.z}")
    return (math.degrees(direction(layer, "Bridge")) % 180,
            metrics([layer], "Bridge")[1], filament([layer], "Bridge"))


def cases():
    for mode in ("arachne", "classic"):
        for shape in ("skew", "reverse", "lip", "pocket"):
            for angle in (0, 17, 47, 90, 150):
                controls = [("auto", {})]
                if angle == 17:
                    controls.extend([("absolute", dict(bridge_angle=37)),
                                     ("relative", dict(bridge_angle=25, relative_bridge_angle=1))])
                for name, changes in controls:
                    cfg = dict(wall_loops=1, top_shell_layers=3, bottom_shell_layers=3,
                               sparse_infill_density="100%", resolution=.001,
                               detect_overhang_wall=1, seam_gap="0%") | changes
                    yield shape, angle, mode, name, cfg


def compare(args, directory, shape, angle, mode, control, cfg):
    fixture = directory/"bridge.stl"
    save(fixture, sample(shape, angle))
    profile = directory/"profile.json"
    profile.write_text(json.dumps(cfg | dict(wall_generator=mode)))
    engines = {"rust": args.inspect}
    if args.baseline:
        engines["previous"] = args.baseline
    times = {key: [] for key in ["orca", *engines]}
    codes = {}
    output = directory/"simulation.gcode"
    for trial in range(args.repeats):
        (directory/"plate_1.gcode").unlink(missing_ok=True)
        ref = measure(reference(args.orca.resolve(), fixture, mode, directory,
                                timings=times["orca"], overrides=cfg))
        # Alternate the Rust binaries so the same version doesn't always run first.
        for label in (reversed(engines) if trial % 2 else engines):
            with output.open("wb") as stream:
                start = time.perf_counter()
                subprocess.run([engines[label], fixture, "--profile", profile], check=True,
                               stdout=stream, stderr=subprocess.PIPE)
                times[label].append((time.perf_counter()-start)*1000)
            code = output.read_text()
            if label in codes and codes[label] != code:
                raise ValueError(f"Unstable {label} export")
            codes[label] = code
    row = dict(shape=shape, degrees=angle, mode=mode, control=control, orca_angle=round(ref[0], 5),
               orca_path_mm=round(ref[1], 4), orca_filament_mm=round(ref[2], 5))
    for label, values in times.items():
        row[label+"_cli_ms"] = round(median(values), 3)
    for label, code in codes.items():
        a, path, consumed = measure(parse(code, False))
        row[label+"_angle"] = round(a, 5)
        row[label+"_error_deg"] = round(abs(math.remainder(a-ref[0], 180)), 5)
        row[label+"_path_mm"] = round(path, 4)
        row[label+"_filament_mm"] = round(consumed, 5)
    return row


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--strict", action="store_true",
                        help="Require angle within 0.1 degrees, path and filament within 1%%")
    parser.add_argument("--csv", type=Path)
    parser.add_argument("--repeats", type=int, default=1, help="CLI runs per model and engine")
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    check_version(args.orca.resolve())
    results = []
    failures = 0
    for case in cases():
        with tempfile.TemporaryDirectory(dir="fixtures") as folder:
            row = compare(args, Path(folder).resolve(), *case)
            results.append(row)
            if row["rust_error_deg"] > .1 or any(
                    abs(row["rust_"+metric]/row["orca_"+metric]-1) > .01
                    for metric in ("path_mm", "filament_mm")):
                failures += 1
                print(row, flush=True)
    if args.csv:
        with args.csv.open("w", newline="") as stream:
            out = csv.DictWriter(stream, fieldnames=results[0])
            out.writeheader()
            out.writerows(results)
    for label in (["previous"] if args.baseline else []) + ["rust"]:
        errors = [r[label+"_error_deg"] for r in results]
        ok = sum(e <= .1 for e in errors)
        print(label, "within 0.1 degrees", ok, "/", len(errors), "worst", max(errors))
        for metric in ("path_mm", "filament_mm"):
            err = [abs(r[label+"_"+metric]/r["orca_"+metric]-1) for r in results]
            print(label, metric, "within 1%", sum(e <= .01 for e in err), "worst", f"{max(err):.2%}")
    for label in ["orca", "rust"] + (["previous"] if args.baseline else []):
        print(label, "median CLI ms", round(median(r[label+"_cli_ms"] for r in results), 3))
    if args.strict and failures:
        raise ValueError(f"Bridge angle, path or filament mismatch in {failures} cases")
