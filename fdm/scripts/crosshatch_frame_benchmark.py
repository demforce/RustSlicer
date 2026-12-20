"""Cross Hatch clipping, path order, and wipe phases around a square bore."""
import argparse
from dataclasses import dataclass
import json
from pathlib import Path
from statistics import median
import tempfile

from bridge_support_benchmark import check_version
from compare_reference import parse
from corner_benchmark import export
from fixtures import write
from frame_infill_benchmark import geometry
from frame_wipe_benchmark import matches, measure
from sparse_route_benchmark import routes, same


@dataclass
class Totals:
    passed: int = 0
    wipes: int = 0
    aligned: int = 0
    ordered: int = 0

    def compare(self, code, reference, expected, paths):
        g = geometry(code, reference)
        actual = measure(code, False)
        if actual.crossings or expected.crossings:
            raise ValueError("Travel or wipe through the bore")
        ours, _ = routes(code, False, True)
        ordered = sum(same(a, b) for a, b in zip(ours, paths, strict=True))
        wipe = matches(actual, expected)
        passed = g.matches and wipe and ordered == 10
        self.aligned += g.aligned
        self.ordered += ordered
        self.wipes += wipe
        self.passed += passed
        return (f"{g.aligned} {ordered} {g.deviation:.6f} {g.width:.6f} {g.length:.5%} "
                f"{g.extrusion:.5%} {int(wipe)} {int(passed)}")

    def summary(self, count):
        return (f"pass={self.passed}/{count} geometry_layers={self.aligned}/{10*count} "
                f"ordered_layers={self.ordered}/{10*count} wipes={self.wipes}/{count}")


def run(args):
    check_version(args.orca.resolve())
    profile = json.loads(Path("examples/frame_wipe.json").read_text())
    densities = range(10, 31)
    if args.extended:
        spans = (1.65, 1.75, 1.85, 1.95, 2.45, 2.55, 2.95, 3.05,
                 3.75, 3.95, 4.05, 4.2, 4.25, 4.5, 4.75, 5.)
        densities = (15, 19, 20, 22, 25, 27, 30)
    elif args.spans:
        spans = (1.7, 1.8, 1.9, 2.1, 2.2, 2.5, 2.8, 3., 3.5, 4.)
    else:
        spans = (args.span,)
    print("frame_mm density_pct | aligned ordered max_sample_mm max_width_mm max_XY_error "
          "max_E_error wipe pass | CLI_ms_Rust/Orca"
          + (" | previous_same_metrics" if args.baseline else ""))
    current, previous = Totals(), Totals()
    rust_times, orca_times = [], []
    with tempfile.TemporaryDirectory(dir="fixtures") as folder:
        root = Path(folder).resolve()
        fixture = root / "frame.stl"
        for span in spans:
            write(fixture, 10-span, 14+span, (10, 14), height=2)
            for density in densities:
                settings = profile | dict(sparse_infill_density=f"{density}%")
                ref, t = export(args.orca.resolve(), fixture, root, settings, args.repeats, True)
                rust, u = export(args.inspect, fixture, root, settings, args.repeats, False)
                rust_times.append(u)
                orca_times.append(t)
                reference = parse(ref, True), measure(ref, True), routes(ref, True, True)[0]
                row = current.compare(rust, *reference)
                prior = ""
                if args.baseline:
                    old, _ = export(args.baseline, fixture, root, settings, 1, False)
                    prior = "| " + previous.compare(old, *reference)
                print(f"{span}", density, "|", row, "|", f"{u:.2f}/{t:.2f}", prior, flush=True)
    count = len(rust_times)
    if args.baseline:
        print("baseline", previous.summary(count))
    print("current", current.summary(count),
          f"median_ms={median(rust_times):.2f}/{median(orca_times):.2f}")
    if args.strict and current.passed != count:
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--repeats", type=int, default=1)
    sizes = parser.add_mutually_exclusive_group()
    sizes.add_argument("--span", type=float, default=2., help="Single frame thickness in mm")
    sizes.add_argument("--extended", action="store_true", help="16 further sizes at seven densities")
    sizes.add_argument("--spans", action="store_true", help="Ten additional frame thicknesses")
    parser.add_argument("--strict", action="store_true")
    args = parser.parse_args()
    if args.repeats < 1 or not 0 < args.span < 10:
        parser.error("Use positive repeats and a thickness between 0 and 10 mm")
    run(args)
