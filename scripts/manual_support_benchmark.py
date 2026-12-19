"""Measure manual and automatic contacts on the same painted 3MF in both CLIs."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median
import subprocess
import tempfile
from time import perf_counter

from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import arch, save
from paint_benchmark import annotation
from precise_seam_benchmark import project
from reference_suite import reference
from support_benchmark import BASE, CONTACT, extent
from wall_benchmark import filament


def cases():
    full = {22: 4, 23: 4}
    for style in ('snug', 'grid', 'organic', 'tree_slim'):
        for name, paint, mode, extra in [
                ('empty', {}, 'manual', {}),
                ('full', full, 'manual', {}),
                ('half', {22: 4}, 'manual', {}),
                ('blocked', {22: 8, 23: 8}, 'auto', {}),
                ('partial_block', {22: 8}, 'auto', {}),
                ('bridge_override', full, 'auto', dict(bridge_no_support=1)),
                ('split', {22: '40003', 23: '40003'}, 'manual', {}),
                ('layers', {}, 'manual', dict(enforce_support_layers=12)),
                ('auto', {}, 'auto', {}),
                ('disabled', full, 'manual', dict(enable_support=0)),
                ('upward', {24: 4, 25: 4}, 'manual', {})]:
            yield name, style, paint, mode, extra
    for name, paint in [('zero_gap', full), ('zero_empty', {}), ('zero_half', {22: 4})]:
        yield name, 'snug', paint, 'manual', dict(support_top_z_distance=0)
    yield 'slope', 'snug', full, 'manual', {}
    yield 'rotated', 'snug', {23: 4}, 'manual', {}


def measure(job):
    return {(i, role): filament([layer], role) for i, layer in enumerate(job)
            for role in (BASE, CONTACT) if role in layer.roles}


def check(args, folder, name, style, paint, mode, extra):
    tree = style in ('organic', 'tree_slim')
    kind = ('tree' if tree else 'normal') + '(' + mode + ')'
    options = json.loads(Path('examples/supports.json').read_text())
    options.update(support_type=kind, support_style=style, independent_support_layer_height=0,
                   brim_type='no_brim', use_relative_e_distances=0)
    options.update(extra)
    profile = folder/'profile.json'
    profile.write_text(json.dumps(options))
    model, stl, labels = (folder/f for f in ('span.3mf', 'span.stl', 'support.json'))
    faces = [[(x-40, y-34, z + (1 if name == 'slope' and x >= 46 and z == 2 else 0))
              for x, y, z in face] for face in arch(0)]
    angle = 90 if name == 'rotated' else 0
    project(model, faces, [], angle, paint=paint, paint_attr='paint_supports')
    save(stl, faces)
    labels.write_text(annotation(faces, paint).replace('paint_seam', 'paint_supports'))

    def run(fixture, *flags):
        return subprocess.check_output([args.inspect, fixture, '--profile', profile, *flags],
                                       text=True, stderr=subprocess.PIPE, timeout=60)

    times, other = [], []
    previous = None
    for _ in range(args.repeats):
        ref = reference(args.orca.resolve(), model, 'arachne', folder, overrides=options, timings=other)
        start = perf_counter()
        data = run(model)
        times.append((perf_counter()-start)*1000)
        if previous is not None and previous != data:
            raise ValueError(f'Unstable Rust export for {style} {name}')
        previous = data
    rust = parse(data, False)
    sidecar = parse(run(stl, '--support-paint', labels, '--position-x=100', '--position-y=100',
                        f'--instance-rotation={angle}'), False)
    if len(rust) != 20 or len(sidecar) != 20 or len(ref) != 20 or any(
            abs(a.z-b.z) > .0001 for a, b in zip(rust, ref)):
        raise ValueError(f'Layer planes differ for {style} {name}')
    left, right = measure(rust), measure(ref)
    if left != measure(sidecar):
        raise ValueError(f'STL and 3MF support extrusion differs for {style} {name}')
    if bool(left) != bool(right) or bool(left) != (name not in ('empty', 'disabled', 'upward', 'blocked', 'zero_empty')):
        raise ValueError(f'Unexpected support presence for {style} {name}')
    bridge_delta = sum(('Bridge' in a.roles) != ('Bridge' in b.roles) for a, b in zip(rust, ref))
    mismatches = len(left.keys() ^ right.keys())
    error = sum(abs(left.get(k, 0)-right.get(k, 0)) for k in left.keys() | right.keys())
    ratio = 100 * error / sum(right.values()) if right else 0
    envelope = max((abs(a-b) for i, role in left.keys() & right.keys()
                    for a, b in zip(extent(rust[i], role), extent(ref[i], role))), default=0)
    return dict(case=name, kind=kind, style=style, layers=len(rust), support_roles_mismatched=mismatches,
                bridge_layers_mismatched=bridge_delta, rust_mm=round(sum(left.values()), 5),
                orca_mm=round(sum(right.values()), 5), support_L1_pct=round(ratio, 5),
                extent_error_mm=round(envelope, 5), rust_ms=round(median(times), 3),
                orca_ms=round(median(other), 3),
                within_limits=not (mismatches or bridge_delta) and ratio <= 5 and envelope <= .5)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--repeats', type=int, default=1)
    parser.add_argument('--strict-normal', action='store_true',
                        help='Require matching roles, at most 5%% support L1 error and 0.5 mm extent error for normal supports')
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error('Expected at least one repetition')
    check_version(args.orca.resolve())
    with tempfile.TemporaryDirectory() as tmp:
        rows = [check(args, Path(tmp), *case) for case in cases()]
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print('cases', len(rows), 'layers', sum(r['layers'] for r in rows),
          'within limits', sum(r['within_limits'] for r in rows))
    for style in ('snug', 'grid', 'organic', 'tree_slim'):
        group = [r for r in rows if r['style'] == style]
        print(style, len(group), 'outside limits', [r['case'] for r in group if not r['within_limits']])
    print('median CLI ms', median(r['rust_ms'] for r in rows), median(r['orca_ms'] for r in rows))
    if args.strict_normal and any(not r['within_limits'] for r in rows if r['kind'].startswith('normal')):
        raise SystemExit(1)
