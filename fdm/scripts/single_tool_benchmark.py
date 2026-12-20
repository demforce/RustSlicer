"""Compare explicit manual assignments directly with the OrcaSlicer v2.5.4 CLI."""
import argparse
import csv
import json
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

from compare_reference import parse
from reference_suite import reference
from wall_benchmark import check


def run(args, name, diameters, index):
    fixture = Path('fixtures', name + '.stl').resolve()
    offsets = ['0x0', '2x-3']
    profile = dict(nozzle_diameter=diameters, extruder_offset=offsets, filament_map=[index],
                   filament_map_mode='Manual', bridge_line_width=0.4)
    reference_args = {k: ','.join(map(str, v)) if isinstance(v, list) else v for k, v in profile.items()}
    rt, ot = [], []
    previous = None
    with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
        folder = Path(tmp).resolve()
        source = folder / 'profile.json'
        source.write_text(json.dumps(profile))
        for _ in range(args.repeats):
            other = reference(args.orca.resolve(), fixture, 'arachne', folder, timings=ot,
                              overrides=reference_args, raw=True)
            if (f'; filament_map = {index}' not in other.splitlines()
                    or '; filament_map_mode = Manual' not in other.splitlines()):
                raise ValueError('OrcaSlicer reassigned the filament')
            start = time.perf_counter()
            ours = subprocess.run([args.inspect, fixture, '--profile', source, '--position-x', '86', '--position-y', '86', '--wall-generator', 'arachne'],
                                  text=True, capture_output=True, check=True).stdout
            rt.append(1000 * (time.perf_counter() - start))
            if previous is not None and ours != previous:
                raise ValueError('Unstable simulation')
            previous = ours
            if f'; filament_map = {index} / 2 physical_extruder_id = {index-1}' not in ours.splitlines():
                raise ValueError('Unexpected Rust tool')
            rust, orca = parse(ours, False), parse(other, True)
            (rw, rd, re), (ow, od, oe) = check(name, 'arachne', rust, orca)
            # Orca places in the middle of its 200 mm bed. Place the Rust cube
            # at the same position. Preserve tool offsets on both.
            if name == 'cube':
                delta = max(abs(x - y) for a, b in zip(rust, orca, strict=True)
                            for x, y in zip(a.bounds(), b.bounds(), strict=True))
                if delta > .011:
                    raise ValueError((index, rust[0].bounds(), orca[0].bounds()))
            else:
                delta = None
    return dict(model=name, diameters=json.dumps(diameters), tool=index, offset=offsets[index-1],
                max_xy_error=delta, rust_width=rw, orca_width=ow, rust_length=rd, orca_length=od,
                rust_filament=re, orca_filament=oe, rust_ms=statistics.median(rt), orca_ms=statistics.median(ot))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--repeats', type=int, default=3)
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error('Expected at least one repetition')
    rows = [run(args, name, diameters, i)
            for name in ('cube', 'bracket', 'slot')
            for diameters in ([0.4, 0.4], [0.4, 0.6], [0.6, 0.4]) for i in (1, 2)]
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print(len(rows), 'passed')
    for key in ('width', 'length', 'filament'):
        print(key, 'max abs delta', max(abs(r['rust_' + key] - r['orca_' + key]) for r in rows))
    for key in ('rust_ms', 'orca_ms'):
        print(key, 'median', statistics.median(r[key] for r in rows))
