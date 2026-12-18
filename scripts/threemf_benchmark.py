"""Check 3MF import against equivalent STL inputs and OrcaSlicer 2.5.4 exports."""
import argparse
import csv
from ctypes import c_float
import json
import math
from pathlib import Path
import subprocess
import tempfile
import time
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from bridge_support_benchmark import check_version
from compare_reference import parse
from conical_benchmark import center
from fixtures import save, square_faces
from paint_benchmark import annotation, cases as painted_cases
from precise_seam_benchmark import project, cases as box_cases
from reference_suite import reference
from seam_benchmark import compare
from split_paint_benchmark import cases as split_cases, split_codes
from wall_benchmark import filament, metrics


def inputs(folder, brush, group):
    block = square_faces(-4, 4)
    if group == 'boxes':
        for name, faces, angle, boxes, extra in box_cases():
            yield name, faces, angle, {}, boxes, extra
    elif group == 'faces':
        for name, faces, paint, boxes in painted_cases():
            for angle in (0, 30, -40, -127.5):
                yield name, faces, angle, paint, boxes, {}
    elif group == 'combined':
        labels = {0: '40851', 1: '4'}
        for mode in ('center', 'left', 'right', 'blocked', 'neutral', 'enforced'):
            for angle in (0, 30, -40, -127.5):
                yield mode, block, angle, labels, [(mode, (-2, -5, .5, 1, -3, 1.5))], {}
    else:
        source = folder/'source.stl'
        save(source, block)
        for name, codes, flags in split_cases(group):
            if flags:
                text = subprocess.check_output([brush, source, *flags])
                codes = split_codes(json.loads(text)['paint_seam'], len(block))
            for angle in (0, 30, -40, -127.5):
                yield name, block, angle, codes, [], {}


def export(orca, folder, archive, timings=None):
    path = folder/'resaved.3mf'
    path.unlink(missing_ok=True)
    start = time.perf_counter()
    subprocess.run([orca, '--orient', '0', '--arrange', '0', '--export-3mf', path, archive],
                   check=True, capture_output=True, cwd=folder)
    if timings is not None:
        timings.append((time.perf_counter()-start)*1000)
    with ZipFile(path) as z:
        if not any(n.startswith('3D/Objects/') and n.endswith('.model') for n in z.namelist()):
            raise ValueError('Expected object-level model parts in the OrcaSlicer export')
    return path


def example(orca, folder, brush, target):
    # A portable example of OrcaSlicer's separate object documents.
    # Retain geometry and role metadata, discard printer profiles and previews.
    block = square_faces(-4, 4)
    save(folder/'block.stl', block)
    labels = subprocess.check_output([brush, folder/'block.stl', '--enforce=-1,0,1,2,0.5,1,2'])
    paint = split_codes(json.loads(labels)['paint_seam'], len(block))
    project(folder/'paint.3mf', block, [('center', (-1, 3, 1, 1, 5, 2))], 30, paint=paint)
    src = export(orca, folder, folder/'paint.3mf')
    with ZipFile(src) as z, ZipFile(target, 'w') as out:
        for path in z.namelist():
            if path.startswith('3D/') or path in ('_rels/.rels', '[Content_Types].xml',
                                                  'Metadata/model_settings.config'):
                out.writestr(ZipInfo(path), z.read(path), compress_type=ZIP_DEFLATED)


def run(cmd):
    start = time.perf_counter()
    p = subprocess.run(cmd, check=True, capture_output=True, text=True)
    return p.stdout, (time.perf_counter()-start)*1000


def series(args, folder):
    base = json.loads(Path('examples/seams.json').read_text())
    model, fixture, labels, profile = (folder/f for f in ('block.stl', 'paint.3mf', 'paint.json', 'profile.json'))
    for name, faces, angle, paint, boxes, extra in inputs(folder, args.paint, args.group):
        save(model, faces)
        labels.write_text(annotation(faces, paint))
        flags = [f'--seam-{k}=' + ','.join(map(str, box)) for k, box in boxes]
        if args.rust_export:
            # Use the same angle precision as the importer in OrcaSlicer.
            c, s = (c_float(f(math.radians(angle))).value for f in (math.cos, math.sin))
            actual = math.degrees(math.atan2(s, c))
        else:
            actual = project(fixture, faces, boxes, angle, paint=paint)
        source = [args.inspect, model, '--seam-paint', labels, '--position-x=100',
                  '--position-y=100', f'--instance-rotation={actual}', *flags]
        if args.rust_export:
            fixture.unlink(missing_ok=True)
            out, _ = run([*source, '--export-3mf', fixture])
            if out:
                raise ValueError('Geometry export unexpectedly produced G-code')
        # Compare the triangle tree independently of position. Resaving can
        # recenter the vertices so the coordinate signature need not match.
        codes = json.loads(labels.read_text())['paint_seam']
        if json.loads(subprocess.check_output([args.paint, fixture]))['paint_seam'] != codes:
            raise ValueError(f'Inline annotation changed in {name}')
        exported = export(args.orca, folder, fixture)
        if json.loads(subprocess.check_output([args.paint, exported]))['paint_seam'] != codes:
            raise ValueError(f'Resaved annotation changed in {name}')
        for mode in ('classic', 'arachne'):
            opts = base | extra
            profile.write_text(json.dumps(opts | dict(wall_generator=mode)))
            stl, _ = run([*source, '--profile', profile])
            inline, inline_ms = run([args.inspect, fixture, '--profile', profile])
            prod, rust_ms = run([args.inspect, exported, '--profile', profile])
            if args.rust_export and stl != inline:
                raise ValueError(f'Native round trip changed G-code in {name} {angle} {mode}')
            simple, loaded, rust = [parse(data, False) for data in (stl, inline, prod)]
            timings = []
            ref = reference(args.orca, fixture if args.rust_export else exported, mode, folder,
                            overrides=opts, timings=timings)
            if any(len(s) != 10 for s in (simple, loaded, rust, ref)):
                raise ValueError(f'Expected ten layers in {name}')
            inner = name == 'inner'
            for data in (loaded, rust):
                # Include absolute bed placement. Centering is used only
                # for the comparison with the external slicer.
                if math.dist(center(data), center(simple)) > 1e-5:
                    raise ValueError(f'Placement changed in {name}')
                errors, _ = compare(simple, data, inner)
                if max(errors) > .00001:
                    raise ValueError(f'3MF changed the seam by {max(errors)} mm in {name} {angle} {mode}')
            if args.rust_export:
                rust, rust_ms = loaded, inline_ms
            errors, _ = compare(rust, ref, inner)
            roles = ['Outer wall', 'Inner wall'] if inner else ['Outer wall']
            def details(layer, role):
                return (*metrics([layer], role), filament([layer], role))
            delta = max(abs(x/y-1)*100 for l, r in zip(rust, ref, strict=True)
                        for role in roles for x, y in zip(details(l, role), details(r, role)))
            yield dict(group=args.group, case=name, generator=mode, angle=angle,
                       target=boxes[0][0] if boxes else '', loops=len(errors),
                       identical_inline=int(stl == inline), identical_export=int(stl == prod),
                       matched=sum(e <= .002 for e in errors), max_mm=max(errors),
                       max_wall_pct=delta, rust_ms=rust_ms, orca_ms=timings[0],
                       passed=int(max(errors) <= .002 and delta <= .5))


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('orca', type=Path)
    p.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    p.add_argument('--paint', type=Path, default=Path('target/release/examples/paint'))
    p.add_argument('--group', choices=('strokes', 'patches', 'encoding', 'boxes', 'faces', 'combined'),
                   default='strokes')
    p.add_argument('--csv', type=Path)
    p.add_argument('--rust-export', action='store_true',
                   help='Create the 3MF in Rust and compare both slicers on this file')
    p.add_argument('--example', type=Path, help='Generate the example project and exit')
    p.add_argument('--strict', action='store_true', help='Require all OrcaSlicer starts within 0.002 mm')
    args = p.parse_args()
    args.orca = args.orca.resolve()
    check_version(args.orca)
    with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
        folder = Path(tmp).resolve()
        if args.example:
            example(args.orca, folder, args.paint, args.example)
            raise SystemExit
        rows = list(series(args, folder))
    if args.csv:
        with args.csv.open('w', newline='') as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0].keys())
            out.writeheader()
            out.writerows(rows)
    for k in ('identical_inline', 'identical_export', 'passed'):
        print(k, sum(r[k] for r in rows), '/', len(rows))
    print('matched', sum(r['matched'] for r in rows), '/', sum(r['loops'] for r in rows))
    print('max wall %', max(r['max_wall_pct'] for r in rows))
    if args.strict and not all(r['passed'] for r in rows):
        raise SystemExit(1)
