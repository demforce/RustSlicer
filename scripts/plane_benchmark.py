"""Compare Hilbert, Archimedean and octagram toolpaths with OrcaSlicer 2.5.4."""
import argparse
import json
import math
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from conical_benchmark import center, distance, slice_pair
from infill_benchmark import check_voids
from wall_benchmark import filament, metrics

PATTERNS = ("hilbertcurve", "archimedeanchords", "octagramspiral")
ROLES = {"sparse_infill": "Sparse infill", "top_surface": "Top surface",
         "bottom_surface": "Bottom surface", "internal_solid_infill": "Internal solid infill"}


def cases(mode):
    base = json.loads(Path("examples/anchors.json").read_text())
    for pattern in PATTERNS:
        for key, role in ROLES.items():
            settings = base | {key + "_pattern": pattern, "resolution": .001,
                               "infill_direction": 30, "solid_infill_direction": 30,
                               "infill_anchor_max": 0}
            if mode == "timings":
                if key in ("top_surface", "sparse_infill"):
                    yield pattern, "process", role, settings
            elif mode == "shapes":
                for name in ("hole", "nested", "cylinder", "bracket", "terrace", "process"):
                    yield f"{pattern}_{name}", name, role, settings
            elif mode == "centers":
                if key in ("top_surface", "bottom_surface"):
                    for name in ("islands", "arch-0", "terrace"):
                        for scope in ("each_surface", "each_model", "each_assembly"):
                            yield f"{pattern}_{name}_{scope}", name, role, settings | dict(
                                center_of_surface_pattern=scope)
            elif mode == "anchors":
                if key == "sparse_infill":
                    for n in (1, 2, 3):
                        for angle in (0, 30, 45):
                            for limit in (0, 20):
                                yield f"{pattern}_{n}_{angle}_{limit}", "cube", role, settings | dict(
                                    fill_multiline=n, infill_direction=angle, infill_anchor_max=limit,
                                    sparse_infill_smooth_factor="75%")
            else:
                for angle in (0, 30, 45, 90):
                    yield f"{pattern}_{angle}", "cube", role, settings | dict(
                        infill_direction=angle, solid_infill_direction=angle)
                if key in ("top_surface", "bottom_surface") and pattern != PATTERNS[0]:
                    for order in ("inward", "outward"):
                        yield f"{pattern}_{order}", "cube", role, settings | {key+"_fill_order": order}
                if pattern == PATTERNS[1] and key == "top_surface":
                    yield f"{pattern}_calibration", "cube", role, settings | dict(
                        calib_flowrate_topinfill_special_order=1)


def paths(layer, origin, role):
    def offset(p):
        return p[0] - origin[0], p[1] - origin[1]
    return [(offset(a), offset(b)) for (a, b), bead in zip(layer.segments, layer.beads, strict=True)
            if bead[0] == role]


def close_to(left, right, tolerance=.02):
    # Index short chords to avoid all-pairs scans on dense spirals.
    cells = {}
    for a, b in right:
        for x in range(math.floor(min(a[0], b[0])-tolerance), math.floor(max(a[0], b[0])+tolerance)+1):
            for y in range(math.floor(min(a[1], b[1])-tolerance), math.floor(max(a[1], b[1])+tolerance)+1):
                cells.setdefault((x, y), []).append((a, b))
    for p, q in left:
        for point in (p, q, ((p[0]+q[0])/2, (p[1]+q[1])/2)):
            edges = cells.get(tuple(map(math.floor, point)), ())
            if not any(distance(point, a, b) <= tolerance for a, b in edges):
                return False
    return True


def center_last(segments):
    # The calibration spiral must print continuously from the center to
    # the edge after all the shorter fragments, in both G-code files.
    i = next((i for i, (p, _) in enumerate(segments) if math.hypot(*p) <= .002), None)
    return (i is not None and i > 0 and
            all(math.dist(a[1], b[0]) <= .002 for a, b in zip(segments[i:], segments[i+1:])))


def compare(rust, ref, role, label, geometry):
    width = xy = e = 0.
    aligned = True
    seen = False
    a, b = center(rust), center(ref)
    for x, y in zip(rust, ref, strict=True):
        if abs(x.z-y.z) > .00001:
            raise ValueError("different layer heights")
        er, eo = filament([x], role), filament([y], role)
        if not (er or eo):
            continue
        if not (er and eo):
            raise ValueError(f"{role} missing at Z={x.z}")
        seen = True
        wr, dr = metrics([x], role)
        wo, do = metrics([y], role)
        width = max(width, abs(wr-wo))
        xy = max(xy, abs(dr/do-1))
        e = max(e, abs(er/eo-1))
        if geometry:
            left, right = paths(x, a, role), paths(y, b, role)
            aligned &= close_to(left, right) and close_to(right, left)
            if label.endswith("calibration"):
                aligned &= center_last(left) and center_last(right)
            if label.endswith(("inward", "outward")):
                aligned &= all(math.dist(left[i][i], right[i][i]) <= .02 for i in (0, -1))
    if not seen:
        raise ValueError("no paths")
    return width, xy, e, aligned


def bridge_angles(layers):
    for i, layer in enumerate(layers, 1):
        spans = paths(layer, (0, 0), "Internal Bridge")
        if spans:
            a, b = max(spans, key=lambda span: math.dist(*span))
            yield i, math.degrees(math.atan2(b[1]-a[1], b[0]-a[0])) % 180


def run(orca, inspect, mode, strict):
    passed = matched = count = 0
    bridges = []
    timed = mode == "timings"
    geometry = mode in ("cube", "anchors", "centers")
    print("case role E_mm [Rust/Orca]", "median_ms" if timed else "max_width_mm max_XY max_E geometry")
    for label, name, role, options in cases(mode):
        rust, ref, times, timings = slice_pair(orca, inspect, name, "arachne", options,
                                                repeats=5 if timed else 1)
        if name == "terrace" and role == "Sparse infill":
            left, right = dict(bridge_angles(rust)), dict(bridge_angles(ref))
            if not right or left.keys() != right.keys():
                raise ValueError(f"{label}: different internal bridge layers")
            bridges.extend((label, i, left[i], right[i]) for i in right)
        count += 1
        pair = f"{filament(rust, role):.5f}/{filament(ref, role):.5f}"
        if timed:
            print(label, role, pair, f"{median(times):.3f}/{median(timings):.3f}", flush=True)
            continue
        try:
            w, xy, e, aligned = compare(rust, ref, role, label, geometry)
        except ValueError as error:
            print(label, role, pair, "outside", error, flush=True)
            continue
        ok = w <= .001 and max(xy, e) <= .02
        passed += ok
        matched += aligned
        print(label, role, pair, f"{w:.5f}", f"{xy:.3%}", f"{e:.3%}",
              ("yes" if aligned else "no") if geometry else "-", "ok" if ok else "outside", flush=True)
    if not timed:
        print(f"{passed}/{count} within 2% XY and E, 0.001 mm width on every layer")
        if geometry:
            print(f"{matched}/{count} within 0.02 mm including stitches and forced endpoints")
        for label, i, a, b in bridges:
            print(label, "bridge layer", i, f"{a:.2f}/{b:.2f} degrees")
        if any(abs(math.remainder(a-b, 180)) > .1 for _, _, a, b in bridges):
            raise ValueError("Bridge direction differs by over 0.1 degrees")
        if strict and min(passed, matched) != count:
            raise ValueError("Plane paths outside tolerance")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--strict", action="store_true")
    group = parser.add_mutually_exclusive_group()
    for mode in ("anchors", "centers", "shapes", "timings", "voids"):
        group.add_argument("--"+mode, dest="mode", action="store_const", const=mode)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    if args.mode == "voids":
        for grouped in (False, True):
            check_voids(args.inspect.resolve(), grouped, grouped, PATTERNS)
    else:
        run(args.orca.resolve(), args.inspect.resolve(), args.mode or "cube", args.strict)
