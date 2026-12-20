"""Verify variable widths, thin ribs, gap fill and seam placement after Z rotation."""
import argparse
import csv
import json
import math
from pathlib import Path
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import save, square_faces
from orientation_benchmark import build
from reference_suite import reference
from taper_benchmark import rib
from wall_benchmark import filament, metrics, seam


def cases(rectangles):
    if rectangles:
        for mode in ("classic", "arachne"):
            for name, scale in (("wide", 2), ("narrow", .5)):
                part = [[(scale*x, y, z) for x, y, z in face] for face in square_faces(-4, 4)]
                yield name, part, mode, dict(seam_position="aligned")
        return
    for name, a, b in [("rib", .3, .3), ("transition", .28, 1.30), ("slot", 1.1, 1.1)]:
        shape, _ = rib(a, b, 15, 0, 0)
        faces = [[(x-30, y-30, z) for x, y, z in face] for face in shape]
        yield name, faces, "arachne", {}
        if name == "transition":
            yield "pocket", faces, "arachne", dict(sparse_infill_density="100%")
        if name == "slot":
            yield name, faces, "classic", dict(sparse_infill_density="100%")
    for mode in ("classic", "arachne"):
        for position in ("aligned", "back", "nearest"):
            yield "cube", square_faces(-4, 4), mode, dict(seam_position=position)


def measure(orca, inspect, folder, rectangles, rust_export=False, angles=(30, -40, 90, -127.5)):
    base = json.loads(Path("examples/seams.json").read_text())
    base["align_infill_direction_to_model"] = 1
    model, fixture, profile = (folder/name for name in ("model.stl", "placed.3mf", "settings.json"))
    for name, faces, mode, extra in cases(rectangles):
        save(model, faces)
        opts = base | extra
        profile.write_text(json.dumps(opts | dict(wall_generator=mode)))
        for angle in angles:
            effective = angle if rust_export else build(fixture, faces, angle)
            cmd = [inspect, model, "--position-x=100", "--position-y=100",
                   f"--instance-rotation={effective}", "--profile", profile]
            code = subprocess.run(cmd, check=True, capture_output=True, text=True).stdout
            if rust_export:
                fixture.unlink(missing_ok=True)
                subprocess.run([*cmd, "--export-3mf", fixture], capture_output=True, check=True)
                saved = subprocess.run([inspect, fixture, "--profile", profile], check=True,
                                       capture_output=True, text=True).stdout
                if saved != code:
                    raise ValueError(f"{name}: 3MF round trip changed simulation output")
            ref = reference(orca, fixture, mode, folder, overrides=opts)
            rust = parse(code, False)
            if len(ref) != 10 or len(rust) != 10:
                raise ValueError(f"{name}: expected ten layers")
            role = "Gap infill" if name == "slot" and mode == "classic" else "Outer wall"
            if name == "pocket":
                role = "Internal solid infill"
            width = length = extrusion = distance = 0.
            worst = {}
            for layer, (a, b) in enumerate(zip(rust, ref), 1):
                if abs(a.z-b.z) > 1e-5:
                    raise ValueError("Z mismatch")
                if name == "transition" and len({w for r, w, _, _ in a.beads if r == role}) < 3:
                    raise ValueError("Missing variable widths")
                w, l = metrics([a], role)
                other_w, other_l = metrics([b], role)
                width = max(width, abs(w/other_w-1)*100)
                length = max(length, abs(l/other_l-1)*100)
                extrusion = max(extrusion, abs(filament([a], role)/filament([b], role)-1)*100)
                if "seam_position" in extra:
                    actual, expected = seam(a), seam(b)
                    error = math.dist(actual, expected)
                    if not worst or error > distance:
                        distance = error
                        worst = dict(layer=layer, rust_x=actual[0], rust_y=actual[1],
                                     orca_x=expected[0], orca_y=expected[1])
            yield dict(case=name, mode=mode, angle=angle, role=role, width_pct=width,
                       length_pct=length, filament_pct=extrusion, seam=extra.get("seam_position", ""),
                       seam_mm=distance if "seam_position" in extra else "",
                       passed=int(max(width, length, extrusion) <= 2.5 and distance <= .2),
                       **{k: worst.get(k, "") for k in ("layer", "rust_x", "rust_y", "orca_x", "orca_y")})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--csv", type=Path)
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--rust-export", action="store_true", help="Use 3MF files written by Rust")
    parser.add_argument("--rectangles", action="store_true", help="Additional 2:1 and 1:2 seam tests")
    parser.add_argument("--angles", nargs="+", type=float, default=(30, -40, 90, -127.5),
                        help="Z rotations in degrees, applied to each shape")
    args = parser.parse_args()
    if not all(map(math.isfinite, args.angles)):
        parser.error("Expected finite angles")
    check_version(args.orca.resolve())
    with tempfile.TemporaryDirectory(dir="fixtures") as folder:
        rows = list(measure(args.orca.resolve(), args.inspect, Path(folder).resolve(), args.rectangles, args.rust_export, args.angles))
    if args.csv:
        with args.csv.open("w", newline="") as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0].keys())
            out.writeheader()
            out.writerows(rows)
    failed = [r for r in rows if not r["passed"]]
    for row in failed:
        print(row)
    print(f"{len(rows)-len(failed)}/{len(rows)} rotated wall cases")
    if failed and args.strict:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
