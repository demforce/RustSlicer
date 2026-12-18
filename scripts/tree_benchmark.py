"""Measure automatic tree supports with the official OrcaSlicer v2.5.4 CLI."""
import argparse
import json
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

from compare_reference import parse
from reference_suite import reference
from support_benchmark import BASE, CONTACT, extent
from wall_benchmark import filament, metrics


def compare(name, rust, ref, checked):
    if len(rust) != len(ref) or not rust:
        raise ValueError(f"{name}: different layer counts")
    for a, b in zip(rust, ref):
        if abs(a.z-b.z) > .00001:
            raise ValueError(f"{name}: inconsistent Z {a.z}/{b.z}")
    output = [name]
    for role in (BASE, CONTACT):
        a, b = [filament(layers, role) for layers in (rust, ref)]
        output.append(f"{a:.3f}/{b:.3f}")
        layers = [[i for i, layer in enumerate(data) if role in layer.roles] for data in (rust, ref)]
        output.append(f"{len(layers[0])}/{len(layers[1])}")
        if checked:
            if layers[0] != layers[1] or abs(a-b) > .10*b:
                raise ValueError(f"{name}: {role} layers or total E differ: {output}")
            for i in layers[0]:
                if abs(metrics([rust[i]], role)[0]-metrics([ref[i]], role)[0]) > .001:
                    raise ValueError(f"{name}: {role} width mismatch at {i+1}")
                if role == CONTACT:
                    diff = max(abs(x-y) for x, y in zip(extent(rust[i], role), extent(ref[i], role)))
                    if diff > .5:
                        raise ValueError(f"{name}: roof envelope differs by {diff} mm")
    return output + ["checked" if checked else "diagnostic"]


def run(orca, inspect):
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        result = subprocess.run([orca, "--help"], cwd=tmp, capture_output=True, text=True)
    if "OrcaSlicer-2.5.4" not in result.stdout + result.stderr:
        raise ValueError("Expected OrcaSlicer v2.5.4")
    profile = json.loads(Path("examples/trees.json").read_text())
    checks = [
        ("default", "arch-0", {}),
        ("organic", "tall-arch", profile),
        ("ledge", "tall-ledge", {}),
        ("one_wall", "tall-arch", {"tree_support_wall_count": 1}),
        ("plate_only", "tall-arch", {"support_on_build_plate_only": 1}),
        ("larger_gap", "arch-0", {"support_top_z_distance": .4, "support_interface_top_layers": 2}),
        ("short_span", "arch-0", {"max_bridge_length": 15}),
        ("slim", "tall-arch", {"support_style": "tree_slim"}),
        ("strong", "tall-arch", {"support_style": "tree_strong"}),
        ("hybrid", "tall-arch", {"support_style": "tree_hybrid"}),
        ("slim_ledge", "tall-ledge", {"support_style": "tree_slim"}),
        ("vertical", "arch-90", {}),
        ("manual_brim", "arch-0", {"tree_support_auto_brim": 0, "tree_support_brim_width": 1}),
    ]
    diagnostics = [
        ("hybrid_shelf", "shelf", {"support_style": "tree_hybrid"}),
        ("window", "window", {"support_interface_bottom_layers": 2}),
        ("window_plate", "window", {"support_on_build_plate_only": 1}),
        ("rotated", "arch-30", {}),
        ("no_roof", "tall-arch", {"support_interface_top_layers": 0}),
        ("two_walls", "tall-arch", {"tree_support_wall_count": 2}),
        ("thicker", "tall-arch", {"tree_support_branch_diameter_organic": 3}),
        ("steep", "tall-arch", {"tree_support_branch_angle_organic": 20}),
        ("preferred", "tall-arch", {"tree_support_angle_slow": 15}),
        ("sparse_tips", "tall-arch", {"tree_support_top_rate": "15%"}),
    ]
    print("case  branch E(mm) layers  interface E(mm) layers  [Rust/Orca]")
    for case, name, changes in checks + diagnostics:
        options = {"enable_support": 1, "support_type": "tree(auto)"} | changes
        fixture = Path("fixtures", name+".stl").resolve()
        rust_times, orca_times = [], []
        previous = None
        for _ in range(3 if case == "organic" else 1):
            with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
                directory = Path(tmp).resolve()
                ref = reference(orca, fixture, "arachne", directory, timings=orca_times,
                                overrides=options | {"independent_support_layer_height": 0})
                path = directory/"support.json"
                path.write_text(json.dumps(options))
                start = time.perf_counter()
                out = subprocess.run([inspect, fixture, "--profile", path],
                                     check=True, capture_output=True, text=True)
                rust_times.append(1000*(time.perf_counter()-start))
                if previous is not None and previous != out.stdout:
                    raise ValueError(f"{case}: inconsistent Rust output")
                previous = out.stdout
                rust = parse(out.stdout, False)
                output = compare(case, rust, ref, (case, name, changes) in checks)
        print(*output)
        if len(orca_times) > 1:
            print(f"median CLI ms {statistics.median(rust_times):.2f}/{statistics.median(orca_times):.2f}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect)
