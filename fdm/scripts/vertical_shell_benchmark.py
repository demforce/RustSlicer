"""Measure the transition from sparse infill to a sloping shell in exported G-code."""
import argparse
import json
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from compare_reference import parse
from reference_suite import pair
from solid_layer_benchmark import measure

MODES = ("ensure_all", "ensure_moderate", "ensure_critical_only", "none")


def cases(models):
    names = (["ridge", "lip", "rim", "step", "terrace", "shelf", "stair", "slope",
              "arch-0", "post", "recess", "round-recess"] if models else
             [f"shell-{side}-{i}" for side in ("top", "bottom") for i in range(1, 11)])
    for name in names:
        for mode in MODES:
            yield name, mode


def ends(job):
    # The left outer wall is stationary. Measure the right end of each
    # horizontal sparse row relative to that wall, independent of placement.
    result = {}
    for i in range(5, 16, 2):
        layer = job[i-1]
        x = layer.bounds()[0] - .2
        row = sorted((a[1], max(a[0], b[0])-x)
                     for (a, b), (role, _, length, _) in zip(layer.segments, layer.beads, strict=True)
                     if role == "Sparse infill" and length > 3 and abs(a[1]-b[1]) < .001)
        if not row:
            raise ValueError(f"No sparse rows on layer {i}")
        result[i] = [val for _, val in row]
    return result


def compare(jobs, models):
    if len(jobs[0]) != len(jobs[1]) or any(abs(x.z-y.z) > .0001 for x, y in zip(*jobs)):
        raise ValueError("Different layer planes")
    a, b = map(measure, jobs)
    error = 100*sum(abs(a[k]-b[k]) for k in a.keys() | b.keys())/b.total()
    mismatch = sorted(a.keys() ^ b.keys())
    distances = []
    if not models:
        x, y = map(ends, jobs)
        for i in x:
            if len(x[i]) != len(y[i]):
                raise ValueError(f"Different sparse row count at {i}")
            distances.extend(abs(u-v) for u, v in zip(x[i], y[i]))
    return error, mismatch, distances


def run(args):
    orca = args.orca.resolve()
    check_version(orca)
    base = json.loads(Path("examples/vertical_shells.json").read_text())
    times, errors, distances = [], [], []
    passed = roles = central = matched = 0
    print("model mode fill_L1% max_row_error_mm Rust_ms/Orca_ms roles_different")
    for name, mode in cases(args.models):
        settings = base | dict(ensure_vertical_shell_thickness=mode)
        text, elapsed = pair(orca, args.inspect.resolve(), name, settings, args.repeats)
        jobs = parse(text[0], False), parse(text[1], True)
        error, missing, offsets = compare(jobs, args.models)
        deviation = max(offsets, default=0.)
        row_error = f"{deviation:.5f}" if offsets else "-"
        print(f"{name} {mode} {error:.4f} {row_error} {elapsed[0]:.2f}/{elapsed[1]:.2f} {missing or 'ok'}")
        errors.append(error)
        times.append(elapsed)
        distances.extend(offsets)
        roles += not missing
        middle = not any(5 <= i <= 15 for i, _ in missing)
        central += middle
        matched += middle and deviation <= .001
        passed += not missing and deviation <= .001 and error <= 1
    n = len(times)
    r, o = map(median, zip(*times))
    print(f"roles={roles}/{n} roles_5_15={central}/{n} passed={passed}/{n} "
          f"median_L1={median(errors):.4f}% max_L1={max(errors):.4f}% median_ms={r:.2f}/{o:.2f}")
    if distances:
        print(f"rows_within_0.001_mm={sum(d <= .001 for d in distances)}/{len(distances)} "
              f"max_mm={max(distances):.5f} middle_with_rows={matched}/{n}")
    if args.strict and passed != n:
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--models", action="store_true")
    parser.add_argument("--strict", action="store_true")
    run(parser.parse_args())
