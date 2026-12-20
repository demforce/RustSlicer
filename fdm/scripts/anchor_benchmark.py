"""Measure the opening between anchored internal bridges across sparse densities."""
import argparse
import json
from pathlib import Path

from bridge_support_benchmark import check_version
from conical_benchmark import center, slice_pair
from internal_bridge_benchmark import BRIDGE, SOLID, SPARSE, filament, layers


END_TOLERANCE = .001


def cases():
    for name, mode in (("terrace", "disabled"), ("terrace", "nofilter"),
                       ("step", "limited"), ("step", "nofilter"),
                       ("ridge", "nofilter"), ("rim", "nofilter"), ("lip", "nofilter")):
        for angle in (0, 90):
            for density in (10, 15, 20, 21, 25, 30, 40):
                yield name, mode, angle, density


def opening(job, index, axis):
    # The central pair of bridge lines is half a pitch from the origin.
    # Measure each side separately. An uninterrupted line has no opening.
    c = center(job)
    layer = job[index]
    ends = [[], []]
    for (a, b), bead in zip(layer.segments, layer.beads):
        if bead[0] != BRIDGE or abs(a[1-axis] - b[1-axis]) > .001:
            continue
        if abs(a[1-axis] - c[1-axis]) > .45:
            continue
        lo, hi = sorted((a[axis] - c[axis], b[axis] - c[axis]))
        if lo < 0 < hi:
            return 0., 0.
        ends[int(lo > 0)].append(min(abs(lo), abs(hi)))
    if not all(ends):
        raise ValueError(f"Missing central bridge at Z={layer.z}")
    return tuple(map(min, ends))


def run(orca, inspect):
    check_version(orca)
    profile = json.loads(Path("examples/internal_bridges.json").read_text())
    total = matched = aligned = accurate = 0
    failed = []
    print("case mode angle density half_gap_mm [Rust/Orca] max_end_error_mm max_filament_error")
    for name, mode, angle, density in cases():
        options = profile | dict(dont_filter_internal_bridges=mode, infill_direction=angle,
                                 sparse_infill_density=f"{density}%")
        jobs = slice_pair(orca, inspect, name, "arachne", options)[:2]
        rust, ref = jobs
        if not ref or len(rust) != len(ref) or any(abs(a.z-b.z) > .00001 for a, b in zip(rust, ref)):
            raise ValueError(f"{name}: different layers or Z")
        total += 1
        roles = (BRIDGE, SOLID, SPARSE)
        same = all(layers(rust, r) == layers(ref, r) for r in roles)
        matched += same
        index = 10 if name == "lip" else 7
        axis = (index + angle//90) % 2
        spans = [opening(job, index, axis) for job in jobs]
        delta = max(abs(a-b) for a, b in zip(*spans))
        aligned += delta <= END_TOLERANCE
        error = max(abs(filament(rust, r)/filament(ref, r)-1) for r in roles)
        accurate += same and delta <= END_TOLERANCE and error <= .10
        print(name, mode, angle, density, "/".join(f"{sum(s)/2:.4f}" for s in spans),
              f"{delta:.4f}", f"{error:.2%}", "" if same else "different_layers")
        if not same or delta > END_TOLERANCE or error > .10:
            failed.append(f"{name}_{mode}_{angle}_{density}")
    print(f"{aligned}/{total} bridge ends, {matched}/{total} layers by role, "
          f"{accurate}/{total} including filament")
    if failed:
        raise ValueError(f"Outside tolerances: {', '.join(failed)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect.resolve())
