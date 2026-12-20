"""Measure model-relative raster angles using OrcaSlicer 2.5.4 instance transforms."""
import argparse
import csv
from ctypes import c_float
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time
from zipfile import ZipFile

from bridge_support_benchmark import check_version
from compare_reference import parse
from conical_benchmark import center
from fixtures import arch, save, square_faces
from reference_suite import reference
from rotation_benchmark import ROLES


def object_xml(faces, part_id, paint=None, *, paint_attr="paint_seam"):
    ids = {}
    triangles = []
    for i, face in enumerate(faces):
        annotation = f' {paint_attr}="{paint[i]}"' if paint and i in paint else ""
        a, b, c = (ids.setdefault(v, len(ids)) for v in face)
        triangles.append(f'<triangle v1="{a}" v2="{b}" v3="{c}"{annotation}/>')
    vertices = ''.join(f'<vertex x="{x}" y="{y}" z="{z}"/>' for x, y, z in ids)
    return (f'<object id="{part_id}" type="model"><mesh><vertices>{vertices}</vertices>'
            f'<triangles>{"".join(triangles)}</triangles></mesh></object>')


def build(path, faces, angle, *, parts=None, config=None, position=(100, 100)):
    """The CLI rotate flag acts on volumes. A 3MF build item rotates the instance."""
    resources = parts or object_xml(faces, 1)
    item = 99 if config else 1
    metadata = ('<metadata name="Application">OrcaSlicer-2.5.4</metadata>'
                '<metadata name="BambuStudio:3mfVersion">1</metadata>') if config else ''
    # Store single-precision coefficients like the upstream 3MF reader.
    # A sub-microdegree rounding difference can change the sign of a
    # bridge override at cancellation, selecting the fallback fill angle.
    c, s = (c_float(f(math.radians(angle))).value for f in (math.cos, math.sin))
    matrix = f'{c} {s} 0 {-s} {c} 0 0 0 1 {position[0]} {position[1]} 0'
    with ZipFile(path, 'w') as archive:
        archive.writestr('[Content_Types].xml',
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>'
            '</Types>')
        archive.writestr('_rels/.rels',
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Target="/3D/3dmodel.model" Id="rel0" '
            'Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>')
        archive.writestr('3D/3dmodel.model',
            '<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">'
            f'{metadata}<resources>{resources}</resources>'
            f'<build><item objectid="{item}" transform="{matrix}"/></build></model>')
        if config:
            archive.writestr('Metadata/model_settings.config', config)
    return math.degrees(math.atan2(s, c))


def cases():
    profile = json.loads(Path("examples/orientation.json").read_text())
    profile["align_infill_direction_to_model"] = 1
    sequence = json.loads(Path("examples/rotations.json").read_text())
    sequence.update(align_infill_direction_to_model=1, minimum_sparse_infill_area=0)
    block = square_faces(-8, 8)
    span = [[(x-40, y-34, z) for x, y, z in f] for f in arch(0)]
    for angle in (30, -40, 90, -127.5):
        for name, options in [
            ("bed", profile | dict(align_infill_direction_to_model=0)),
            ("model", profile),
            ("template", sequence),
            ("fixed", profile | dict(ironing_type="top", ironing_angle_fixed=1,
                                     ironing_angle=25, internal_bridge_angle=40)),
            ("relative", sequence | dict(ironing_type="top", ironing_angle_fixed=0,
                                         ironing_angle=25, internal_bridge_angle=20,
                                         relative_bridge_angle=1)),
        ]:
            yield name, block, "instance_rotation", angle, options
        for name, override, relative in [("auto", 0, 0), ("absolute", 40, 0), ("offset", 15, 1)]:
            yield name, span, "instance_rotation", angle, profile | dict(
                sparse_infill_density="100%", bridge_angle=override, relative_bridge_angle=relative)
    for axis, angle in [("rotate", 30), ("rotate", -40), ("rotate_x", 90), ("rotate_y", -90)]:
        yield axis, square_faces(-4, 4, height=4), axis, angle, profile


def baked(faces, axis, angle):
    """The previous binary accepts only already rotated STL coordinates."""
    i, j = {"rotate_x": (1, 2), "rotate_y": (2, 0)}.get(axis, (0, 1))
    c, s = math.cos(math.radians(angle)), math.sin(math.radians(angle))

    def point(v):
        p = list(v)
        p[i], p[j] = c*v[i]-s*v[j], s*v[i]+c*v[j]
        return p[0]+100, p[1]+100, p[2]
    return [[point(p) for p in f] for f in faces]


def raster_error(a, b, role):
    # A closed anchor before a bridge can have several equally long
    # perpendicular sides. Compare the direction sets in both senses.
    def directions(layer):
        strokes = [(length, math.degrees(math.atan2(y-v, x-u)))
                   for ((u, v), (x, y)), (r, _, length, _) in zip(layer.segments, layer.beads)
                   if r == role]
        threshold = .99 * max(strokes)[0]
        return [angle for length, angle in strokes if length >= threshold]

    def distance(xs, ys):
        return max(min(abs(math.remainder(x-y, 180)) for y in ys) for x in xs)

    first, second = directions(a), directions(b)
    return max(distance(first, second), distance(second, first))


def metrics(ours, other):
    if len(ours) != len(other) or any(abs(a.z-b.z) > 1e-5 for a, b in zip(ours, other)):
        raise ValueError("Layer or Z mismatch")
    origin, ref = center(ours)*2, center(other)*2
    bounds = max(abs((x-u)-(y-v)) for a, b in zip(ours, other)
                 for x, u, y, v in zip(a.bounds(), origin, b.bounds(), ref))
    angles = []
    for a, b in zip(ours, other):
        for role in (*ROLES, "Bridge"):
            if role in a.roles and role in b.roles:
                angles.append(raster_error(a, b, role))
            elif role in a.roles or role in b.roles:
                angles.append(math.inf)
    def filament(layers):
        return sum(e for layer in layers for _, _, _, e in layer.beads)
    error = abs(filament(ours)/filament(other)-1)*100
    return dict(passed=int(max(angles) <= .02 and bounds <= .01 and error <= 2),
                directions=len(angles), matching=sum(a <= .02 for a in angles),
                max_angle_deg=max(angles), bounds_mm=bounds, filament_pct=error)


def measure(args, folder):
    for mode in ("arachne", "classic"):
        for name, faces, axis, angle, options in cases():
            model = folder / "model.stl"
            save(model, faces)
            fixture = model
            cli = options.copy()
            effective = angle
            if axis == "instance_rotation":
                fixture = folder / "placed.3mf"
                effective = build(fixture, faces, angle)
            else:
                cli[axis] = angle
                cli["ensure_on_bed"] = 1
            profile = folder / "settings.json"
            profile.write_text(json.dumps(options | dict(wall_generator=mode)))
            times = []
            for _ in range(args.repeats):
                ref = reference(args.orca.resolve(), fixture, mode, folder, timings=times, overrides=cli)
            for engine, exe in [("Before", args.baseline), ("Rust", args.inspect)]:
                if not exe:
                    continue
                cmd = [exe, model, "--position-x=100", "--position-y=100", f"--{axis.replace('_','-')}={effective}"]
                if engine == "Before":
                    save(folder/"baked.stl", baked(faces, axis, effective))
                    cmd = [exe, folder/"baked.stl"]
                elapsed = []
                previous = None
                for _ in range(args.repeats):
                    start = time.perf_counter()
                    result = subprocess.run([*cmd, "--profile", profile], capture_output=True, text=True)
                    elapsed.append(1000*(time.perf_counter()-start))
                    if result.returncode:
                        raise ValueError((mode, name, angle, engine, result.stderr))
                    if previous is not None and previous != result.stdout:
                        raise ValueError("Unstable Rust export")
                    previous = result.stdout
                row = metrics(parse(previous, False), ref)
                yield dict(engine=engine, mode=mode, case=name, degrees=angle, effective=effective, layers=len(ref),
                           **row, ms=median(elapsed), orca_ms=median(times))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--csv", type=Path)
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--strict", action="store_true")
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    check_version(args.orca.resolve())
    with tempfile.TemporaryDirectory(dir="fixtures") as folder:
        rows = list(measure(args, Path(folder).resolve()))
    if args.csv:
        with args.csv.open("w", newline="") as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0].keys())
            out.writeheader()
            out.writerows(rows)
    for engine in ("Before", "Rust"):
        group = [r for r in rows if r["engine"] == engine]
        if group:
            passed = sum(r["passed"] for r in group)
            matches = sum(r["matching"] for r in group)
            total = sum(r["directions"] for r in group)
            print(f"{engine} {passed}/{len(group)}, directions {matches}/{total}",
                  "median filament delta %.4f%%, CLI %.2f ms, Orca %.2f ms" % tuple(
                      median(r[k] for r in group) for k in ("filament_pct", "ms", "orca_ms")))
    failures = [r for r in rows if r["engine"] == "Rust" and not r["passed"]]
    for row in failures:
        print(row)
    if failures and args.strict:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
