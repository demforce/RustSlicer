"""Measure Classic aligned seams on twisted shells against OrcaSlicer 2.5.4."""
import argparse
import json
import math
from pathlib import Path
from statistics import median
import tempfile

from bridge_support_benchmark import check_version
from conical_benchmark import slice_pair
from fixtures import loft, save
from seam_benchmark import baseline_run, compare
from wall_benchmark import filament


def cases():
    for phase in range(0, 40, 2):
        yield 48, 6, .045, phase
    for radius in (5, 5.75, 6.1, 6.25, 6.5, 6.75, 7, 7.5, 8):
        yield 48, radius, .045, 0
    for sides in (36, 40, 42, 44, 46, 50, 52, 54, 56):
        yield sides, 6, .045, 0
    for twist in (-.05, -.045, -.03, .01, .025, .035, .04, .05, .055, .06):
        yield 48, 6, twist, 0


def column(sides, radius, twist, phase):
    rings = []
    for k in range(17):
        angles = [i*math.tau/sides + (k*twist + math.radians(phase)) for i in range(sides)]
        rings.append([(100+radius*math.cos(a), 100+radius*math.sin(a), k*.5) for a in angles])
    return loft(rings, (100, 100))


def run(args):
    opts = json.loads(Path("examples/seams.json").read_text()) | dict(
        wall_generator="classic", seam_position="aligned")
    columns = " previous_matches previous_max_mm previous_ms" if args.baseline else ""
    print("sides radius_mm twist_rad phase_deg matches max_mm step_R/O_mm max_E_pct ms_R/O" + columns)
    passed = total = matched = before = count = 0
    with tempfile.TemporaryDirectory(dir="fixtures") as folder:
        path = Path(folder).resolve()/"column.stl"
        name = str(path.relative_to(Path("fixtures").resolve()).with_suffix(""))
        for case in cases():
            save(path, column(*case))
            rust, ref, rt, ot = slice_pair(args.orca.resolve(), args.inspect, name, "classic",
                                           opts, args.repeats)
            errors, step = compare(rust, ref, False)
            if len(errors) != 40 or len(ref) != 40:
                raise ValueError(f"{case} expected one closed loop on each of 40 layers")
            e = max(abs(filament([r], "Outer wall") / filament([o], "Outer wall") - 1)
                    for r, o in zip(rust, ref, strict=True))
            extra = ""
            if args.baseline:
                previous, times = baseline_run(args.baseline, name, opts, args.repeats)
                old, _ = compare(previous, ref, False)
                hits = sum(x <= .025 for x in old)
                before += hits
                extra = f" {hits}/40 {max(old):.5f} {median(times):.2f}"
            current = sum(x <= .025 for x in errors)
            matched += current
            count += len(errors)
            passed += current == 40 and step[0] <= .25 and e <= .005
            total += 1
            print(*case, f"{current}/40 {max(errors):.5f} {step[0]:.4f}/{step[1]:.4f} "
                  f"{100*e:.4f} {median(rt):.2f}/{median(ot):.2f}{extra}", flush=True)
    suffix = f" previous={before}/{count}" if args.baseline else ""
    print(f"cases={passed}/{total} within_0.025_mm={matched}/{count}{suffix}")
    if args.strict and passed != total:
        raise SystemExit("Outside Classic seam tolerances")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--strict", action="store_true")
    options = parser.parse_args()
    if options.repeats < 1:
        parser.error("--repeats must be positive")
    check_version(options.orca.resolve())
    run(options)
