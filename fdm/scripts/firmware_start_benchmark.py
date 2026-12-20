"""Check firmware-dependent startup strokes and the transition to the first layer in OrcaSlicer 2.5.4."""
import argparse
import csv
from itertools import product
import json
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory

from bridge_support_benchmark import check_version
from fixtures import write
from hook_backlog import newly_supported
from pressure_hook_benchmark import MACHINE, compare

MK3 = 'Prusa/machine/Prusa MK3S 0.25 nozzle'
SIDEWINDER = 'Artillery/machine/Artillery Sidewinder X1 0.4 nozzle'
QIDI = 'Qidi/machine/Qidi X-CF Pro 0.4 nozzle'
TIQ = 'iQ/machine/iQ TiQ2 0.25 nozzle'


def cases(args):
    if args.previous:
        for file, _, count in newly_supported(args, MACHINE):
            yield 'vendor', count, file, {}, None
    for relative in (0, 1):
        for file in [TIQ, 'Chuanying/machine/fdm_klipper_common', 'Chuanying/machine/fdm_x1_common',
                     'Chuanying/machine/Chuanying X1 0.8 Nozzle', 'Chuanying/machine/Chuanying X1 0.25 Nozzle',
                     'Flashforge/machine/Flashforge Adventurer 5M 0.25 Nozzle',
                     'Anycubic/machine/Anycubic Chiron 0.4 nozzle', 'Geeetech/machine/Geeetech Thunder 0.2 nozzle',
                     'M3D/machine/M3D Enabler D7500 0.4 nozzle', 'Pragostroj/machine/fdm_machine_common',
                     'Qidi/machine/Qidi X-Plus 0.4 nozzle', 'Qidi/machine/Qidi X-Max 0.4 nozzle']:
            yield 'mode', 0, file, dict(use_relative_e_distances=relative, cool_plate_temp_initial_layer=66,
                                        nozzle_temperature_initial_layer=235), None
        for distance in [3, 12.5, 19]:
            source = json.loads((args.profiles / (QIDI+'.json')).read_text(encoding='utf-8-sig'))[MACHINE]
            yield 'origin', 0, QIDI, dict(use_relative_e_distances=relative), source.replace('E-19', f'E-{distance:g}')
        source = json.loads((args.profiles / (TIQ+'.json')).read_text(encoding='utf-8-sig'))[MACHINE]
        yield 'brush', 0, TIQ, dict(use_relative_e_distances=relative), source.replace('X-19', 'X-12').replace('F9000', 'F7250')
    for height in [0.05, 0.075, 0.2]:
        layers = dict(layer_height=height, initial_layer_print_height=height)
        yield 'flow', 0, SIDEWINDER, layers, None
        for diameter, name in product([0.25, 0.6], ['Prusament PA11 Black', 'Generic PLA']):
            yield 'flow', 0, MK3, layers | dict(nozzle_diameter=diameter, filament_settings_id=name), None


def run(args, folder):
    fixture = folder / 'cube.stl'
    for case, count, file, options, source in cases(args):
        cfg = dict(use_relative_e_distances=1, disable_m73=1) | options
        if cfg['use_relative_e_distances']:
            cfg['layer_change_gcode'] = 'G92 E0'
        height = cfg.get('layer_height', 0.2)
        write(fixture, 10, 18, height=10*height)

        def evaluate(script):
            return compare(args, MACHINE, file, cfg, comments=True, preamble=True,
                           source_override=script, estimate=args.estimate, fixture=fixture)

        row = evaluate(source)
        lines, = json.loads(row['rust'])
        commands = [s.partition(';')[0].strip() for s in lines if not s.startswith(';')]
        moves = [s for s in commands if s.startswith(('G0 ', 'G1 '))
                 and any(word.startswith(('X', 'Y', 'Z', 'E')) for word in s.split()[1:])]
        if case == 'flow':
            if commands[-1] != ('M221 S100' if height < 0.075 else 'M221 S95'):
                raise ValueError(('wrong flow', file, cfg, commands))
            if file == MK3:
                pa11 = 'Prusament PA11' in cfg['filament_settings_id']
                expected = 'G1 X100 E9 F1000' if pa11 else 'G1 X100 E12.5 F1000'
                lift = 'G1 Z0.3 F720' if pa11 else 'G1 Z0.2 F720'
                if moves[0] != lift or moves[-1] != expected or f"M862.1 P{cfg['nozzle_diameter']}" not in commands:
                    raise ValueError(('wrong MK3S purge', file, cfg, commands))
        if case == 'brush' and (len(moves) != 8 or 'G1 X-12 Y1 F7250' not in commands):
            raise ValueError(('wrong brush', file, cfg, commands))
        row.update(orca_delta_s='', replay_delta_s='')
        if case == 'origin':
            # Suppress the negative origin only. All other words, including
            # the absolute purge target E0, are identical in both runs.
            control = evaluate('\n'.join('G92 E0' if s.startswith('G92 E-') else s for s in source.splitlines()))
            baseline, = json.loads(control['rust'])
            if sum(s.startswith('G92 E-') for s in lines) != 1 or baseline != [
                    'G92 E0' if s.startswith('G92 E-') else s for s in lines]:
                raise ValueError(('unexpected changes in origin control', file, cfg, lines, baseline))
            row.update(orca_delta_s=row['orca_s']-control['orca_s'], replay_delta_s=row['replay_s']-control['replay_s'])
            if row['replay_delta_s'] <= 0 or abs(row['orca_delta_s'] - row['replay_delta_s']) > 0.005:
                raise ValueError(('unexpected purge time', file, cfg, row))
        yield dict(case=case, declarations=count, movements=len(moves), **row)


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
    with TemporaryDirectory() as tmp:
        rows = list(run(args, Path(tmp)))
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print(len(rows), 'matching sequences,', sum(r['commands'] for r in rows), 'lines,',
          sum(r['movements'] for r in rows), 'moves,', sum(r['declarations'] for r in rows), 'new declarations')
    errors = [abs(row['replay_error_pct']) for row in rows]
    print('Reference replay error (%) median', round(median(errors), 3), 'max', round(max(errors), 3))
    print('Maximum difference in origin effect (s)',
          max(abs(r['orca_delta_s']-r['replay_delta_s']) for r in rows if r['case']=='origin'))
