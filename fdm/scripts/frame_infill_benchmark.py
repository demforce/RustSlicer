"""Measure sparse strokes and turns around a square Arachne bore."""
import argparse
from dataclasses import dataclass
import json
from pathlib import Path
from statistics import median
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from compare_reference import VOIDS, crosses, parse
from conical_benchmark import center, deviation
from frame_wipe_benchmark import matches, measure
from infill_benchmark import chains, compare, sparse
from reference_suite import pair


@dataclass(frozen=True)
class Geometry:
    aligned: int
    same_count: int
    deviation: float
    width: float
    length: float
    extrusion: float

    @property
    def matches(self):
        return (self.aligned == self.same_count == 10 and self.width <= .001
                and max(self.length, self.extrusion) <= .005)


def geometry(code, reference):
    """Compare sparse paths around a centered 4 mm square bore."""
    layers = parse(code, False)
    n, w, xy, e, _, _ = compare(layers, reference, False, None)
    if n != 10 or len(layers) != n:
        raise ValueError("Expected sparse paths on all 10 layers")
    first, second = center(layers), center(reference)
    dev = same = aligned = 0
    for i, (a, b) in enumerate(zip(layers, reference, strict=True), 1):
        if abs(a.z - .2*i) > .00001:
            raise ValueError("Unexpected Z")
        u, v = sparse(a, first), sparse(b, second)
        if any(crosses(p, q, VOIDS["hole"][0]) for p, q in u + v):
            raise ValueError("Sparse stroke through the bore")
        error = max(deviation(u, v), deviation(v, u))
        dev = max(dev, error)
        aligned += error <= .001
        same += chains(a) == chains(b)
    return Geometry(aligned, same, dev, w, xy, e)


def errors(code, reference, expected_wipes):
    g = geometry(code, reference)
    wipe = matches(measure(code, False), expected_wipes)
    ok = g.matches and wipe
    return ok, (f"{g.same_count} {g.deviation:.6f} {g.width:.6f} {g.length:.4%} "
                f"{g.extrusion:.4%} {int(wipe)} {int(ok)}")


def run(args):
    check_version(args.orca.resolve())
    profile = json.loads(Path("examples/frame_wipe.json").read_text())
    print("pattern density winding | layer_counts_of_10 point_mm width_mm XY E wipe pass "
          "| CLI_ms_Rust/Orca" + (" | previous_same_metrics" if args.baseline else ""))
    count = passed = previous = 0
    times, other = [], []
    for pattern in ("rectilinear", "alignedrectilinear"):
        for density in range(10, 31, 1 if args.sweep else 5):
            for winding in ("ccw", "cw"):
                config = profile | dict(sparse_infill_pattern=pattern, wall_direction=winding,
                                        sparse_infill_density=f"{density}%")
                (code, ref), (t, u) = pair(args.orca.resolve(), args.inspect.resolve(),
                                           "hole", config, args.repeats)
                layers, wipes = parse(ref, True), measure(ref, True)
                ok, row = errors(code, layers, wipes)
                count += 1
                passed += ok
                times.append(t)
                other.append(u)
                prior = ""
                if args.baseline:
                    with tempfile.TemporaryDirectory() as d:
                        path = Path(d)/"profile.json"
                        path.write_text(json.dumps(config))
                        old = subprocess.run([args.baseline, "fixtures/hole.stl", "--profile", path],
                                             check=True, capture_output=True, text=True).stdout
                    before, details = errors(old, layers, wipes)
                    previous += before
                    prior = "| " + details
                print(pattern, density, winding, "|", row, "|", f"{t:.2f}/{u:.2f}", prior, flush=True)
    print(f"pass={passed}/{count} median_ms={median(times):.2f}/{median(other):.2f}"
          + (f" baseline_pass={previous}/{count}" if args.baseline else ""))
    if args.strict and passed != count:
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--sweep", action="store_true", help="Every integer density from 10 to 30%")
    parser.add_argument("--strict", action="store_true")
    run(parser.parse_args())
