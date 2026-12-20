"""Compare one-turn parking arcs and initial filament hooks with OrcaSlicer 2.5.4."""
import argparse
import csv
from itertools import product
import json
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from hook_backlog import newly_supported
from parking_benchmark import END
from pressure_hook_benchmark import FILAMENT, compare

BENFAB = 'BenFab/machine/fdm_klipper_common'
SPARKX = 'Creality/machine/Creality SPARKX i7 0.2 nozzle'
MATERIAL = 'Creality/filament/CR-PLA Carbon @Ender-3 V3 Plus-all'
QIDI = 'Qidi/machine/fdm_q_common'


def check(args, key, file, source=None, **options):
    cfg = dict(use_relative_e_distances=1, disable_m73=1, layer_change_gcode='G92 E0',
               printable_height=250, travel_speed=100) | options
    row = compare(args, key, file, cfg, comments=True, source_override=source, estimate=args.estimate)
    lines, = json.loads(row['rust'])
    moves = [line for line in lines if line.startswith(('G0 ', 'G1 ', 'G2 ', 'G3 '))]
    row.update(movements=len(moves), turns=sum(line.startswith(('G2 ', 'G3 ')) for line in moves),
               orca_delta_s='', replay_delta_s='')
    if key == FILAMENT and (moves or 'M104 S' + str(cfg.get('nozzle_temperature_initial_layer', 220)) not in lines):
        raise ValueError(('unexpected first filament sequence', file, lines))
    return row


def cases(args):
    if args.previous:
        for key in [END, FILAMENT]:
            for file, raw, count in newly_supported(args, key):
                # The first-filament temperature assertion applies to the
                # guarded Creality turn, not unrelated later wipe profiles.
                if key == FILAMENT and 'G2 Z{layer_z' not in raw:
                    continue
                yield 'vendor', count, check(args, key, file)
    for offset, hop in product([-0.05, 0, 0.12], [0, 0.4]):
        for order in ['by layer', 'by object']:
            row = check(args, END, SPARKX, z_offset=offset, z_hop=hop, print_sequence=order)
            if row['turns'] != 1 or row['movements'] != 3 + int(order == 'by object'):
                raise ValueError(('unexpected parking', row))
            yield 'position', 0, row
        source = 'M117 Z {position[2]} {layer_z}\n' + json.loads(
            (args.profiles / (MATERIAL + '.json')).read_text(encoding='utf-8-sig'))[FILAMENT][0]
        yield 'filament', 0, check(args, FILAMENT, MATERIAL, source, z_offset=offset, z_hop=hop,
                                   nozzle_temperature_initial_layer=225 if hop else 215)
    # Orca's legacy alias rounds the machine height before integer
    # division. Check both the conditional result and the two operands.
    guard = json.loads((args.profiles / (QIDI + '.json')).read_text(encoding='utf-8-sig'))[END]
    source = 'M117 LIMITS {printable_height} {max_print_height} {max_print_height/2}\n' + guard
    for height in [3, 4, 5, 5.49, 5.5, 5.75, 6, 251]:
        yield 'guard', 0, check(args, END, QIDI, source, printable_height=height)
    # Force a stop on both sides to isolate the time contributed by one
    # helical move relative to a straight lift to the same final height.
    for dz in [0.5, 3]:
        z = f'Z{{max_layer_z+{dz}}} F600'
        straight = check(args, END, BENFAB, f'M400\nG1 {z}\nM400')
        yield 'straight', 0, straight
        for direction, center in product(['G2', 'G3'], ['I1 J0', 'I0 J1 P1', 'I0.86 J0.86 P1']):
            arc = check(args, END, BENFAB, f'M400\n{direction} {center} {z}\nM400')
            for engine in ['orca', 'replay']:
                arc[engine + '_delta_s'] = round(arc[engine + '_s'] - straight[engine + '_s'], 6)
            if (arc['turns'] != 1 or min(arc['orca_delta_s'], arc['replay_delta_s']) <= 0
                    or abs(arc['orca_delta_s'] - arc['replay_delta_s']) > 0.02):
                raise ValueError(('invalid helical move', arc))
            yield 'helix', 0, arc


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
    rows = [dict(case=name, declarations=count, **row) for name, count, row in cases(args)]
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print(len(rows), 'matching sequences,', sum(r['turns'] for r in rows), 'turns,',
          sum(r['declarations'] for r in rows), 'new declarations')
    errors = [abs(row['replay_error_pct']) for row in rows]
    print('Reference replay error (%) median', round(median(errors), 3), 'max', round(max(errors), 3))
    print('Largest difference in added time (s)',
          round(max(abs(r['orca_delta_s'] - r['replay_delta_s']) for r in rows if r['case'] == 'helix'), 6))
