"""Measure sparse infill clipping against the unsimplified Arachne bore."""
import argparse
import json
from pathlib import Path
from statistics import median
import tempfile

from bridge_support_benchmark import check_version
from compare_reference import parse
from corner_benchmark import export
from fixtures import write
from frame_infill_benchmark import geometry


def measure(text, reference):
    g = geometry(text, reference)
    return g.matches, g.aligned, (f"{g.aligned} {g.same_count} {g.deviation:.6f} {g.width:.6f} "
                                  f"{g.length:.5%} {g.extrusion:.5%} {int(g.matches)}")


def run(args):
    check_version(args.orca.resolve())
    profile = json.loads(Path("examples/frame_wipe.json").read_text())
    # Shift all three families with Z. Keep wall clipping independent of
    # long anchors, retractions, and detours. Short stitches remain enabled.
    profile.update(sparse_infill_pattern="cubic", sparse_infill_density="28%",
                   infill_anchor_max=0, retraction_length=0, wipe=0, reduce_crossing_wall=0)
    if args.transitions:
        key = "wall_transition_angle"
        angles = range(1, 60)
        spans = (2., 3.5)
    else:
        key = "infill_direction"
        angles = (0, 17, 45)
        spans = (1.7, 1.8, 1.9, 2., 2.1, 2.2, 2.3, 2.4, 2.5, 2.6, 2.8, 3., 3.5, 4.)
    print(f"frame_mm {key} | matching_geometry_layers same_count_layers max_sample_mm "
          "max_width_mm max_XY_error max_E_error pass | CLI_ms_Rust/Orca"
          + (" | previous_same_metrics" if args.baseline else ""))
    count = passed = same = old_passed = old_same = 0
    rust_times, orca_times = [], []
    with tempfile.TemporaryDirectory(dir="fixtures") as folder:
        root = Path(folder).resolve()
        fixture = root/"bore.stl"
        for angle in angles:
            config = profile | {key: angle}
            for span in spans:
                write(fixture, 10-span, 14+span, (10, 14), height=2)
                ref, t = export(args.orca.resolve(), fixture, root, config, args.repeats, True)
                rust, u = export(args.inspect, fixture, root, config, args.repeats, False)
                rust_times.append(u)
                orca_times.append(t)
                layers = parse(ref, True)
                ok, aligned, row = measure(rust, layers)
                passed += ok
                count += 1
                same += aligned
                prior = ""
                if args.baseline:
                    old, _ = export(args.baseline, fixture, root, config, 1, False)
                    before, matched, details = measure(old, layers)
                    old_passed += before
                    old_same += matched
                    prior = "| " + details
                print(f"{span:.1f}", angle, "|", row, "|", f"{u:.2f}/{t:.2f}", prior, flush=True)
    print(f"pass={passed}/{count} geometry_layers={same}/{10*count} "
          f"median_ms={median(rust_times):.2f}/{median(orca_times):.2f}"
          + (f" baseline_pass={old_passed}/{count} baseline_layers={old_same}/{10*count}"
             if args.baseline else ""))
    if args.strict and passed != count:
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--transitions", action="store_true",
                        help="Sweep wall_transition_angle from 1 to 59 degrees on two frames")
    parser.add_argument("--strict", action="store_true")
    run(parser.parse_args())
