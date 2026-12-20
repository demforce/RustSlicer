"""Compare scarf Z, speed, E and length against the OrcaSlicer v2.5.4 CLI."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

from compare_reference import parse
from reference_suite import reference
from wall_benchmark import filament, metrics


def run(orca, inspect):
    template = json.loads(Path("examples/scarf.json").read_text())
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        help_text = subprocess.run([orca, "--help"], cwd=tmp, capture_output=True, text=True)
    if "OrcaSlicer-2.5.4" not in help_text.stdout + help_text.stderr:
        raise ValueError("Expected OrcaSlicer v2.5.4")
    print("case  length(mm)  filament(mm)   [Rust/Orca]")
    for case, name, changes in [
        ("partial", "cube", {}),
        ("full", "cube", {"seam_slope_entire_loop": "1"}),
        ("corners", "cube", {"seam_slope_conditional": "1"}),
        ("smooth", "cylinder", {"seam_slope_conditional": "1"}),
        ("contour", "hole", {"seam_slope_type": "external"}),
        ("both", "hole", {"seam_slope_type": "all"}),
        ("small", "cube", {"small_perimeter_threshold": 6, "small_perimeter_speed": "70%"}),
        ("flow", "cube", {"scarf_joint_flow_ratio": 0.9, "seam_slope_start_height": 0.06,
                          "scarf_joint_speed": 15, "seam_slope_steps": 12}),
    ]:
        fixture = Path("fixtures", name+".stl").resolve()
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            directory = Path(tmp).resolve()
            opts = {**template, **changes}
            ref = reference(orca, fixture, "arachne", directory, overrides=opts)
            profile = directory/"scarf.json"
            profile.write_text(json.dumps(opts))
            out = subprocess.run([inspect, fixture, "--profile", profile], check=True,
                                 capture_output=True, text=True)
            rust = parse(out.stdout, False)
            if len(rust) != 10 or len(ref) != 10:
                raise ValueError(f"{case}: expected 10 layers")
            role = "Outer wall"
            for i, (a, b) in enumerate(zip(rust, ref)):
                if abs(a.z-b.z) > 1e-5:
                    raise ValueError(f"{case}: layer Z mismatch")
                expected = i > 0 and case != "corners"
                for layer in (a, b):
                    ramp = any(z1 > z0 for z0, z1, *_ in layer.wall_motion)
                    if ramp != expected:
                        raise ValueError(f"{case}: unexpected ramp on layer {i+1}")
                for r, o in zip((*metrics([a], role), filament([a], role)),
                                (*metrics([b], role), filament([b], role))):
                    if abs(r-o) > .01*o:
                        raise ValueError(f"{case}: {r} vs {o} on layer {i+1}")
                if name == "cube" and i:
                    # Independent G-code precision for Z0, Z1, F, XY length and delta E.
                    if len(a.wall_motion) != len(b.wall_motion):
                        raise ValueError(f"{case}: wall move count mismatch")
                    for u, v in zip(a.wall_motion, b.wall_motion):
                        if any(abs(x-y) > tol for x, y, tol in
                               zip(u, v, (.00051, .00051, .01, .0011, .000011))):
                            raise ValueError(f"{case}: {u} vs {v} on layer {i+1}")
            print(f"{case} {metrics(rust, role)[1]:.3f}/{metrics(ref, role)[1]:.3f} "
                  f"{filament(rust, role):.5f}/{filament(ref, role):.5f}")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("orca", type=Path)
    cli.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = cli.parse_args()
    run(args.orca.resolve(), args.inspect)
