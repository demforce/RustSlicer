"""Check which Arachne ribs survive on each layer against OrcaSlicer v2.5.4."""
import argparse
import json
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time

from compare_reference import parse
from reference_suite import reference


def ribs(layer):
    # The control block occupies the left 8 mm. Identify each short
    # extrusion by its distance from that block, independently of order.
    left = min(p[0] for edge in layer.segments for p in edge)
    bottom = min(p[1] for edge in layer.segments for p in edge)
    records = []
    for (a, b), (role, width, length, e) in zip(layer.segments, layer.beads, strict=True):
        if max(a[0], b[0])-left < 9:
            continue
        if role != "Outer wall" or abs(a[1]-b[1]) > .001:
            raise ValueError(f"Unexpected rib at {layer.z}: {role} {a} {b}")
        records.append((a[1]-bottom, min(a[0], b[0])-left, width, length, e))
    return sorted(records)


def run(orca, inspect):
    fixture = Path("fixtures/short-ribs.stl").resolve()
    print("factor first interior last total_mm filament_mm (Rust/Orca)")
    times, ref_times = [], []
    for factor in (0, .5, 1, 2, 4, 8, 12, 16, 25):
        options = dict(min_length_factor=factor, top_shell_layers=0, bottom_shell_layers=0,
                       wall_loops=1, sparse_infill_density="0%", brim_type="no_brim",
                       retraction_length=0, wipe=0, resolution=.001, use_relative_e_distances=0)
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            directory = Path(tmp).resolve()
            ref = reference(orca, fixture, "arachne", directory, overrides=options, timings=ref_times)
            profile = directory/"short.json"
            profile.write_text(json.dumps(options))
            start = time.perf_counter()
            code = subprocess.check_output([inspect, fixture, "--profile", profile],
                                           stderr=subprocess.PIPE, text=True)
            times.append((time.perf_counter() - start) * 1000)
            rust = parse(code, False)
        if len(rust) != 10 or len(ref) != 10:
            raise ValueError("Expected ten layers")
        if any(abs(x.z - y.z) > .00001 for x, y in zip(rust, ref)):
            raise ValueError(f"{factor}: layer heights")
        results = [[ribs(layer) for layer in layers] for layers in (rust, ref)]
        for i, (ours, theirs) in enumerate(zip(*results)):
            if (i in (0, 9) and len(ours) != 9) or len(ours) != len(theirs):
                raise ValueError(f"{factor} layer {i}: rib count {len(ours)}/{len(theirs)}")
            for x, y in zip(ours, theirs):
                if any(abs(a-b) > tol for a, b, tol in zip(x, y, [.002, .002, .001, .002, .000021])):
                    raise ValueError(f"{factor} layer {i}: rib {x}/{y}")
        print(factor, *(f"{len(results[0][i])}/{len(results[1][i])}" for i in [0, 1, 9]),
              *("/".join(f"{sum(r[k] for layer in layers for r in layer):.5f}" for layers in results)
                for k in (3, 4)), flush=True)
    print(f"median_cli_ms {median(times):.2f}/{median(ref_times):.2f}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect.resolve())
