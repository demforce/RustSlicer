"""Check placement at fixed build coordinates against OrcaSlicer 2.5.4."""
import argparse
import csv
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time

from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import arch, square_faces
from orientation_benchmark import build
from reference_suite import reference


def box(x, y, u, v):
    return [f"{x}x{y}", f"{u}x{y}", f"{u}x{v}", f"{x}x{v}"]


def cases():
    standard = dict(printable_area=box(0, 0, 200, 200))
    center = (100, 100)
    for name, pos in [
            ("center", center), ("flush", (5, 5)), ("right", (195, 110)),
            ("outside", (196, 110)), ("left", (4, 100)), ("far", (100, 210))]:
        yield name, pos, standard
    for z in (1, 1.9, 2, 2.1, 100):
        yield f"height-{z}", center, dict(printable_height=z)
    for name, pos in [("origin", (0, 0)), ("negative", (-24, -23)), ("beyond", (-27, 0))]:
        yield name, pos, dict(printable_area=box(-30, -30, 30, 30))
    circle = [f"{100+60*math.cos(i*math.pi/36):.5f}x{100+60*math.sin(i*math.pi/36):.5f}"
              for i in range(72)]
    for name, pos in [("round", center), ("rim", (137, 137)), ("corner", (139, 139))]:
        yield name, pos, dict(printable_area=circle)
    for name, pos in [("chamfer", (177, 177)), ("cut", (185, 185))]:
        yield name, pos, dict(printable_area=["0x0", "200x0", "200x170", "170x200", "0x200"])
    for name, patch in [
            ("clear", box(0, 0, 90, 90)), ("inside", box(99, 99, 101, 101)),
            ("overlap", box(88, 88, 96, 96)), ("cross", box(98, 80, 99, 120)),
            ("hole", box(99, 99, 101, 101)), ("hole-edge", box(100, 99, 104, 100)),
            ("disabled", ["0x0"])]:
        yield name, center, dict(bed_exclude_area=patch)
    brim = dict(brim_type="outer_only", brim_width=4, brim_object_gap=0.1)
    yield "brim", center, standard | brim
    yield "brim-edge", (6, 100), standard | brim
    yield "brim-exclusion", center, brim | dict(bed_exclude_area=box(0, 0, 93, 200))


def foundations():
    signed = dict(printable_area=box(-40, -40, 40, 40), initial_layer_line_width=0.4,
                  independent_support_layer_height=0)
    for position in ((-22, -24), (20, 20)):
        yield "raft", position, signed | dict(raft_layers=3)
        for style in ("snug", "grid", "tree_slim", "organic"):
            kind = "tree(auto)" if style in ("tree_slim", "organic") else "normal(auto)"
            yield style, position, signed | dict(enable_support=1, support_type=kind,
                                                support_style=style, detect_overhang_wall=1)


def edge_cases():
    # BuildVolume can use the convex hull of a non-convex bed.
    notch = ["0x0", "200x0", "200x200", "101x200", "101x95", "99x95", "99x200", "0x200"]
    yield "notch-clear", (85, 100), dict(printable_area=notch)
    yield "notch-across", (100, 100), dict(printable_area=notch)
    yield "notch-tip", (100, 93), dict(printable_area=notch)
    yield "touch-area", (100, 100), dict(bed_exclude_area=box(0, 0, 95, 200))
    yield "near-area", (100, 100), dict(bed_exclude_area=box(0, 0, 94.99, 200))


def slice_pair(orca, inspect, folder, mode, name, pos, settings, repeats):
    project, profile = folder/"model.3mf", folder/"profile.json"
    hole = (-3, 3) if name.startswith("hole") else None
    faces = square_faces(-5, 5, hole)
    if settings.get("enable_support"):
        faces = [[(x-40, y-34, z) for x, y, z in face] for face in arch(0)]
    build(project, faces, 0, position=pos)
    common = json.loads(Path("examples/seams.json").read_text()) | settings
    profile.write_text(json.dumps(common | dict(wall_generator=mode)))
    overrides = {k: ",".join(v) if isinstance(v, list) else v for k, v in common.items()}
    elapsed, other_elapsed = [], []
    for _ in range(repeats):
        start = time.perf_counter()
        result = subprocess.run([inspect, project, "--profile", profile], capture_output=True, text=True)
        elapsed.append(1000*(time.perf_counter()-start))
        if result.returncode:
            if result.stdout or not any(msg in result.stderr for msg in
                    ("piatto", "fuori volume", "zona esclusa")):
                raise ValueError(result.stderr)
            ours = None
        else:
            if "senza effetto" in result.stderr:
                raise ValueError(result.stderr)
            ours = parse(result.stdout, False, True)
        try:
            other = reference(orca, project, mode, folder, timings=other_elapsed, include_adhesion=True,
                              overrides=overrides | dict(arrange=0, orient=0))
        except ValueError as exc:
            if not any(f"return {n}," in str(exc) for n in (-50, -64)):
                raise
            other = None
    return ours, other, median(elapsed), median(other_elapsed)


def measure(orca, inspect, folder, mode, name, pos, settings, repeats):
    ours, other, rust_ms, orca_ms = slice_pair(orca, inspect, folder, mode, name, pos, settings, repeats)
    accepted = bool(ours) == bool(other)
    deviation = brim_a = brim_b = roles = support_a = support_b = ""
    if ours and other:
        if len(ours) != len(other):
            raise ValueError(f"{name}: unequal layer counts")

        def bounds(layer):
            return (*layer.bounds(), layer.z) if layer.walls else (layer.z,)

        def foundation(layer):
            return layer.roles & {"Outer wall", "Support", "Support interface", "Brim"}

        support_a, support_b = (sum(e for layer in layers for role, _, _, e in layer.beads
                                    if role in {"Support", "Support interface"})
                                for layers in (ours, other))
        roles = sum(foundation(a) != foundation(b) for a, b in zip(ours, other))
        deviation = max(abs(v-w) for a, b in zip(ours, other)
                        for v, w in zip(bounds(a), bounds(b)))
        if name.startswith("brim"):
            brim_a, brim_b = (sum(length for role, _, length, _ in layers[0].beads if role == "Brim")
                              for layers in (ours, other))
            accepted &= bool(brim_a) and bool(brim_b) and abs(brim_a / brim_b - 1) <= 0.005
        accepted &= deviation <= 0.002 and roles == 0
    if settings.get("enable_support") or settings.get("raft_layers"):
        accepted &= bool(ours) and bool(other) and all(
            any("Support" in layer.roles for layer in layers) for layers in (ours, other))
    return dict(case=name, mode=mode, x=pos[0], y=pos[1], rust=int(bool(ours)), orca=int(bool(other)),
                max_wall_z_mm=deviation, role_mismatches=roles, brim_mm=brim_a, orca_brim_mm=brim_b,
                support_e=support_a, orca_support_e=support_b, passed=int(accepted),
                rust_ms=rust_ms, orca_ms=orca_ms)


def run(args):
    orca = args.orca.resolve()
    check_version(orca)
    rows = []
    suite = foundations if args.foundations else edge_cases if args.edges else cases
    for name, pos, settings in suite():
        for mode in ("classic", "arachne"):
            with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
                row = measure(orca, args.inspect.resolve(), Path(tmp).resolve(), mode, name,
                              pos, settings, args.repeats)
            if not row["passed"] or name.startswith("brim"):
                print(row, flush=True)
            rows.append(row)
    if args.csv:
        with args.csv.open("w", newline="") as out:
            writer = csv.DictWriter(out, fieldnames=rows[0])
            writer.writeheader()
            writer.writerows(rows)
    passed = sum(r["passed"] for r in rows)
    both = [r for r in rows if r["rust"] and r["orca"]]
    print(f"passed {passed}/{len(rows)}, both printed {len(both)}, "
          f"max wall/Z difference {max(r['max_wall_z_mm'] for r in both):.6f} mm")
    for key in ("rust_ms", "orca_ms"):
        print(f"{key} median, accepted by both {median(r[key] for r in both):.3f}")
    if args.strict and passed != len(rows):
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    suites = parser.add_mutually_exclusive_group()
    suites.add_argument("--foundations", action="store_true")
    suites.add_argument("--edges", action="store_true")
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--csv", type=Path)
    parser.add_argument("--repeats", type=int, default=1)
    run(parser.parse_args())
