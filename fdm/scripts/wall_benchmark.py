"""Offline v2.5.4 wall comparison. CLI timings include startup and file I/O."""
import argparse
import json
import math
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

from compare_reference import parse
from reference_suite import reference


def metrics(data, role):
    beads = [(w, d) for layer in data for r, w, d, _ in layer.beads if r == role]
    if not beads or any(w is None or not 0 < w < 2 for w, _ in beads):
        raise ValueError(f"Missing or invalid {role} widths")
    total = sum(d for _, d in beads)
    return sum(w*d for w, d in beads)/total, total


def filament(data, role):
    return sum(e for layer in data for r, _, _, e in layer.beads if r == role)


def seam(layer):
    x, y, u, v = layer.bounds()
    a, b = layer.walls[0]
    return a-(x+u)/2, b-(y+v)/2


def check(name, mode, rust, orca):
    if len(rust) != 10 or len(orca) != 10:
        raise ValueError("Expected 10 layers")
    role = "Gap infill" if mode == "classic" and name == "slot" else "Outer wall"
    for i, (a, b) in enumerate(zip(rust, orca)):
        if abs(a.z-b.z) > 1e-5:
            raise ValueError("Layer height mismatch")
        if name == "profile":
            for layer in (a, b):
                if ("Inner wall" in layer.roles) != (0 < i < 9):
                    raise ValueError(f"{mode}: unexpected wall count on layer {i+1}")
            if 0 < i < 9:
                for actual, expected, tolerance in zip(metrics([a], "Inner wall"),
                                                       metrics([b], "Inner wall"), (.002, .02)):
                    if abs(actual - expected) > tolerance:
                        raise ValueError(f"{mode}: inner wall {actual} vs {expected}")
        if name in ("thin-wall", "rib", "medium", "split", "slot", "cube", "hole", "bracket", "profile"):
            x, y, u, v = a.bounds()
            p, q, s, t = b.bounds()
            if max(abs((u-x)-(s-p)), abs((v-y)-(t-q))) > .011:
                raise ValueError(f"{name}: wall bounds {a.bounds()} vs {b.bounds()}")
        for actual, expected in zip(metrics([a], role), metrics([b], role)):
            if abs(actual - expected) > .025 * expected:
                raise ValueError(f"{name}: {actual} vs {expected}")
        actual, expected = filament([a], role), filament([b], role)
        if abs(actual - expected) > .025 * expected:
            raise ValueError(f"{name}: filament {actual} vs {expected}")
        if name in ("cube", "bracket") and math.dist(seam(a), seam(b)) > .2:
            raise ValueError(f"{name}: seam {seam(a)} vs {seam(b)}")
        if name in ("transition", "taper") and len({w for r, w, _, _ in a.beads if r == role}) < 3:
            raise ValueError(f"{name}: expected variable widths")
        if name == "fin" and a.bounds()[2] < 25.7:
            raise ValueError("Detached or missing fin")
    return [(*metrics(layers, role), filament(layers, role)) for layers in (rust, orca)]


def run(orca, repeats):
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        help_text = subprocess.run([orca, "--help"], cwd=tmp, capture_output=True, text=True)
    if "OrcaSlicer-2.5.4" not in help_text.stdout + help_text.stderr:
        raise ValueError("Expected OrcaSlicer v2.5.4")
    print("case  generator  width(mm)  length(mm)  filament(mm)  CLI(ms)   [Rust/Orca]")
    for name in ("cube", "bracket", "thin-wall", "rib", "medium", "split", "taper", "fin", "transition", "slot", "hole", "profile"):
        profile = Path("examples/walls.json") if name == "profile" else None
        fixture = Path("fixtures", "cube.stl" if profile else name+".stl").resolve()
        flags = ["--profile", profile] if profile else []
        overrides = json.loads(profile.read_text()) if profile else {}
        overrides.pop("wall_generator", None)
        for mode in (["arachne", "classic"] if name == "slot" or profile else ["arachne"]):
            rt, ot = [], []
            for _ in range(repeats):
                with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
                    directory = Path(tmp).resolve()
                    ref = reference(orca, fixture, mode, directory, timings=ot, overrides=overrides)
                    output = directory/"rust.gcode"
                    start = time.perf_counter()
                    with output.open("w") as stream:
                        subprocess.run(["target/release/examples/inspect", fixture, *flags,
                                        "--wall-generator", mode], check=True,
                                       stdout=stream, stderr=subprocess.PIPE)
                    rt.append((time.perf_counter()-start)*1000)
                    rust = parse(output.read_text(), False)
                    (rw, rd, re), (ow, od, oe) = check(name, mode, rust, ref)
            print(f"{name} {mode} {rw:.4f}/{ow:.4f} {rd:.2f}/{od:.2f} "
                  f"{re:.4f}/{oe:.4f} {statistics.median(rt):.2f}/{statistics.median(ot):.2f}", flush=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("orca", type=Path)
    cli.add_argument("--repeats", type=int, default=3)
    args = cli.parse_args()
    if args.repeats < 1:
        cli.error("--repeats must be positive")
    run(args.orca.resolve(), args.repeats)
