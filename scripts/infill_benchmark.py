"""Measure sparse infill paths, anchors and pattern height shifts against OrcaSlicer 2.5.4."""
import argparse
import json
import math
import subprocess
from statistics import median
from pathlib import Path

from bridge_support_benchmark import check_version
from compare_reference import VOIDS, crosses, parse
from conical_benchmark import center, deviation, slice_pair
from wall_benchmark import filament, metrics

ROLE = "Sparse infill"
PATTERNS = ("rectilinear", "alignedrectilinear", "grid", "triangles", "tri-hexagon",
            "cubic", "quartercubic")


def cases(shapes):
    profile = json.loads(Path("examples/anchors.json").read_text())
    for pattern in PATTERNS:
        base = profile | {"sparse_infill_pattern": pattern}
        if shapes:
            for name in ("nested", "bracket", "hole", "cylinder", "process", "terrace"):
                for angle in (0, 30):
                    yield f"{pattern}_{name}_{angle}", name, base | dict(infill_direction=angle)
            continue
        for anchor, limit in [("400%", 20), ("400%", 0), (0, 1), ("400%", 1),
                              (0, 20), (.3, 1), ("400%", 2), ("100%", "300%")]:
            yield f"{pattern}_{anchor}_{limit}", "cube", base | dict(
                infill_anchor=anchor, infill_anchor_max=limit)
        for label, change in [
            ("angle", dict(infill_direction=30)), ("dense", dict(sparse_infill_density="35%")),
            ("width", dict(sparse_infill_line_width=.45)),
            ("rotate", dict(sparse_infill_rotate_template="0,17,40")),
            ("combined", dict(infill_combination=1)),
            ("raft", dict(raft_layers=2, independent_support_layer_height=0)),
            ("height", dict(initial_layer_print_height=.125, layer_height=.125)),
        ]:
            yield f"{pattern}_{label}", "cube", base | dict(infill_anchor_max=0) | change


def sparse(layer, origin):
    def offset(p):
        return p[0] - origin[0], p[1] - origin[1]
    return [(offset(a), offset(b)) for (a, b), bead in zip(layer.segments, layer.beads, strict=True)
            if bead[0] == ROLE]


def rows(segments, pitch):
    # With perimeter anchoring disabled a short final stitch may still
    # run along a side of the square. Separate these from the raster.
    x, y = [max(abs(p[i]) for line in segments for p in line) for i in (0, 1)]
    def stitch(a, b):
        return math.dist(a, b) <= 2*pitch+.002 and any(
            abs(a[i]-b[i]) < .001 and abs(abs(a[i])-edge) < .001
            for i, edge in enumerate((x, y)))
    return [(a, b) for a, b in segments if not stitch(a, b)]


def compare(rust, ref, geometry, pitch):
    if len(rust) != len(ref):
        raise ValueError("different layer counts")
    origins = center(rust), center(ref)
    width = xy = extrusion = dev = raster = layers = 0
    for i, (a, b) in enumerate(zip(rust, ref), 1):
        if abs(a.z - b.z) > .00001:
            raise ValueError(f"Z mismatch on layer {i}")
        u, v = sparse(a, origins[0]), sparse(b, origins[1])
        if bool(u) != bool(v):
            raise ValueError(f"missing sparse path on layer {i}")
        if not v:
            continue
        layers += 1
        wa, da = metrics([a], ROLE)
        wb, db = metrics([b], ROLE)
        width = max(width, abs(wa-wb))
        xy = max(xy, abs(da/db-1))
        extrusion = max(extrusion, abs(filament([a], ROLE)/filament([b], ROLE)-1))
        if geometry:
            # Compare positions, independent of extrusion order or reversal.
            dev = max(dev, deviation(u, v), deviation(v, u))
            u, v = rows(u, pitch), rows(v, pitch)
            if not u or not v or len(u) != len(v):
                raise ValueError(f"different raster spans on layer {i}")
            raster = max(raster, deviation(u, v), deviation(v, u))
    if not layers:
        raise ValueError("no sparse paths in either G-code")
    return layers, width, xy, extrusion, raster, dev


def chains(layer):
    """Count spatially continuous sparse paths, independent of start position."""
    previous = None
    count = 0
    for (a, b), bead in zip(layer.segments, layer.beads, strict=True):
        if bead[0] != ROLE:
            previous = None
            continue
        if previous is None or math.dist(previous, a) > .001:
            count += 1
        previous = b
    return count


def run(orca, inspect, shapes=False, strict=False):
    count = passed = measured = matching = same_chains = 0
    print("case sparse_layers max_width_mm max_XY max_E max_row_mm max_point_mm",
          "chains_Rust/Orca max_layer_count_delta" if shapes else "")
    for label, name, options in cases(shapes):
        count += 1
        rust, ref, _, _ = slice_pair(orca, inspect, name, "arachne", options)
        geometry = options["infill_anchor_max"] == 0
        try:
            pitch = options.get("sparse_infill_line_width", .4) - options.get("layer_height", .2)*(1-math.pi/4)
            measured += geometry
            n, w, xy, e, raster, dev = compare(rust, ref, geometry, pitch)
            matching += geometry and dev <= .02
        except ValueError as error:
            print(label, error)
            continue
        ok = w <= .001 and max(xy, e) <= .02 and raster <= .02 and (not strict or dev <= .02)
        passed += ok
        extra = []
        if shapes:
            u, v = [list(map(chains, job)) for job in (rust, ref)]
            same_chains += u == v
            extra = [f"{sum(u)}/{sum(v)}", max(abs(x-y) for x, y in zip(u, v, strict=True))]
        print(label, n, f"{w:.5f}", f"{xy:.3%}", f"{e:.3%}",
              f"{raster:.5f}" if geometry else "-", f"{dev:.5f}" if geometry else "-", *extra, "ok" if ok else "outside", flush=True)
    if shapes:
        print(f"{same_chains}/{count} matching sparse path counts on every layer")
    if measured:
        print(f"{matching}/{measured} within 0.02 mm including short stitches")
    print(f"{passed}/{count} cases")
    if passed != count and not shapes:
        raise ValueError("Sparse infill outside tolerance")


def check_voids(inspect, multiline=False, smooth=False, patterns=None, extra=()):
    """Check Rust determinism and clearance from the voids of four reference models."""
    count = 0
    for name, voids in VOIDS.items():
        for pattern in patterns or (PATTERNS + ("concentric",) if multiline else PATTERNS):
            for density in (15, 35, 70, 95):
                for angle, limit in ((17, 0), (45, 1), (90, 20)):
                    cmd = [inspect, f"fixtures/{name}.stl", "--profile", "examples/anchors.json",
                           "--angle", str(angle), "--pattern", pattern, "--density", str(density),
                           "--infill-anchor-max", str(limit), *extra]
                    if multiline:
                        cmd += ["--fill-multiline", str({17: 2, 45: 3, 90: 10}[angle])]
                    if smooth:
                        cmd += ["--sparse-infill-smooth-factor", "100%"]
                    a, b = [subprocess.run(cmd, check=True, capture_output=True, text=True).stdout
                            for _ in range(2)]
                    if a != b:
                        raise ValueError(f"{cmd}: non-deterministic output")
                    layers = parse(a, False)
                    origin = center(layers)
                    for layer in layers:
                        for start, end in sparse(layer, origin):
                            if any(crosses(start, end, rect) for rect in voids):
                                raise ValueError(f"{cmd}: crossing at Z={layer.z}, {start} to {end}")
                    count += 1
    print(f"{count} deterministic cases without sparse paths crossing a void")


def time_cli(orca, inspect):
    """Include process startup and export, excluding G-code parsing."""
    print("case median_ms sparse_E_mm total_travel_mm [Rust/Orca]")
    jobs = [(label, name, options) for label, name, options in cases(True)
            if name in ("process", "nested") and options["infill_direction"] == 0]
    # A 200-layer annulus exercises contour reuse with fixed and changing rows.
    profile = json.loads(Path("examples/anchors.json").read_text())
    for pattern in ("grid", "triangles", "cubic"):
        jobs.append((pattern+"_long-tube_30", "long-tube",
                     profile | dict(sparse_infill_pattern=pattern, infill_direction=30)))
    for label, name, options in jobs:
        rust, ref, times, timings = slice_pair(orca, inspect, name, "arachne", options, repeats=5)
        print(label, f"{median(times):.3f}/{median(timings):.3f}",
              f"{filament(rust, ROLE):.4f}/{filament(ref, ROLE):.4f}",
              f"{sum(x.travel for x in rust):.3f}/{sum(x.travel for x in ref):.3f}", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--voids", action="store_true", help=check_voids.__doc__)
    mode.add_argument("--timings", action="store_true", help=time_cli.__doc__)
    mode.add_argument("--shapes", action="store_true", help="diagnose complex shapes and rotated fills")
    mode.add_argument("--strict", action="store_true", help="also require 0.02 mm on all short stitches with anchors off")
    args = parser.parse_args()
    check_version(args.orca.resolve())
    if args.voids:
        check_voids(args.inspect.resolve())
    elif args.timings:
        time_cli(args.orca.resolve(), args.inspect.resolve())
    else:
        run(args.orca.resolve(), args.inspect.resolve(), args.shapes, args.strict)
