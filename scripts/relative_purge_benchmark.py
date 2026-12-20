"""Compare complete factory starts, relative passes and mode restoration with OrcaSlicer 2.5.4."""
import argparse
import csv
from itertools import product
import json
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from hook_backlog import newly_supported
from pressure_hook_benchmark import MACHINE, compare


def cases(args):
    if args.previous:
        for file, _, n in newly_supported(args, MACHINE):
            yield 'vendor', n, file, {}
    for mode in (0, 1):
        for model, (ymin, ymax) in product(['SV06 ACE', 'SV06 Plus ACE'], [(0, 180), (-20, 220), (0, 300)]):
            area = f'0x{ymin},320x{ymin},320x{ymax},0x{ymax}'
            yield 'bed', 0, f'Sovol/machine/Sovol {model} 0.4 nozzle', dict(
                printable_area=area, use_relative_e_distances=mode)
        for width, diameter in product([0, 0.44, '120%'], [1.75, 2.85]):
            yield 'width', 0, 'Artillery/machine/Artillery Sidewinder X2 0.4 nozzle', dict(
                line_width=width, filament_diameter=diameter, use_relative_e_distances=mode)
        for file in ['Sovol/machine/Sovol SV08 0.2 nozzle', 'Sovol/machine/Sovol SV07 0.4 nozzle',
                     'Sovol/machine/Sovol SV06 0.4 High-Speed nozzle', 'MagicMaker/machine/MM hj SK 0.4 nozzle',
                     'FlyingBear/machine/fdm_klipper_common', 'Goofoo/machine/Goofoo TurboM 0.4 nozzle',
                     'Artillery/machine/Artillery Genius Pro 0.4 nozzle']:
            yield 'mode', 0, file, dict(use_relative_e_distances=mode, nozzle_temperature_initial_layer=235,
                                         cool_plate_temp_initial_layer=65)


def run(args):
    for case, n, file, params in cases(args):
        cfg = dict(use_relative_e_distances=1, disable_m73=1, printer_structure='i3',
                   travel_speed=100, line_width=0.4, outer_wall_line_width=0.4) | params
        if cfg['use_relative_e_distances']:
            cfg['layer_change_gcode'] = 'G92 E0'
        row = compare(args, MACHINE, file, cfg, comments=True, preamble=True, estimate=args.estimate)
        lines, = json.loads(row['rust'])
        commands = [s.partition(';')[0].strip() for s in lines if not s.startswith(';')]
        moves = [s.split() for s in commands if s.split()[0] in ('G0', 'G1')
                 and any(word[0] in 'XYZE' for word in s.split()[1:])]
        if case == 'width':
            expect = f"M900 W{cfg['line_width']} H0.2 D{cfg['filament_diameter']}"
            if commands[commands.index(expect)+1] != 'M200 D0':
                raise ValueError(('wrong advance parameters', file, cfg, commands))
        passes = []
        if file.startswith('Sovol/'):
            if commands[commands.index('G91')+1] != 'M83' or commands[-1] != 'M400':
                raise ValueError(('wrong relative mode', file, commands))
            passes = [float(words[1][1:]) for words in moves if words[1].startswith('X') and words[2].startswith('E')]
            if len(passes) != 6 or passes != [passes[0]*sign for sign in [1, 1, -1, -1, 1, 1]]:
                raise ValueError(('unbalanced passes', file, passes))
            if case == 'bed':
                ymax = int(cfg['printable_area'].split('x')[-1])
                if passes[0] != float(format(ymax / 6, ".6g")):
                    raise ValueError(('wrong extent', file, cfg, passes))
        row.update(orca_delta_s='', replay_delta_s='')
        if file.startswith('Goofoo/'):
            # Change only the separators on the travel line. Some G-code
            # readers ignore the whole move if the space is not ASCII.
            raw = json.loads((args.profiles / (file+'.json')).read_text(encoding='utf-8-sig'))[MACHINE]
            control = compare(args, MACHINE, file, cfg, comments=True, preamble=True, estimate=args.estimate,
                              source_override=raw.replace('\u00a0', ' '))
            baseline, = json.loads(control['rust'])
            if baseline == lines or baseline != [s.replace('\u00a0', ' ') for s in lines]:
                raise ValueError(('wrong travel separators', file, cfg))
            row.update(orca_delta_s=row['orca_s']-control['orca_s'],
                       replay_delta_s=row['replay_s']-control['replay_s'])
            # Require the same sign and an effect within ten milliseconds.
            if row['orca_delta_s'] <= 0 or abs(row['replay_delta_s'] - row['orca_delta_s']) >= 0.010:
                raise ValueError(('unexpected change in duration', file, cfg, row['orca_delta_s'], row['replay_delta_s']))
        yield dict(case=case, declarations=n, movements=len(moves), passes=json.dumps(passes), **row)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--estimate', type=Path, default=Path('target/release/examples/estimate'))
    parser.add_argument('--previous', type=Path, help='include all gains since this preset_check binary')
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    parser.add_argument('--csv', type=Path, required=True)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    rows = list(run(args))
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print(len(rows), 'matching sequences,', sum(r['commands'] for r in rows), 'lines,',
          sum(r['movements'] for r in rows), 'moves,', sum(r['declarations'] for r in rows), 'new declarations')
    errors = [abs(row['replay_error_pct']) for row in rows]
    print('Reference replay error (%) median', round(median(errors), 3), 'max', round(max(errors), 3))
    print('Goofoo time differences (s)', [(r['orca_delta_s'], r['replay_delta_s'])
                                          for r in rows if r['orca_delta_s'] != ''])
