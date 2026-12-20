"""Compare precise seam boxes with OrcaSlicer 2.5.4 modifier parts in 3MF."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time

from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import save, square_faces
from orientation_benchmark import build, object_xml
from reference_suite import reference
from seam_benchmark import compare
from wall_benchmark import filament, metrics


def project(path, faces, boxes, angle, *, paint=None, paint_attr='paint_seam'):
    parts = [object_xml(faces, 1, paint, paint_attr=paint_attr)]
    components = ['<component objectid="1"/>']
    config = ['<config><object id="99"><metadata key="name" value="base"/>'
              '<metadata key="extruder" value="1"/>'
              '<part id="1" subtype="normal_part"><metadata key="name" value="body"/></part>']
    for i, (mode, (a, b, c, u, v, w)) in enumerate(boxes, 2):
        mesh = [[(a+(u-a)*x, b+(v-b)*y, c+z) for x, y, z in face]
                for face in square_faces(0, 1, height=w-c)]
        parts.append(object_xml(mesh, i))
        components.append(f'<component objectid="{i}"/>')
        config.append(f'<part id="{i}" subtype="modifier_part">'
                      f'<metadata key="name" value="seam{i}"/>'
                      f'<metadata key="precise_seam_type" value="precise_seam_{mode}"/></part>')
    config.append('</object><plate><metadata key="plater_id" value="1"/><model_instance>'
                  '<metadata key="object_id" value="99"/><metadata key="instance_id" value="0"/>'
                  '<metadata key="identify_id" value="1"/></model_instance></plate></config>')
    parts.append('<object id="99" type="model"><components>' +
                 ''.join(components) + '</components></object>')
    return build(path, faces, angle, parts=''.join(parts), config=''.join(config))


def cases():
    block = square_faces(-4, 4)
    narrow = [[(.5*x, y, z) for x, y, z in face] for face in block]
    frame = square_faces(-4, 4, (-2, 2))
    side = (-2, 3, 0, 1, 5, 2)
    for mode in ('center', 'left', 'right'):
        for angle in (0, 30, -40, -127.5):
            yield 'narrow', narrow, angle, [(mode, (-1, 3, 0, .5, 5, 2))], {}
            yield 'bend', block, angle, [(mode, (2, 1, 0, 5, 5, 2))], {}
        yield 'double', block, 0, [(mode, (-2, -5, 0, 1, 5, 2))], {}
        yield 'hole', frame, 0, [(mode, (-1, 1, 0, .5, 5, 2))], {}
        yield 'inner', block, 0, [(mode, side)], dict(wall_loops=3, only_one_wall_top=0,
                                                       only_one_wall_first_layer=0)
        yield 'priority', block, 0, [(mode, side), ('center', (3, 1, 0, 5, 3, 2))], {}
        yield 'height', block, 0, [(mode, (-2, 3, .5, 1, 5, 1.5))], {}
        for position in ('random', 'aligned_back', 'back', 'nearest'):
            yield position, block, 0, [(mode, side)], dict(seam_position=position)


def measure(orca, inspect, folder, repeats):
    base = json.loads(Path('examples/seams.json').read_text())
    model, fixture, profile = (folder/name for name in ('model.stl', 'placed.3mf', 'settings.json'))
    for name, faces, angle, boxes, extra in cases():
        save(model, faces)
        effective = project(fixture, faces, boxes, angle)
        opts = base | extra
        for mode in ('classic', 'arachne'):
            profile.write_text(json.dumps(opts | dict(wall_generator=mode)))
            cmd = [inspect, model, '--position-x=100', '--position-y=100',
                   f'--instance-rotation={effective}', '--profile', profile]
            flags = [f'--seam-{k}=' + ','.join(map(str, box)) for k, box in boxes]
            times, other, automatic = [], [], []
            delta = 0.
            errors = []
            for run in range(repeats):
                ref = reference(orca, fixture, mode, folder, overrides=opts, timings=other)
                order = [(cmd, automatic), (cmd+flags, times)]
                if run % 2:
                    order.reverse()
                for args, results in order:
                    t = time.perf_counter()
                    output = subprocess.run(args, check=True, capture_output=True, text=True)
                    results.append((time.perf_counter()-t)*1000)
                    rust = parse(output.stdout, False)
                    if len(rust) != 10 or len(ref) != 10:
                        raise ValueError(f"{name}: expected ten layers")
                    distances, _ = compare(rust, ref, name == 'inner')
                    if results is automatic:
                        before = sum(e <= .002 for e in distances)
                        continue
                    errors = distances if not errors else list(map(max, errors, distances))
                    roles = ['Outer wall', 'Inner wall'] if name == 'inner' else ['Outer wall']
                    for a, b in zip(rust, ref, strict=True):
                        for role in roles:
                            def values(layer):
                                return (*metrics([layer], role), filament([layer], role))
                            delta = max(delta, *(abs(x/y-1)*100 for x, y in zip(values(a), values(b))))
            yield dict(case=name, generator=mode, target=boxes[0][0], angle=angle,
                       loops=len(errors), automatic=before, matched=sum(e <= .002 for e in errors),
                       max_mm=max(errors), max_wall_pct=delta, automatic_ms=median(automatic),
                       precise_ms=median(times), orca_ms=median(other),
                       passed=int(max(errors) <= .002 and delta <= .5))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--csv', type=Path)
    parser.add_argument('--strict', action='store_true')
    parser.add_argument('--repeats', type=int, default=1)
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error('At least one run required')
    check_version(args.orca.resolve())
    with tempfile.TemporaryDirectory(dir='fixtures') as folder:
        rows = list(measure(args.orca.resolve(), args.inspect, Path(folder).resolve(), args.repeats))
    if args.csv:
        with args.csv.open('w', newline='') as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0].keys())
            out.writeheader()
            out.writerows(rows)
    failed = [r for r in rows if not r['passed']]
    for row in failed:
        print(row)
    print(f'{len(rows)-len(failed)}/{len(rows)} precise seam cases')
    for key in ('loops', 'automatic', 'matched'):
        print(key, sum(r[key] for r in rows))
    for key in ('automatic_ms', 'precise_ms', 'orca_ms'):
        print(key, median(r[key] for r in rows))
    if failed and args.strict:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
