"""Verify planar arc purges, adaptive leveling and forwarded camera moves on a ten-layer cube."""
import argparse
import csv
from itertools import product
import json
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from hook_backlog import newly_supported
from pressure_hook_benchmark import MACHINE, compare

PHOTO = 'time_lapse_gcode'
DELTA = 'SeeMeCNC/machine/SeeMeCNC_Artemis_0_4mm'
WANHAO = 'Wanhao France/machine/D12 230 PRO M2 DIRECT 0.4 nozzle'


def check(args, key, file, relative=1, source=None, **options):
    cfg = dict(use_relative_e_distances=relative, disable_m73=1, printer_structure='i3') | options
    if relative:
        cfg['layer_change_gcode'] = 'G92 E0'
    row = compare(args, key, file, cfg, comments=True, preamble=key == MACHINE,
                  source_override=source, estimate=args.estimate)
    row.setdefault('preamble', '')
    commands = [[line.partition(';')[0].strip() for line in group] for group in json.loads(row['rust'])]
    row.update(arcs=sum(line.startswith(('G2 ', 'G3 ')) for group in commands for line in group),
               captures=sum(group.count('M5001 P15') for group in commands),
               orca_delta_s='', replay_delta_s='')
    if key == PHOTO:
        # The wrapped moves belong to the camera firmware. They must
        # stay together and must not be interpreted as model extrusion.
        counts = [sum(line.startswith('M5001 ') for line in group) for group in commands]
        expected = [0] * 10 if options.get('print_sequence') == 'by object' else [0] + [7] * 9
        if counts != expected or row['captures'] != sum(expected) // 7:
            raise ValueError(('unexpected capture', file, counts))
    return row


def cases(args):
    if args.previous:
        for key in [MACHINE, PHOTO]:
            for file, _, count in newly_supported(args, key):
                yield 'vendor', count, check(args, key, file)
    for relative, width in product([0, 1], [200, 300]):
        row = check(args, MACHINE, WANHAO, relative, printable_area=f'0x0,{width}x0,{width}x200,0x200')
        lines, = json.loads(row['rust'])
        for x in [width//2 - 20, width//2 + 20]:
            if sum(line.startswith(f'G1 X{x} ') for line in lines) != 2:
                raise ValueError(('purge position', width, x))
        yield 'adaptive', 0, row
    for name in ['Hi', 'SPARKX i7']:
        file = f'Creality/machine/Creality {name} 0.2 nozzle'
        raw = json.loads((args.profiles / (file+'.json')).read_text(encoding='utf-8-sig'))[PHOTO]
        # An unconditional marker also makes a skipped branch measurable.
        source = 'M117 CAMERA {layer_num}\n' + (raw[0] if isinstance(raw, list) else raw)
        for order in ['by layer', 'by object']:
            yield 'camera', 0, check(args, PHOTO, file, source=source, print_sequence=order)
    for relative in [0, 1]:
        prefix = 'G90\nG28\nM109 S220\nG92 E0\nG1 X50 Y100 Z0.3 F2400\n'
        suffix = ' E4 F600\nG92 E0'
        chord = check(args, MACHINE, DELTA, relative, prefix + 'G1 X150 Y100' + suffix)
        yield 'chord', 0, chord
        for direction in ['G2', 'G3']:
            last = 0
            for radius in [100, 50, -100]:
                source = prefix + f'{direction} X150 Y100 R{radius}' + suffix
                arc = check(args, MACHINE, DELTA, relative, source)
                for key in ['orca', 'replay']:
                    arc[key+'_delta_s'] = round(arc[key+'_s'] - chord[key+'_s'], 6)
                if (arc['arcs'] != 1 or min(arc['orca_delta_s'], arc['replay_delta_s']) <= last
                        or abs(arc['orca_delta_s'] - arc['replay_delta_s']) > 0.1):
                    raise ValueError(('arc vs chord', direction, radius, arc['orca_delta_s'], arc['replay_delta_s']))
                last = max(arc['orca_delta_s'], arc['replay_delta_s'])
                yield 'sweep', 0, arc


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    parser.add_argument('--previous', type=Path, help='include all gains since this preset_check binary')
    parser.add_argument('--estimate', type=Path, default=Path('target/release/examples/estimate'))
    parser.add_argument('--csv', type=Path, required=True)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    rows = [dict(case=name, declarations=n, **row) for name, n, row in cases(args)]
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print(len(rows), 'matching sequences,', sum(r['commands'] for r in rows), 'lines,',
          sum(r['declarations'] for r in rows), 'new declarations')
    errors = [abs(row['replay_error_pct']) for row in rows]
    print('Reference replay error (%) median', round(median(errors), 3), 'max', round(max(errors), 3))
