"""Verify Kobra first-layer purge and right-head Raise3D heating against OrcaSlicer 2.5.4."""
import argparse
import csv
from itertools import product
import json
from pathlib import Path
from statistics import median
import subprocess
from tempfile import TemporaryDirectory

from bridge_support_benchmark import check_version
from fixtures import write
from hook_backlog import newly_supported
from pressure_hook_benchmark import BEFORE, compare
from reference_suite import reference

KOBRA = 'Anycubic/machine/Anycubic Kobra S1 Max '
PRO = 'Raise3D/machine/Raise3D Pro3 0.4 nozzle (Right)'
PLUS = 'Raise3D/machine/Raise3D Pro3 Plus 0.4 nozzle (Right)'


def source(args, file):
    return json.loads((args.profiles / (file+'.json')).read_text(encoding='utf-8-sig'))[BEFORE]


def check_reset_conflict(args):
    with TemporaryDirectory() as tmp:
        fixture = Path('fixtures/cube.stl').resolve()
        cfg = {BEFORE: source(args, PRO), 'use_relative_e_distances': 0}
        try:
            reference(args.orca.resolve(), fixture, 'arachne', Path(tmp), raw=True, overrides=cfg)
        except ValueError as exc:
            if 'G92 E0' not in str(exc) or BEFORE not in str(exc):
                raise
        else:
            raise ValueError('expected OrcaSlicer to reject G92 E0 with absolute extrusion')
        profile = Path(tmp) / 'absolute.json'
        profile.write_text(json.dumps(cfg))
        run = subprocess.run([args.inspect, fixture, '--profile', profile], text=True, capture_output=True, timeout=60)
        if run.returncode != 1 or run.stdout or 'G92 E0' not in run.stderr:
            raise ValueError(('missing absolute extrusion conflict', run.stderr))
    print('Pro3 absolute extrusion conflict rejected by both slicers')


def cases(args):
    if args.previous:
        for file, _, n in newly_supported(args, BEFORE):
            yield 'vendor', file, n, {}, None
    for diameter, relative, flavor in product((0.25, 0.4, 0.6, 0.8), (0, 1), ('marlin2', 'klipper')):
        file = f'{KOBRA}{diameter} nozzle'
        yield 'purge', file, 0, dict(nozzle_diameter=diameter, use_relative_e_distances=relative,
                                     gcode_flavor=flavor), None
    file = KOBRA+'0.4 nozzle'
    for feed, offset in product((2400, 2700, 3000), (0, 10)):
        variant = source(args, file).replace('E0.6 F2400', f'E0.6 F{feed}').replace('X205', f'X{205+offset}')
        yield 'feed', file, 0, dict(gcode_flavor='klipper'), variant
    for file, relative in [(PRO, 1), (PLUS, 0), (PLUS, 1)]:
        for material, height in product(('PLA', 'PETG', 'ABS', 'TPU'), (0.15, 0.2, 0.28)):
            yield 'targets', file, 0, dict(filament_type=material, initial_layer_print_height=height,
                                           use_relative_e_distances=relative,
                                           nozzle_temperature_initial_layer=235, nozzle_temperature=215,
                                           cool_plate_temp_initial_layer=65, cool_plate_temp=45), None


def run(args):
    for case, file, n, params, variant in cases(args):
        cfg = dict(use_relative_e_distances=1, disable_m73=1, travel_speed=100, filament_type='PLA',
                   line_width=0.4, outer_wall_line_width=0.4, printable_area='0x0,400x0,400x400,0x400') | params
        if cfg['use_relative_e_distances'] and 'G92 E0' not in source(args, file):
            cfg['layer_change_gcode'] = 'G92 E0'
        with TemporaryDirectory() as tmp:
            fixture = Path(tmp)/'block.stl'
            write(fixture, 10, 18, height=1.8+cfg.get('initial_layer_print_height', 0.2))
            row = compare(args, BEFORE, file, cfg, comments=True, fixture=fixture, source_override=variant,
                          estimate=args.estimate, previous_estimate=args.previous_estimate)
        layers = json.loads(row['rust'])
        commands = [s.partition(';')[0].strip() for layer in layers for s in layer if not s.startswith(';')]
        moves = [line for line in commands if line.startswith('G1 ')]
        heaters = [line for line in commands if line.startswith(('M109 ', 'M140 '))]
        fans = [line for line in commands if line.startswith('M106 ')]
        if file.startswith(KOBRA):
            if any(layers[1:]) or len(moves) not in (10, 11) or moves[-1] != 'G1 Z0.5 F600':
                raise ValueError(('unexpected purge', file, cfg, layers))
        else:
            if moves or len(heaters) != 20 or any(line == 'T1' for line in commands):
                raise ValueError(('unexpected tool change or heater count', file, cfg, commands))
            if len(fans) != (10 if cfg['filament_type'] in ('PLA', 'PETG') else 0):
                raise ValueError(('unexpected fan count', file, cfg, commands))
        yield dict(case=case, declarations=n, movements=len(moves), heaters=len(heaters), fans=len(fans),
                   source_override=variant or '', **row)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--estimate', type=Path, default=Path('target/release/examples/estimate'))
    parser.add_argument('--previous-estimate', type=Path, help='replay identical reference files with a baseline build')
    parser.add_argument('--previous', type=Path, help='include all gains since this preset_check binary')
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    parser.add_argument('--csv', type=Path, required=True)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    check_reset_conflict(args)
    rows = list(run(args))
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print(len(rows), 'matching sequences,', sum(r['events'] for r in rows), 'events,',
          sum(r['declarations'] for r in rows), 'new declarations')
    for field in ('movements', 'heaters', 'fans', 'commands'):
        print(field, sum(row[field] for row in rows))
    for field in ('previous_error_pct', 'replay_error_pct'):
        errors = [abs(row[field]) for row in rows if field in row]
        if errors:
            print(field, 'median', round(median(errors), 3), 'max', round(max(errors), 3))
