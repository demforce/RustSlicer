"""Measure Arachne transitions between one, two, three and four beads across uniform ribs."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import loft, save
from flow_benchmark import commands
from reference_suite import reference


def widths(layer):
    # Intersect a transverse line at the rib midpoint with every extruded segment.
    x = sum(layer.bounds()[::2]) * .5
    return sorted((role, width) for ((a, _), (b, _)), (role, width, _, _) in
                  zip(layer.segments, layer.beads, strict=True) if min(a, b) <= x < max(a, b))


def run(orca, inspect):
    profile = Path("examples/flow.json")
    settings = json.loads(profile.read_text()) | dict(slow_down_for_layer_cooling=0)
    print("rib_mm beads_R/O max_width_delta_mm PA_exact")
    matched = exact = count = 0
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        folder = Path(tmp).resolve()
        fixture = folder/"bar.stl"
        for i in sorted(set(range(65, 185, 5)) | set(range(110, 117))):
            half = i*.005
            outline = [(10, 15-half), (25, 15-half), (25, 15+half), (10, 15+half)]
            save(fixture, loft([[(x, y, z) for x, y in outline] for z in [0, 2]], (17, 15)))
            ref = reference(orca, fixture, "arachne", folder, overrides=settings, raw=True)
            rust = subprocess.run([inspect, fixture, "--profile", profile], check=True,
                                  capture_output=True, text=True).stdout
            a, b = [list(map(widths, parse(t, j))) for j, t in enumerate((rust, ref))]
            if len(a) != 10 or len(b) != 10 or not all(a+b):
                raise ValueError(f"Missing layers or crossings at {i/100} mm")
            errors = [abs(w-v) if r == s else float("inf") for u, t in zip(a, b)
                      for (r, w), (s, v) in zip(u, t)]
            delta = max(errors) if all(len(u) == len(t) for u, t in zip(a, b)) else float("inf")
            same = list(commands(rust, False)) == list(commands(ref, True))
            print(f"{i/100:.2f} {len(a[1])}/{len(b[1])} {delta:.6f} {int(same)}", flush=True)
            matched += delta <= .001
            exact += same
            count += 1
    print(f"same_count_roles_and_widths_within_0.001_mm {matched}/{count}")
    print(f"same_PA_commands_by_role_and_layer {exact}/{count}")
    if matched != count or exact != count:
        raise ValueError("Rib comparison outside tolerance")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = parser.parse_args()
    check_version(args.orca.resolve())
    run(args.orca.resolve(), args.inspect.resolve())
