"""Compare external spans, unsupported walls and second passes against OrcaSlicer 2.5.4."""
import argparse
import json
import math
from pathlib import Path
import subprocess
import tempfile

from compare_reference import parse
from reference_suite import reference
from surface_benchmark import direction
from wall_benchmark import filament, metrics


def check(case, rust, ref, expected):
    count = 20 if "Bridge" in expected else 10
    if len(rust) != count or len(ref) != count:
        raise ValueError(f"{case}: expected {count} layers")
    for role in ("Bridge", "Overhang wall", "Internal Bridge"):
        wanted = expected.get(role, [])
        for data in (rust, ref):
            found = [i+1 for i, layer in enumerate(data) if role in layer.roles]
            if found != wanted:
                raise ValueError(f"{case}: {role} on {found}, expected {wanted}")
    for i, (a, b) in enumerate(zip(rust, ref), 1):
        if abs(a.z-b.z) > 1e-5:
            raise ValueError(f"{case}: layer {i} Z mismatch")
        if any(len(a.bridge_feeds[r]) != 1 or len(b.bridge_feeds[r]) != 1 or
               abs(next(iter(a.bridge_feeds[r]))-next(iter(b.bridge_feeds[r]))) > .01
               for r in a.bridge_feeds):
            raise ValueError(f"{case} layer {i}: feed {a.bridge_feeds} vs {b.bridge_feeds}")
        for role in expected:
            if role not in a.roles:
                continue
            if role != "Overhang wall":
                if abs(math.sin(direction(a, role)-direction(b, role))) > 0.001:
                    raise ValueError(f"{case}: layer {i} direction mismatch")
            left = (*metrics([a], role), filament([a], role))
            right = (*metrics([b], role), filament([b], role))
            for metric, x, y in zip(("width", "path length", "filament"), left, right):
                if abs(x-y) > 0.01*y:
                    raise ValueError(f"{case}: layer {i} {role} {metric} {x} vs {y}")


def loops(layer):
    # These fixtures have two continuous loops. Translate to the start
    # before computing signed area so a seam gap cannot change the sign.
    result = []
    end = origin = None
    filled = False
    for (a, b), (role, _, length, _) in zip(layer.segments, layer.beads):
        if role not in ("Outer wall", "Inner wall", "Overhang wall"):
            filled = True
            continue
        if a != end:
            result.append([role, filled, 0, 0])
            origin = a
        end = b
        result[-1][2] += ((a[0]-origin[0])*(b[1]-origin[1]) -
                          (b[0]-origin[0])*(a[1]-origin[1]))
        result[-1][3] += length
    return [(role, after, area > 0, length) for role, after, area, length in result]


def wall_order(orca, inspect):
    runs = 0
    for name in ("shelf", "lip", "cube"):
        fixture = Path("fixtures", name+".stl").resolve()
        for changes in [{}, {"unsupported_wall_last": 1}, {"overhang_reverse": 1},
                        {"overhang_reverse": 1, "overhang_reverse_threshold": "0%",
                         "overhang_reverse_internal_only": 1}]:
            options = {"wall_loops": 2, "wall_sequence": "outer wall/inner wall"} | changes
            with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
                directory = Path(tmp).resolve()
                ref = reference(orca, fixture, "arachne", directory, overrides=options)
                path = directory/"order.json"
                path.write_text(json.dumps(options))
                out = subprocess.run([inspect, fixture, "--profile", path],
                                     check=True, capture_output=True, text=True)
                rust = parse(out.stdout, False)
            for i in [8, 9]:
                a, b = loops(rust[i]), loops(ref[i])
                if len(a) != 2 or len(b) != 2 or any(
                        u[:3] != v[:3] or abs(u[3]-v[3]) > .01 for u, v in zip(a, b)):
                    raise ValueError(f"{name} {changes} layer {i+1}: {a} vs {b}")
            runs += 1
    print(f"Wall order and direction: {runs} cases")


def run(orca, inspect):
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        result = subprocess.run([orca, "--help"], cwd=tmp, capture_output=True, text=True)
    if "OrcaSlicer-2.5.4" not in result.stdout + result.stderr:
        raise ValueError("Expected OrcaSlicer v2.5.4")
    profile = json.loads(Path("examples/bridges.json").read_text())
    sparse = {"sparse_infill_density": "20%", "sparse_infill_pattern": "rectilinear"}
    print("case  bridge XY(mm)  bridge E(mm)  overhang E(mm)  [Rust/Orca]")
    for case, name, changes in [
        ("span", "arch-0", {}),
        ("rotated", "arch-30", {}),
        ("vertical", "arch-90", {}),
        ("ledge", "cantilever", {}),
        ("double_wall", "arch-0", {"wall_loops": 2}),
        ("regular_wall", "arch-0", {"detect_overhang_wall": 0}),
        ("thick", "arch-0", {"thick_bridges": 1}),
        ("thin", "arch-0", {"bridge_line_width": 0.32}),
        ("inherit", "arch-0", {"internal_solid_infill_line_width": 0.5, "bridge_line_width": 0}),
        ("round_thin", "arch-0", {"thick_bridges": 1, "bridge_line_width": 0.32}),
        ("light", "arch-0", {"bridge_flow": 0.8}),
        ("heavy", "arch-0", {"bridge_flow": 1.1}),
        ("open", "arch-0", {"bridge_density": "85%"}),
        ("dense", "arch-0", {"bridge_density": "110%"}),
        ("absolute", "arch-0", {"bridge_angle": 90}),
        ("relative", "arch-0", {"bridge_angle": 45, "relative_bridge_angle": 1}),
        ("extra", "arch-0", {"enable_extra_bridge_layer": "apply_to_all", "bridge_angle": 30}),
        ("profile", "arch-0", profile),
        ("sparse", "arch-0", sparse),
        ("internal", "cube", sparse | {"enable_extra_bridge_layer": "internal_bridge_only"}),
        ("crossed", "cube", sparse | {"enable_extra_bridge_layer": "apply_to_all",
                                      "internal_bridge_angle": 30}),
    ]:
        changes = {"filament_max_volumetric_speed": 2} | changes
        fixture = Path("fixtures", name+".stl").resolve()
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            directory = Path(tmp).resolve()
            ref = reference(orca, fixture, "arachne", directory, overrides=changes)
            path = directory/"bridge.json"
            path.write_text(json.dumps(changes))
            out = subprocess.run([inspect, fixture, "--profile", path],
                                 check=True, capture_output=True, text=True)
            rust = parse(out.stdout, False)
        if name == "cube":
            role = "Internal Bridge"
            expected = {role: [8, 9]}
        else:
            role = "Bridge"
            expected = {role: [11, 12] if case in ("profile", "extra") else [11]}
            if case != "regular_wall":
                expected["Overhang wall"] = [11]
            if case == "sparse":
                expected["Internal Bridge"] = [18]
        check(case, rust, ref, expected)
        values = [(metrics(layers, role)[1], filament(layers, role), filament(layers, "Overhang wall"))
                  for layers in (rust, ref)]
        print(case, *[f"{a:.4f}/{b:.4f}" for a, b in zip(*values)])

    wall_order(orca, inspect)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("orca", type=Path)
    cli.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = cli.parse_args()
    run(args.orca.resolve(), args.inspect)
