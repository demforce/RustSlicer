"""Measure geometry-only export and verify poses after resaving in OrcaSlicer 2.5.4."""
import argparse
import csv
import math
from pathlib import Path
from statistics import median
import tempfile
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from bridge_support_benchmark import check_version
from threemf_benchmark import export, run

NS = '{http://schemas.microsoft.com/3dmanufacturing/core/2015/02}'


def transform(node, point):
    values = list(map(float, node.attrib['transform'].split()))
    return tuple(values[9+i]+sum(values[3*k+i]*x for k, x in enumerate(point))
                 for i in range(3))


def placed(path):
    """Read just the standard matrices, independently of Rust's optional hint."""
    with ZipFile(path) as archive:
        root = ET.fromstring(archive.read('3D/3dmodel.model'))
        settings = ET.fromstring(archive.read('Metadata/model_settings.config'))
    item = root.find(f'{NS}build/{NS}item')
    parts = {o.attrib['id']: o for o in root.find(NS+'resources')}
    assembly = parts[item.attrib['objectid']]
    roles = [part.find("metadata[@key='precise_seam_type']").get('value')
             for part in settings.findall("object/part[@subtype='modifier_part']")]
    result = []
    for component in assembly.find(NS+'components'):
        mesh = parts[component.attrib['objectid']].find(NS+'mesh')
        vertices = [transform(item, transform(component, [float(v.attrib[k]) for k in 'xyz']))
                    for v in mesh.find(NS+'vertices')]
        result.append((vertices, [t.get('paint_seam') for t in mesh.find(NS+'triangles')]))
    if len(roles) != 2 or len(result) != 3:
        raise ValueError('Missing modifiers')
    return result, roles


def poses(args, folder):
    start, end = folder/'source.3mf', folder/'result.3mf'
    for x, y, z in [(0, 0, 0), (90, 0, 0), (0, 90, 0), (0, -90, 90), (0, 0, 27.5),
                    (20, 0, 30), (11.5, 23, -15), (-33, -24, 127.5)]:
        for angle in (0, 30, -127.5):
            for file in start, end:
                file.unlink(missing_ok=True)
            run([args.inspect, 'examples/seams.3mf', '--seam-right=3,-1,-1,5,1,1',
                 f'--rotate-x={x}', f'--rotate-y={y}', f'--rotate={z}',
                 f'--instance-rotation={angle}', '--position-x=96.125', '--position-y=101.75',
                 '--export-3mf', start])
            resaved = export(args.orca, folder, start)
            run([args.inspect, resaved, '--export-3mf', end])
            a, roles = placed(start)
            b, other = placed(end)
            if roles != other or roles != ['precise_seam_right', 'precise_seam_center']:
                raise ValueError('Modifier priority changed')
            errors = []
            for (p, labels), (q, actual) in zip(a, b, strict=True):
                if labels != actual or len(p) != len(q):
                    raise ValueError('Geometry or annotation changed')
                # A resave can reorder shared vertex IDs, particularly in the boxes.
                errors.append(max(min(math.dist(v, w) for w in q) for v in p))
            yield dict(x=x, y=y, z=z, instance=angle, body_mm=errors[0], box_mm=max(errors[1:]))


def durations(args, folder):
    dest = folder/'timed.3mf'
    for source in (Path('examples/seams.3mf'), Path('fixtures/dense.stl')):
        rust, orca = [], []
        for i in range(8):
            dest.unlink(missing_ok=True)
            _, ms = run([args.inspect, source, '--export-3mf', dest])
            other = export(args.orca, folder, source.resolve(), timings=orca if i else None)
            if i:
                rust.append(ms)
        print(f'{source.name} Rust {median(rust):.3f} ms {dest.stat().st_size} B '
              f'Orca {median(orca):.3f} ms {other.stat().st_size} B')
        if run([args.paint, source])[0] != run([args.paint, dest])[0]:
            raise ValueError('Source signature or paint changed')


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('orca', type=Path)
    p.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    p.add_argument('--paint', type=Path, default=Path('target/release/examples/paint'))
    p.add_argument('--csv', type=Path)
    p.add_argument('--timing', action='store_true')
    args = p.parse_args()
    args.orca = args.orca.resolve()
    check_version(args.orca)
    with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
        folder = Path(tmp).resolve()
        rows = list(poses(args, folder))
        if args.csv:
            with args.csv.open('w', newline='') as stream:
                out = csv.DictWriter(stream, fieldnames=rows[0].keys())
                out.writeheader()
                out.writerows(rows)
        worst = max(max(row['body_mm'], row['box_mm']) for row in rows)
        print(f'{len(rows)} round trips, max position error {worst:.9f} mm', flush=True)
        if worst > .00001:
            raise SystemExit(1)
        if args.timing:
            durations(args, folder)
