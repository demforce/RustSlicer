"""Directed slice contours, closing, resolution and G-code output against OrcaSlicer 2.5.4."""
import argparse
import json
from pathlib import Path
import statistics
import subprocess
import time
import tempfile

from compare_reference import parse
from reference_suite import reference
from polyhole_benchmark import radii
from wall_benchmark import filament, metrics

WALL = "Outer wall"


def paths(layer):
    # Compare each disconnected wall in its own bounding box, relative to
    # the fixture centre. This is independent of seam position and traversal.
    tracks = []
    for (a, b), (role, *_) in zip(layer.segments, layer.beads):
        if role != WALL:
            continue
        if not tracks or tracks[-1][-1] != a:
            tracks.append([a])
        tracks[-1].append(b)
    x, y, u, v = layer.bounds()
    bounds = []
    for track in tracks:
        xs, ys = zip(*track)
        bounds.append((min(xs)-(x+u)/2, min(ys)-(y+v)/2,
                       max(xs)-(x+u)/2, max(ys)-(y+v)/2))
    return sorted(bounds)


def outer_radii(layer):
    x, y, u, v = layer.bounds()
    points = layer.walls[:1] + layer.walls[1::2]
    return radii([(a-(x+u)/2, b-(y+v)/2) for a, b in points])


def compare(case, name, rust, orca):
    layers = 400 if name == "dense" else 10
    if len(rust) != layers or len(orca) != layers:
        raise ValueError(f"{case}: layer count")
    width = edge = xy = extrusion = radius = 0.
    for i, (a, b) in enumerate(zip(rust, orca)):
        left, right = paths(a), paths(b)
        if not left or len(left) != len(right):
            raise ValueError(f"{case}: walls at layer {i+1}: {left} vs {right}")
        for ours, expected in zip(left, right):
            edge = max(edge, *(abs(x-y) for x, y in zip(ours, expected)))
        # Orca's ;Z: is nominal and ignores z_offset. Compare the Z at
        # actual deposition, including any rounding by the writer.
        for layer in (a, b):
            if any(abs(z-b.wall_motion[0][1]) > .00001 for _, z, *_ in layer.wall_motion):
                raise ValueError(f"{case}: unexpected wall Z on layer {i+1}")
        if name in ("cylinder", "dense"):
            if len(a.wall_motion) != len(b.wall_motion) or len(left) != 1:
                raise ValueError(f"{case}: segments on layer {i+1}")
            radius = max(radius, *(abs(l-r) for l, r in zip(outer_radii(a), outer_radii(b))))
        w, d = metrics([a], WALL)
        v, e = metrics([b], WALL)
        width = max(width, abs(w-v))
        xy = max(xy, abs(d/e-1))
        extrusion = max(extrusion, abs(filament([a], WALL)/filament([b], WALL)-1))
    print(case, len(paths(rust[0])), len(rust[0].wall_motion),
          f"{filament(rust, WALL):.5f}/{filament(orca, WALL):.5f}",
          f"{edge:.5f} {radius:.5f} {width:.6f} {xy:.3%} {extrusion:.3%}", flush=True)
    if edge > .005 or radius > .025 or width > .001 or max(xy, extrusion) > .001:
        raise ValueError(f"{case}: wall tolerance")


def run(orca, inspect, repeats):
    cases = []
    for mode in ("regular", "even_odd", "close_holes"):
        for name in ("nested-solid", "nested", "hole", "overlap", "crack"):
            cases.append((f"{mode}_{name}", name, {"slicing_mode": mode}))
        for radius in (0, .02, .041):
            cases.append((f"{mode}_{radius}", "crack",
                          {"slicing_mode": mode, "slice_closing_radius": radius}))
    for res in (0, .001, .01, .05, .1, .2):
        cases.append((f"resolution_{res}", "cylinder", {"resolution": res}))
    profile = json.loads(Path("examples/slicing.json").read_text())
    cases.append(("profile", "crack", profile))
    for high in (0, 1):
        for relative in (0, 1):
            for offset in (-.02337, .01237):
                cases.append((f"precision_{high}_relative_{relative}_{offset}", "hole",
                              {"high_precision_gcode": high, "use_relative_e_distances": relative,
                               "gcode_comments": relative, "z_offset": offset}))
    for res in (.001, .01):
        cases.append((f"dense_{res}", "dense", {"resolution": res, "high_precision_gcode": 1}))
    print("case walls segments_first E_mm(Rust/Orca) max_edge_mm max_radius_mm max_width_mm max_XY max_E")
    for case, name, changes in cases:
        fixture = Path("fixtures", name+".stl").resolve()
        options = {"slicing_mode": "regular", "resolution": .001, "brim_type": "no_brim",
                   "use_relative_e_distances": 0, "high_precision_gcode": 0} | changes
        cli = {k: int(v) if isinstance(v, bool) else v for k, v in options.items()}
        if cli["use_relative_e_distances"]:
            cli["layer_change_gcode"] = "G92 E0"  # Required by the upstream CLI.
        rt, ot = [], []
        previous = None
        for _ in range(repeats if name == "dense" else 1):
            with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
                directory = Path(tmp).resolve()
                ref = reference(orca, fixture, "arachne", directory, timings=ot, overrides=cli)
                path = directory/"slicing.json"
                path.write_text(json.dumps(options))
                output = directory/"rust.gcode"
                start = time.perf_counter()
                with output.open("w") as stream:
                    subprocess.run([inspect, fixture, "--profile", path], stdout=stream,
                                   stderr=subprocess.PIPE, check=True)
                rt.append((time.perf_counter()-start)*1000)
                code = output.read_text()
                if previous is not None and previous != code:
                    raise ValueError(f"{case}: non-deterministic export")
                previous = code
        if ("\nM83" in code) != bool(cli["use_relative_e_distances"]):
            raise ValueError(f"{case}: E mode")
        if (" ; Outer wall" in code) != bool(cli.get("gcode_comments")):
            raise ValueError(f"{case}: comments")
        compare(case, name, parse(code, False), ref)
        if name == "dense":
            print(f"median CLI ms {statistics.median(rt):.2f}/{statistics.median(ot):.2f}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--repeats", type=int, default=3)
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    run(args.orca.resolve(), args.inspect.resolve(), args.repeats)
