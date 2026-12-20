"""Compare adaptive bed mesh placeholders with the OrcaSlicer 2.5.4 CLI."""
import argparse
import csv
import json
import math
from pathlib import Path
import subprocess
import tempfile

from bed_benchmark import box
from bridge_support_benchmark import check_version
from fixtures import square_faces
from orientation_benchmark import build
from reference_suite import reference

PAIRS = ("first_layer_print_min", "first_layer_print_max", "adaptive_bed_mesh_min",
         "adaptive_bed_mesh_max", "bed_mesh_probe_count")
# Only the reference CLI interprets this fixed comment template.
MARKER = "; GRID " + " ".join(f"{{{name}[{axis}]}}" for name in PAIRS
                             for axis in (0, 1)) + " {bed_mesh_algo}"


def cases():
    for model in ("cube", "hole", "islands", "arch-0", "bracket", "cantilever", "slope", "cylinder"):
        for margin in (0, 3.75, -1):
            yield "base", model, dict(adaptive_bed_mesh_margin=margin), None
    for step in ("0,0", "0.5x3", "2,6", "4,4", "3.99999,4.00001", "50,50"):
        for margin in (0, 2):
            yield "spacing", "cube", dict(bed_mesh_probe_distance=step,
                                          adaptive_bed_mesh_margin=margin), None
    for limits in (("94,91", "105,107"), ("99x99", "105x105"), ("0,0", "200,200")):
        yield "clamp", "cube", dict(bed_mesh_min=limits[0], bed_mesh_max=limits[1],
                                    adaptive_bed_mesh_margin=2, extruder_offset="3x-2",
                                    bed_mesh_probe_distance="2.25,1.5"), None
    for name, pos, area in [
            ("signed", (-14, 7), box(-30, -30, 30, 30)),
            ("near edge", (6, 8), box(0, 0, 200, 200)),
            ("chamfer", (175, 175), ["0x0", "200x0", "200x170", "170x200", "0x200"]),
            ("round", (135, 137), [f"{100+60*math.cos(i*math.pi/36):.5f}x"
                                  f"{100+60*math.sin(i*math.pi/36):.5f}" for i in range(72)])]:
        yield "plate", name, dict(printable_area=",".join(area), adaptive_bed_mesh_margin=4,
                                  bed_mesh_probe_distance="4.25x5.25"), pos
    for angle in (15, 30, 45, 70, 127.5):
        yield "rotation", f"{angle}°", dict(skirt_distance=2), (90, 85)
    for model in ("cube", "bracket"):
        for opts in (dict(skirt_height=0), dict(skirt_distance=0),
                     dict(skirt_loops=1), dict(skirt_loops=2, skirt_distance=0),
                     dict(skirt_loops=3, skirt_distance=1.5, skirt_height=2),
                     dict(brim_type="outer_only", brim_width=3, brim_object_gap=.2),
                     dict(skirt_loops=2, brim_type="outer_only", brim_width=3),
                     dict(elefant_foot_compensation=.1), dict(xy_contour_compensation=.1)):
            yield "adhesion", model, dict(bed_mesh_probe_distance="3.2,4.5") | opts, None
    for height in (1, 10):
        yield "height", "cantilever", dict(skirt_height=height, bed_mesh_probe_distance="4,4"), None


def foundations():
    for model in ("cube", "hole", "islands"):
        for n in (1, 2, 3):
            yield "raft", model, dict(raft_layers=n, raft_expansion=1), None
    for model in ("arch-0", "cantilever", "tall-ledge"):
        for style in ("grid", "snug", "tree_slim", "organic"):
            kind = "normal(auto)" if style in ("grid", "snug") else "tree(auto)"
            yield "support", model, dict(enable_support=1, support_type=kind, support_style=style,
                                         detect_overhang_wall=1), None


def read_grid(code, upstream):
    if upstream:
        data, = [line.split()[2:] for line in code.splitlines() if line.startswith("; GRID ")]
    else:
        header = dict(line[2:].split(" = ", 1) for line in code.splitlines()
                      if line.startswith("; ") and " = " in line)
        data = [v for k in PAIRS for v in header[k].split(",")] + [header["bed_mesh_algo"]]
    if len(data) != 11:
        raise ValueError(data)
    return list(map(float, data[:8])) + list(map(int, data[8:10])) + [data[-1]]


def measure(args, folder, flavor, kind, name, opts, pos):
    if pos:
        model = folder/"model.3mf"
        angle = float(name[:-1]) if kind == "rotation" else 0
        build(model, square_faces(-5, 5), angle, position=pos)
        extra, rust_args = dict(arrange=0, orient=0), []
    else:
        model = Path("fixtures", name+".stl").resolve()
        extra, rust_args = {}, ["--center-on-bed"]
    cfg = dict(printable_area="0x0,200x0,200x200,0x200", gcode_flavor=flavor,
               skirt_loops=0, adaptive_bed_mesh_margin=0, bed_mesh_probe_distance="4.5,6.5",
               resolution=.001, elefant_foot_compensation=0, wall_loops=1,
               sparse_infill_density="100%") | opts
    ref = reference(args.orca.resolve(), model, "arachne", folder,
                    overrides=cfg | extra | dict(machine_start_gcode=MARKER), raw=True)
    profile = folder/"profile.json"
    profile.write_text(json.dumps(cfg))
    result = subprocess.run([args.inspect, model, "--profile", profile, *rust_args],
                            text=True, capture_output=True)
    if result.returncode or "senza effetto" in result.stderr:
        raise ValueError((name, cfg, result.stderr))
    a, b = read_grid(result.stdout, False), read_grid(ref, True)
    delta = max(abs(x-y) for x, y in zip(a[:8], b[:8]))
    row = dict(flavor=flavor, group=kind, model=name, options=json.dumps(opts, separators=(",", ":")))
    for prefix, vals in (("rust", a), ("orca", b)):
        for key, value in zip([f"{k}_{axis}" for k in PAIRS for axis in "xy"]+["algo"], vals):
            row[prefix+"_"+key] = value
    row.update(max_error_mm=round(delta, 7), grid_equal=int(a[8:] == b[8:]),
               passed=int(delta <= .001 and a[8:] == b[8:]))
    if not row["passed"]:
        print(flavor, name, opts, a, b, flush=True)
    return row


def run(args):
    check_version(args.orca.resolve())
    rows = []
    for flavor in ("marlin", "klipper"):
        for case in foundations() if args.foundations else cases():
            with tempfile.TemporaryDirectory(dir="fixtures") as d:
                rows.append(measure(args, Path(d).resolve(), flavor, *case))
    if args.csv:
        with args.csv.open("w", newline="") as out:
            writer = csv.DictWriter(out, fieldnames=rows[0])
            writer.writeheader()
            writer.writerows(rows)
    passed = sum(r["passed"] for r in rows)
    print(f"{passed}/{len(rows)} matched. Counts and algorithm {sum(r['grid_equal'] for r in rows)}"
          f"/{len(rows)}. Max error {max(r['max_error_mm'] for r in rows):.6f} mm")
    if args.strict and passed != len(rows):
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--csv", type=Path)
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--foundations", action="store_true")
    run(parser.parse_args())
