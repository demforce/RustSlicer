"""Measure blocked placements and actual detours at fixed 3MF coordinates."""
import argparse
import csv
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time

from bed_benchmark import box
from bridge_support_benchmark import check_version
from fixtures import square_faces, arch
from orientation_benchmark import build
from reference_suite import reference


# Box order is xmin, ymin, zmin, xmax, ymax, zmax. None opens one end.
def encode(bounds):
    x, y, low, u, v, high = bounds
    limits = "" if low is high is None else f"{low or ''}..{high or ''};"
    return limits + ",".join(box(x, y, u, v))


def cases():
    common = (97, 90, None, 103, 110, None)
    for name, lo, hi in [("full", None, None), ("low", None, 0.9), ("upper", 1.1, None),
                         ("middle", 0.5, 1.1), ("one", 0.7, 0.9), ("above", 2.1, None),
                         ("inclusive", 0.6, 1)]:
        yield name, [(97, 90, lo, 103, 110, hi)], {}
    for y in (87, 89, 91, 94, 96):
        yield f"asymmetric-{y}", [(97, y, 0.3, 103, 107, 1.75)], {}
    yield "offset", [common], dict(bed_exclude_volume_mode="toolhead_offset")
    yield "nozzle", [common], dict(bed_exclude_volume_mode="per_extruder")
    yield "overlap", [(97, 90, None, 101, 110, None), (99, 90, None, 103, 110, None)], {}
    yield "alternating", [(97, 90, None, 103, 110, 0.7), (97, 93, 1.3, 103, 107, None)], {}
    yield "model-corner", [(84, 84, None, 87, 87, None)], {}
    yield "model-side", [(83, 87, .4, 87, 89, .6)], {}
    yield "inside", [(88, 88, .5, 92, 92, 1.5)], {}
    yield "through-hole", [(98, 98, .5, 102, 102, 1.5)], {}
    yield "hole-wall", [(98, 98, .5, 104, 102, 1.5)], {}
    yield "below-span", [(98, 98, None, 102, 102, 1.75)], {}
    yield "into-span", [(98, 98, 1.9, 102, 102, 2.2)], {}


def diagnostics():
    yield "sealed", [(97, 0, .5, 103, 200, 1.1)], {}
    yield "two", [(96, 93, None, 98, 104, None), (102, 96, None, 104, 107, None)], {}
    yield "middle-tip", [(95.5, 96, .3, 101, 104, 1.5)], {}
    yield "end-against-bed", [(97, 0, .3, 103, 110, 1.5)], {}


def hit(a, b, bounds):
    """Independent 3D segment/slab clipping, including boundary contact."""
    left, right = 0., 1.
    for p, q, lo, hi in zip(a, b, bounds[:3], bounds[3:]):
        lo = 0 if lo is None else lo
        hi = 100 if hi is None else hi
        if p == q:
            if not lo <= p <= hi:
                return False
        else:
            t, u = (lo-p)/(q-p), (hi-p)/(q-p)
            left, right = max(left, min(t, u)), min(right, max(t, u))
    return left <= right


def moves(code, reference, obstacles):
    layers, pos = [], {}
    started = False
    collisions = 0
    for line in code.splitlines():
        if line.startswith(";LAYER_CHANGE" if reference else ";LAYER:"):
            layers.append([])
        if not layers:
            continue
        words = line.partition(";")[0].split()
        if not words or words[0] not in ("G1", "G0"):
            continue
        values = {w[0]: float(w[1:]) for w in words[1:] if w[0] in "XYZE"}
        old = pos.copy()
        pos.update({k: v for k, v in values.items() if k != "E"})
        if len(old) != 3 or old == pos:
            continue
        a, b = (tuple(p[k] for k in "XYZ") for p in (old, pos))
        # Ignore machine startup and approach to the very first wall.
        if "E" in values:
            started = True
        if started:
            collisions += any(hit(a, b, obstacle) for obstacle in obstacles)
            if "E" not in values and a[:2] != b[:2]:
                layers[-1].append((a[:2], b[:2]))
    if not started or not layers:
        raise ValueError("No extrusion")
    return layers, collisions


def pair(orca, inspect, folder, name, obstacles, options, mode, repeats):
    project, profile = folder/"model.3mf", folder/"profile.json"
    faces = square_faces(-15, -5) + square_faces(5, 15)
    if name in ("through-hole", "hole-wall"):
        faces = square_faces(-5, 5, (-3, 3))
    if name.endswith("-span"):
        faces = [[(x-40, y-34, z) for x, y, z in face] for face in arch(0)]
    build(project, faces, 0)
    key = ("extruder_bed_exclude_volumes" if options.get("bed_exclude_volume_mode") == "per_extruder"
           else "bed_exclude_volumes")
    common = json.loads(Path("examples/seams.json").read_text()) | options
    common.update({key: "|".join(map(encode, obstacles)), "retraction_length": 0, "z_hop": 0,
                   "travel_speed": 60, "travel_speed_z": 10})
    profile.write_text(json.dumps(common | dict(wall_generator=mode, printable_area=box(0, 0, 200, 200))))
    rust, ref = [], []
    for _ in range(repeats):
        start = time.perf_counter()
        result = subprocess.run([inspect, project, "--profile", profile], capture_output=True, text=True)
        rust.append(1000*(time.perf_counter()-start))
        if result.returncode:
            if result.stdout or not any(msg in result.stderr for msg in ("volume di collisione", "Nessun percorso libero")):
                raise ValueError(f"{name} {result.stderr}")
            a = None
        else:
            if "senza effetto" in result.stderr:
                raise ValueError(result.stderr)
            a = moves(result.stdout, False, obstacles)
        try:
            code = reference(orca, project, mode, folder, timings=ref, raw=True,
                             overrides=common | dict(arrange=0, orient=0))
        except ValueError as exc:
            if "return -64," not in str(exc):
                raise
            b = None
        else:
            b = moves(code, True, obstacles)
    return a, b, median(rust), median(ref)


def compare(name, mode, a, b, ours, other):
    exact = total = None
    da = db = ""
    if a and a[1]:
        raise ValueError(f"{name}: Rust path crossed a collision volume")
    if a and b:
        if len(a[0]) != len(b[0]):
            raise ValueError(f"{name}: layer counts differ")
        total = len(a[0])
        exact = sum(len(x) == len(y) and all(math.dist(v, w) <= .002 for l, r in zip(x, y)
                    for v, w in zip(l, r)) for x, y in zip(a[0], b[0]))
        da, db = (sum(math.dist(*seg) for layer in t[0] for seg in layer) for t in (a, b))
    return dict(case=name, mode=mode, rust=int(bool(a)), orca=int(bool(b)),
                rust_contacts=a[1] if a else "", orca_contacts=b[1] if b else "",
                matched_layers=exact, layers=total, xy_mm=da, orca_xy_mm=db,
                passed=int(bool(a) == bool(b) and exact == total and (not b or not b[1])),
                rust_ms=ours, orca_ms=other)


def run(args):
    orca = args.orca.resolve()
    check_version(orca)
    rows = []
    for name, obstacles, options in (diagnostics if args.edges else cases)():
        for mode in ("classic", "arachne"):
            with tempfile.TemporaryDirectory(dir="fixtures") as folder:
                result = pair(orca, args.inspect.resolve(), Path(folder).resolve(),
                              name, obstacles, options, mode, args.repeats)
            row = compare(name, mode, *result)
            if not row["passed"]:
                print(row, flush=True)
            rows.append(row)
    if args.csv:
        with args.csv.open("w", newline="") as out:
            writer = csv.DictWriter(out, fieldnames=rows[0])
            writer.writeheader()
            writer.writerows(rows)
    passed = sum(r["passed"] for r in rows)
    both = [r for r in rows if r["rust"] and r["orca"]]
    print(f"same placement decision {sum(r['rust'] == r['orca'] for r in rows)}/{len(rows)}")
    print(f"3D contacts Rust {sum(r['rust_contacts'] or 0 for r in rows)}, "
          f"OrcaSlicer {sum(r['orca_contacts'] or 0 for r in rows)}")
    print(f"strict passes {passed}/{len(rows)}, both printed {len(both)}, "
          f"XY travel layers {sum(r['matched_layers'] for r in both)}/{sum(r['layers'] for r in both)}")
    for key in ("rust_ms", "orca_ms"):
        print(f"{key} median, accepted by both {median(r[key] for r in both):.3f}")
    if args.strict and passed != len(rows):
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--csv", type=Path)
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--edges", action="store_true")
    parser.add_argument("--repeats", type=int, default=1)
    run(parser.parse_args())
