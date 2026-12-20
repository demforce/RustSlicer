"""Compare object comments, cancellation commands and Klipper outlines."""
import argparse
import csv
import json
import math
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from reference_suite import reference

MARKERS = ("; printing object ", "; stop printing object ", "EXCLUDE_OBJECT_", "M486 ")
PROFILE = dict(use_relative_e_distances=0, gcode_label_objects=1, exclude_object=1, gcode_flavor="klipper")


def cases():
    for flavor in ("klipper", "marlin", "marlin2", "reprapfirmware", "repetier"):
        for comments, cancel in [(0, 0), (1, 0), (0, 1), (1, 1)]:
            yield f"{flavor}-{comments}-{cancel}", "cube", dict(
                gcode_flavor=flavor, gcode_label_objects=comments, exclude_object=cancel)
    for name in ("cylinder", "tube", "fluted"):
        for t in (0, .01, .1, .5, 1, 2):
            yield f"{name}-{t}", name, dict(exclude_object_tolerance=t)
    for name in ("hole", "islands", "bracket", "arch-30", "slope", "transition"):
        yield name, name, {}
    yield "raft", "cube", dict(raft_layers=3)
    yield "brim", "cube", dict(brim_type="outer_only", brim_width=4, skirt_loops=1)
    yield "skirt", "cube", dict(skirt_loops=2, skirt_height=3, skirt_type="perobject")
    yield "support", "arch-0", dict(enable_support=1, independent_support_layer_height=0)
    yield "shrink", "cube", dict(filament_shrink="95%")
    for relative in (0, 1):
        yield f"vase-{relative}", "cube", dict(spiral_mode=1, sparse_infill_density="0%",
                                            top_shell_layers=0, use_relative_e_distances=relative)
    yield "punctuation", "cube", {}
    for angle in (0, 30, -40, 90):
        yield f"project-{angle}", "bracket", {}


def parse(code):
    sequence, center, polygon = [], (), []
    for line in code.splitlines():
        if line.startswith((";LAYER_CHANGE", ";LAYER:")):
            sequence.append("layer")
        elif line.startswith("EXCLUDE_OBJECT_DEFINE "):
            label, rest = line.split(" CENTER=")
            xy, ring = rest.split(" POLYGON=")
            center = tuple(map(float, xy.split(",")))
            polygon = json.loads(ring)
            if polygon[-1] != polygon[0]:
                raise ValueError("Unclosed outline")
            sequence.append(label)
        elif line.startswith(MARKERS):
            sequence.append(line)
    return sequence, center, polygon


def translation(stl):
    # OrcaSlicer centers the STL bounding box at (100,100).
    lo, hi = [math.inf]*2, [-math.inf]*2
    for face in struct.iter_unpack("<12x9f2x", stl.read_bytes()[84:]):
        for i in range(2):
            lo[i] = min(lo[i], *face[i::3])
            hi[i] = max(hi[i], *face[i::3])
    return [f"--position-{axis}={100-(a+b)/2}" for axis, a, b in zip("xy", lo, hi)]


def compare(orca, inspect, folder, case, name, options, outlines):
    model = Path("fixtures", name+".stl").resolve()
    position = translation(model)
    if case == "punctuation":
        model = Path(shutil.copyfile(model, folder/"Wing (left)! #2.stl"))
    overrides = {}
    if case.startswith("project-"):
        archive = folder/"rotated.3mf"
        subprocess.run([inspect, model, "--export-3mf", archive, "--instance-rotation",
                        case.removeprefix("project-"), *position], check=True, capture_output=True)
        model, position = archive, []
        overrides = dict(arrange=0, orient=0)
    profile = PROFILE | options
    if profile["use_relative_e_distances"]:
        overrides["layer_change_gcode"] = "G92 E0"
    ref = reference(orca, model, "arachne", folder, overrides=profile | overrides, raw=True)

    def simulate(settings):
        path = folder/"options.json"
        path.write_text(json.dumps(settings))
        return subprocess.run([inspect, model, "--profile", path, *position],
                              capture_output=True, check=True, text=True).stdout

    code = simulate(profile)
    off = simulate(profile | dict(gcode_label_objects=0, exclude_object=0))
    unchanged = "".join(l for l in code.splitlines(True) if not l.startswith(MARKERS)) == off
    a, xy, ring = parse(code)
    b, uv, other = parse(ref)
    if ring and "exclude_object_tolerance" in profile:
        outlines.setdefault(name, []).append(dict(tolerance=profile["exclude_object_tolerance"],
                                                  rust=ring, orca=other))
    delta = (max([math.dist(xy, uv)] + [math.dist(p, q) for p, q in zip(ring, other)])
             if len(xy) == len(uv) and len(ring) == len(other) else math.inf)
    layers = code.count(";LAYER:")
    layers_ref = ref.count(";LAYER_CHANGE")
    passed = unchanged and a == b and delta <= .001 and layers == layers_ref
    return dict(case=case, model=name, flavor=profile["gcode_flavor"], rust_layers=layers,
                orca_layers=layers_ref, rust_markers=len(a)-layers, orca_markers=len(b)-layers_ref,
                identical_sequence=int(a == b), rust_vertices=max(0, len(ring)-1),
                orca_vertices=max(0, len(other)-1), max_xy_mm=round(delta, 7),
                unchanged=int(unchanged), passed=int(passed))


def run(args):
    orca, inspect = args.orca.resolve(), args.inspect.resolve()
    check_version(orca)
    rows, outlines = [], {}
    for case in cases():
        with tempfile.TemporaryDirectory(dir="fixtures") as d:
            row = compare(orca, inspect, Path(d).resolve(), *case, outlines)
        rows.append(row)
        if not row["passed"]:
            print(row)
    if args.outlines:
        args.outlines.write_text(json.dumps(outlines))
    if args.csv:
        with args.csv.open("w", newline="") as out:
            writer = csv.DictWriter(out, fieldnames=rows[0])
            writer.writeheader()
            writer.writerows(rows)
    passed = sum(r["passed"] for r in rows)
    print(f"{passed}/{len(rows)} matched. {sum(r['unchanged'] for r in rows)} unchanged Rust exports after removing labels.")
    if args.strict and passed != len(rows):
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--csv", type=Path)
    parser.add_argument("--outlines", type=Path)
    run(parser.parse_args())
