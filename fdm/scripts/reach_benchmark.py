"""Measure nozzle reach, XY offsets and spiral lifts against OrcaSlicer 2.5.4."""
import argparse
import csv
import json
import math
from pathlib import Path
import subprocess
import tempfile

from bed_benchmark import box
from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import square_faces
from label_benchmark import parse as labels
from orientation_benchmark import build
from reference_suite import reference


def cases():
    # Keep two islands fixed in the print frame, even when only one can be
    # reached. The two travel directions have different spiral centers.
    for name, area in [
            ("full", box(0, 0, 200, 200)), ("inset", box(90, 90, 110, 110)),
            ("left", box(0, 0, 102, 200)), ("right", box(98, 0, 200, 200)),
            ("front", box(0, 0, 200, 101)), ("back", box(0, 99, 200, 200)),
            ("outside", box(0, 0, 80, 80)),
            ("angled", ["0x0", "200x0", "200x3", "3x200", "0x200"])]:
        for i, offset in enumerate(("0x0", "5x-2", "-4x7")):
            yield "fixed", name, area, offset, [2, 1, 0][i], 0
    for name, area in [
            ("cube", box(10, 0, 180, 130)), ("bracket", box(5, 40, 100, 150)),
            ("islands", box(0, 0, 50, 50)), ("hole", box(100, 50, 200, 180))]:
        for offset in ("0x0", "3.25x-1.5", "-4x7"):
            yield "centered", name, area, offset, 100, 0
    # preferred_orientation is a desktop STL import setting. Use the
    # corresponding explicit rotation for the reference command line.
    for angle in (-127.5, -40, 30, 45, 90, 180):
        for model in ("cube", "bracket", "arch-0"):
            yield "import", model, box(0, 0, 200, 200), "3.25x-1.5", 100, angle

    for kind in ("normal", "tree"):
        for angle in (-127.5, -40, 30):
            yield kind, "bracket", box(0, 0, 200, 200), "3.25x-1.5", 100, angle


def moves(code, reference_code):
    marker = ";LAYER_CHANGE" if reference_code else ";LAYER:"
    layer = -1
    results = []
    for line in code.splitlines():
        if line.startswith(marker):
            layer += 1
        if layer < 0:
            continue
        words = line.partition(";")[0].split()
        if not words or words[0] not in ("G1", "G3"):
            continue
        fields = {v[0]: float(v[1:]) for v in words[1:] if v[0] in "XYZIJ"}
        if words[0] == "G3":
            results.append((layer, "spiral", *(fields[k] for k in "IJZ")))
        elif "X" in fields and "Y" in fields:
            results.append((layer, "xy", fields["X"], fields["Y"]))
    return results


def error(a, b):
    if len(a) != len(b):
        return math.inf
    return max(abs(v-w) for x, y in zip(a, b) for v, w in zip(x, y))


def measure(args, folder, mode, kind, name, area, offset, height, angle):
    opts = json.loads(Path("examples/seams.json").read_text())
    opts.update(printable_area="0x0,200x0,200x200,0x200", extruder_printable_area=",".join(area),
                extruder_offset=offset, extruder_printable_height=height, preferred_orientation=angle,
                use_relative_e_distances=0, high_precision_gcode=1)
    extra = {}
    if kind == "fixed":
        model = folder/"islands.3mf"
        build(model, square_faces(-9, -1)+square_faces(1, 9), 0)
        extra.update(arrange=0, orient=0)
        opts.update(retraction_length=.8, retract_when_changing_layer=1, z_hop=.4,
                    z_hop_types="Spiral Lift", travel_slope=3, wipe=0, seam_gap="10%",
                    enable_arc_fitting="enabled")
        rust_args = []
    else:
        model = Path("fixtures", name+".stl").resolve()
        rust_args = ["--center-on-bed"]
        if angle:
            if kind in ("normal", "tree"):
                opts.update(enable_support=1, support_type=kind+"(auto)")
            opts.update(exclude_object=1, gcode_flavor="klipper")
            rust_args = ["--arrange=1"]
            extra.update(rotate=angle, ensure_on_bed=1)
    ref = reference(args.orca.resolve(), model, mode, folder, overrides=opts | extra, raw=True)
    profile = folder/"profile.json"
    profile.write_text(json.dumps(opts | dict(wall_generator=mode)))
    result = subprocess.run([args.inspect, model, "--profile", profile, *rust_args],
                            text=True, capture_output=True)
    if result.returncode or "senza effetto" in result.stderr:
        raise ValueError(result.stderr)
    ours = result.stdout
    a, b = moves(ours, False), moves(ref, True)
    if kind == "fixed":
        delta = (error([m[2:] for m in a], [m[2:] for m in b])
                 if [m[:2] for m in a] == [m[:2] for m in b] else math.inf)
    else:
        def envelope(code, source):
            return [(*layer.bounds(), layer.z) for layer in parse(code, source)]
        delta = error(envelope(ours, False), envelope(ref, True))
    # Check the object picker independently, without applying the carriage
    # offset to bed-space coordinates. Compare vertices in both directions
    # since a vertical edge can change the first vertex after rounding.
    outline_delta = ""
    if angle:
        _, xy, ring = labels(ours)
        _, uv, other = labels(ref)
        if not ring or len(ring) != len(other):
            outline_delta = math.inf
        else:
            def distance(first, second):
                return max(min(math.dist(p, q) for q in second) for p in first)
            outline_delta = round(max(math.dist(xy, uv), distance(ring, other),
                                      distance(other, ring)), 7)
    height_warning = "altezza dell’estrusore" in result.stderr
    xy_warning = "area dell’estrusore" in result.stderr
    diagnostics_ok = height_warning == (0 < height < 2) and xy_warning == (
        kind == "fixed" and name not in ("full", "inset"))
    return dict(generator=mode, placement=kind, case=name, offset=offset, height=height,
                angle=angle, rust_spirals=sum(m[1] == "spiral" for m in a),
                orca_spirals=sum(m[1] == "spiral" for m in b),
                xy_warning=int(xy_warning), z_warning=int(height_warning),
                max_delta_mm=round(delta, 7), outline_mm=outline_delta,
                passed=int(delta <= .001 and diagnostics_ok and (not angle or outline_delta <= .001)))


def run(args):
    check_version(args.orca.resolve())
    rows = []
    for mode in ("arachne", "classic"):
        for case in cases():
            with tempfile.TemporaryDirectory(dir="fixtures") as d:
                row = measure(args, Path(d).resolve(), mode, *case)
            if not row["passed"]:
                print(row, flush=True)
            rows.append(row)
    if args.csv:
        with args.csv.open("w", newline="") as out:
            writer = csv.DictWriter(out, fieldnames=rows[0])
            writer.writeheader()
            writer.writerows(rows)
    passed = sum(r["passed"] for r in rows)
    print(f"{passed}/{len(rows)} matched. Spiral lifts Rust/Orca "
          f"{sum(r['rust_spirals'] for r in rows)}/{sum(r['orca_spirals'] for r in rows)}")
    if args.strict and passed != len(rows):
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--csv", type=Path)
    parser.add_argument("--strict", action="store_true")
    run(parser.parse_args())
