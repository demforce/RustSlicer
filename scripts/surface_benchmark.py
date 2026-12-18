"""Check surface patterns on the cube against the OrcaSlicer v2.5.4 CLI."""
import argparse
import json
import math
from pathlib import Path
import subprocess
import tempfile

from compare_reference import parse
from reference_suite import reference
from wall_benchmark import filament, metrics


def direction(layer, role):
    # Compare the longest run, ignoring the sense of travel.
    _, start, end = max((length, a, b) for (a, b), (r, _, length, _) in
                        zip(layer.segments, layer.beads) if r == role)
    return math.atan2(end[1] - start[1], end[0] - start[0])


def check(name, rust, orca):
    if len(rust) != 10 or len(orca) != 10:
        raise ValueError(f"{name}: expected 10 layers")
    for i, (layer, ref) in enumerate(zip(rust, orca)):
        if abs(layer.z-ref.z) > 1e-5:
            raise ValueError(f"{name}: Z mismatch on layer {i+1}")
        if layer.roles != ref.roles:
            raise ValueError(f"{name}: layer {i+1} {layer.roles} vs {ref.roles}")
        for role in sorted(layer.roles):
            if role in ("Internal Bridge", "Sparse infill"):
                angle = direction(layer, role) - direction(ref, role)
                if abs(math.sin(angle)) > 0.001:
                    raise ValueError(f"{name}: {role} direction mismatch on layer {i+1}")
            a = (*metrics([layer], role), filament([layer], role))
            b = (*metrics([ref], role), filament([ref], role))
            for metric, actual, expected in zip(("width", "length", "filament"), a, b):
                if abs(actual-expected) > .01*expected:
                    raise ValueError(f"{name}: layer {i+1} {role} {metric} {actual} vs {expected}")


def compare_frame(orca):
    """Report the corner-path difference separately from the cube tests."""
    fixture = Path("fixtures/hole.stl").resolve()
    role = "Internal solid infill"
    print("frame  detect  internal width(mm)  length(mm)  E(mm) [Rust/Orca]")
    for mode in ("classic", "arachne"):
        previous = None
        for enabled in (0, 1):
            with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
                ref = reference(orca, fixture, mode, Path(tmp).resolve(),
                                overrides={"detect_narrow_internal_solid_infill": enabled})
                out = subprocess.run(["target/release/examples/inspect", fixture,
                                      f"--wall-generator={mode}",
                                      f"--detect-narrow-internal-solid-infill={enabled}"],
                                     check=True, capture_output=True, text=True)
                rust = parse(out.stdout, False)
            if len(rust) != 10 or len(ref) != 10:
                raise ValueError(f"{mode}: expected 10 frame layers")
            for i, (layer, other) in enumerate(zip(rust, ref)):
                if abs(layer.z-other.z) > 1e-5 or layer.roles != other.roles:
                    raise ValueError(f"{mode}: frame Z or role mismatch on layer {i+1}")
                if 0 < i < 9:
                    for part in (layer, other):
                        metrics([part], role)
            values = [(*metrics(d, role), filament(d, role)) for d in (rust, ref)]
            if previous is not None:
                for before, after in zip(previous, values):
                    if not (after[0] > before[0] and after[1] < before[1]):
                        raise ValueError(f"{mode}: expected shorter, wider paths on the frame")
            previous = values
            print(mode, enabled, *[f"{a:.4f}/{b:.4f}" for a, b in zip(*values)])


def run(orca):
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        result = subprocess.run([orca, "--help"], cwd=tmp, capture_output=True, text=True)
    if "OrcaSlicer-2.5.4" not in result.stdout + result.stderr:
        raise ValueError("Expected OrcaSlicer v2.5.4")
    fixture = Path("fixtures/cube.stl").resolve()
    mixed = json.loads(Path("examples/surfaces.json").read_text())
    print("case  bottom E(mm)  top E(mm)  bridge E(mm) [Rust/Orca]")
    for name, changes in [
        ("default", {}),
        ("mixed", mixed),
        ("aligned", mixed | {"sparse_infill_pattern": "alignedrectilinear"}),
        ("flat", mixed | {"thick_internal_bridges": "0"}),
        ("narrow", mixed | {"bridge_line_width": 0.32}),
        ("dense", mixed | {"internal_bridge_density": "110%"}),
        ("light", mixed | {"internal_bridge_flow": 0.8, "internal_bridge_density": "90%",
                          "internal_bridge_angle": 30}),
        ("relative", mixed | {"internal_bridge_angle": 30, "relative_bridge_angle": "1"}),
        ("hollow", mixed | {"sparse_infill_density": "0%"}),
        ("open", {"top_surface_density": "0%"}),
        ("rings", {"top_surface_pattern": "concentric", "bottom_surface_pattern": "concentric",
                   "top_surface_fill_order": "outward", "bottom_surface_fill_order": "inward"}),
        ("widths", {"top_surface_pattern": "monotonic", "bottom_surface_pattern": "monotonicline",
                    "top_surface_line_width": "125%", "initial_layer_line_width": 0.52}),
        ("no_overlap", {"top_bottom_infill_wall_overlap": "0%", "infill_wall_overlap": "0%"}),
        ("half", {"top_layer_direction": 0, "top_surface_density": "50%"}),
        ("angle", {"top_surface_pattern": "alignedrectilinear", "top_layer_direction": 30}),
        ("texture", {"top_layer_direction": 90, "bottom_layer_direction": 90,
                     "top_surface_density": "75%", "bottom_surface_density": "75%"}),
    ]:
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            directory = Path(tmp).resolve()
            ref = reference(orca, fixture, "arachne", directory, overrides=changes)
            profile = directory/"surfaces.json"
            profile.write_text(json.dumps(changes))
            out = subprocess.run(["target/release/examples/inspect", fixture, "--profile", profile],
                                 check=True, capture_output=True, text=True)
            rust = parse(out.stdout, False)
            check(name, rust, ref)
            print(name, *[f"{filament(rust, role):.4f}/{filament(ref, role):.4f}"
                          for role in ("Bottom surface", "Top surface", "Internal Bridge")])
            if name == "mixed":
                for role in ("Internal solid infill", "Sparse infill"):
                    print(f"layer 8 {role} E(mm): {filament([rust[7]], role):.4f}/"
                          f"{filament([ref[7]], role):.4f}")

    compare_frame(orca)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("orca", type=Path)
    run(cli.parse_args().orca.resolve())
