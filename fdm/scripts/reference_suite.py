"""Run from the repository root after fixtures.py and cargo build --release --examples."""
import argparse
import os
from pathlib import Path
from statistics import median
import subprocess
import json
import tempfile
import time

from compare_reference import compare, parse


def reference(executable, fixture, mode, directory, pattern=None, timings=None, overrides=None, include_adhesion=False, *, raw=False):
    cmd = [executable, "--slice", "0", "--export-statistics", "--outputdir", directory,
           "--layer-height=0.2", "--initial-layer-print-height=0.2", "--line-width=0.4",
           "--initial-layer-line-width=0.4", "--inner-wall-line-width=0.4",
           "--outer-wall-line-width=0.4", f"--wall-loops={2 if pattern else 1}", f"--wall-generator={mode}",
           "--detect-thin-wall=0", f"--sparse-infill-density={20 if pattern else 100}%",
           "--infill-direction=0", "--solid-infill-direction=0", "--top-shell-layers=3",
           "--bottom-shell-layers=3", "--use-relative-e-distances=0",
           "--resolution=0.001", "--enable-arc-fitting=0", "--skirt-loops=0", "--elefant-foot-compensation=0", fixture]
    if pattern:
        cmd.insert(-1, f"--sparse-infill-pattern={pattern}")
    for key, value in (overrides or {}).items():
        flag = "--" + key.replace("_", "-") + "="
        cmd = [arg for arg in cmd if not str(arg).startswith(flag)]
        cmd.insert(-1, flag + str(value))
    start = time.perf_counter()
    result = subprocess.run(cmd, cwd=directory, text=True, capture_output=True)
    if timings is not None:
        timings.append((time.perf_counter()-start)*1000)
    if mode == "classic" and fixture.stem == "thin-wall":
        if not result.returncode or "empty first layer" not in result.stdout + result.stderr:
            raise ValueError("Unexpected Classic thin-wall result")
        return None
    if result.returncode:
        raise ValueError(result.stdout + result.stderr)
    text = (directory / "plate_1.gcode").read_text()
    return text if raw else parse(text, True, include_adhesion)


def pair(orca, inspect, name, settings, repeats, *, reference_only=None):
    times, reference_times = [], []
    fixture = Path("fixtures", name+".stl").resolve()
    cli = settings | (reference_only or {})
    if cli.get("use_relative_e_distances"):
        cli["layer_change_gcode"] = "G92 E0"
    mode = settings.get("wall_generator", "arachne")
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        folder = Path(tmp).resolve()
        profile = folder/"profile.json"
        profile.write_text(json.dumps(settings))
        previous = None
        for _ in range(repeats):
            other = reference(orca, fixture, mode, folder, timings=reference_times, overrides=cli, raw=True)
            start = time.perf_counter()
            ours = subprocess.run([inspect, fixture, "--profile", profile], check=True,
                                  capture_output=True, text=True).stdout
            times.append(1000*(time.perf_counter()-start))
            if previous and previous != ours:
                raise ValueError("Unstable Rust export")
            previous = ours
    return (ours, other), (median(times), median(reference_times))


def run(orca):
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        help_text = subprocess.run([orca, "--help"], cwd=tmp, capture_output=True, text=True)
    if "OrcaSlicer-2.5.4" not in help_text.stdout + help_text.stderr:
        raise ValueError("Expected OrcaSlicer v2.5.4")
    for name in ("cube", "hole", "cylinder", "bracket", "islands", "nested", "slope",
                 "detailed", "dense", "thin-wall"):
        fixture = Path("fixtures", name + ".stl").resolve()
        result = subprocess.run(["target/release/examples/inspect", fixture, "--wall-generator=classic"],
                                capture_output=True, text=True)
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            classic = reference(orca, fixture, "classic", Path(tmp).resolve())
        if name == "dense":
            serial = subprocess.check_output(result.args, text=True, stderr=subprocess.PIPE,
                                             env=dict(os.environ, RAYON_NUM_THREADS="1"))
            if serial != result.stdout:
                raise ValueError("Non-deterministic output")
        if name == "thin-wall":
            if result.stdout or not result.returncode or "troppo sottile" not in result.stderr:
                raise ValueError("Expected Rust thin-wall diagnostic and no G-code")
            with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
                arachne = reference(orca, fixture, "arachne", Path(tmp).resolve())
            if len(arachne) != 10:
                raise ValueError("Unexpected Arachne layer count")
            print("thin-wall: Rust and Classic rejected, Arachne produced 10 layers")
        else:
            result.check_returncode()
            compare(parse(result.stdout, False), classic, name)

    fixture = Path("fixtures/process.stl").resolve()
    for pattern in ("grid", "rectilinear"):
        rust = subprocess.run(["target/release/examples/inspect", fixture, "--wall-generator=classic", "--walls", "2",
                               "--density", "20", "--pattern", pattern],
                              check=True, capture_output=True, text=True)
        layers = parse(rust.stdout, False)
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            classic = reference(orca, fixture, "classic", Path(tmp).resolve(), pattern)
        compare(layers, classic, pattern)
        for data in (layers, classic):
            for i, layer in enumerate(data):
                if ("Inner wall" not in layer.roles or
                        ("Sparse infill" in layer.roles) != (3 <= i < 17)):
                    raise ValueError(f"{pattern}: unexpected roles at layer {i+1}: {layer.roles}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    run(parser.parse_args().orca.resolve())
