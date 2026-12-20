"""Check single-tool filament wipes, retraction settings and homing against OrcaSlicer 2.5.4."""
import argparse
import csv
from itertools import product
import json
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from hook_backlog import newly_supported
from parking_benchmark import END
from pressure_hook_benchmark import FILAMENT, LAST, MACHINE, compare

TIQ2 = 'iQ/filament/Fiberthree PACF Pro P1 @iQ TiQ2 0.4 Nozzle'
TIQ8 = 'iQ/filament/Material4Print ABS Natur P1 @iQ TiQ8 0.4 Nozzle'
CREALITY = 'Creality/filament/CR-PETG @CR-M4 SE-all'
RE3D = 're3D/machine/fdm_re3D_common'
CUSTOM = 'Custom/machine/fdm_repetier_common'


def cases(args):
    if args.previous:
        for key in [MACHINE, END, FILAMENT, LAST]:
            for file, _, count in newly_supported(args, key):
                yield 'vendor', count, key, file, {}
    for relative in [0, 1]:
        for key, file in [(MACHINE, RE3D), (MACHINE, CUSTOM), (END, RE3D),
                          (FILAMENT, CREALITY), (LAST, CREALITY)]:
            yield 'mode', 0, key, file, dict(use_relative_e_distances=relative,
                                              cool_plate_temp_initial_layer=65,
                                              nozzle_temperature_initial_layer=236)
        for key, file in [(FILAMENT, TIQ2), (LAST, TIQ2), (FILAMENT, TIQ8)]:
            for x, y in [(160, 240), (260, 180)]:
                yield 'wipe', 0, key, file, dict(use_relative_e_distances=relative,
                    printable_area=f'0x0,{x}x0,{x}x{y},0x{y}', nozzle_temperature_initial_layer=215,
                    z_offset=0.1)
        for model, config in product(['food', 'food_double', 'food_switch'], [
            dict(retraction_length=0),
            dict(retraction_length=1.3, retraction_speed=12.5),
            dict(retraction_length=1.3, retraction_speed=41,
                 filament_retraction_length=2, filament_retraction_speed=56),
        ]):
            file = f'FELIX Printers/machine/fdm_felix_{model}_common'
            yield 'retract', 0, END, file, config | dict(use_relative_e_distances=relative)


def run(args):
    for case, count, key, file, options in cases(args):
        cfg = dict(use_relative_e_distances=1, disable_m73=1) | options
        if cfg['use_relative_e_distances']:
            cfg['layer_change_gcode'] = 'G92 E0'
        row = compare(args, key, file, cfg, comments=True, estimate=args.estimate, preamble=key == MACHINE)
        row.setdefault('preamble', '')
        lines, = json.loads(row['rust'])
        commands = [s.partition(';')[0].strip() for s in lines if not s.startswith(';')]
        moves = [s for s in commands if s.startswith('G1 ') and not s.startswith('G1 F')]
        homes = [s for s in commands if s.startswith('G28')]
        if file == CREALITY and lines != ['" "']:
            raise ValueError(('lost literal quotes', lines))
        if file.startswith('iQ/'):
            expected = 5 if key == LAST else 13 if 'TiQ8' in file else 7
            if len(moves) != expected or 'T1' in commands or any('X-23' in s for s in moves):
                raise ValueError(('wrong wipe path', lines))
            if key == FILAMENT and moves[-1] != 'G1 Z0':
                raise ValueError(('wrong return height', lines))
        if file.startswith('FELIX Printers/'):
            length = cfg.get('filament_retraction_length', cfg.get('retraction_length', 0.8))
            feed = cfg.get('filament_retraction_speed', cfg.get('retraction_speed', 30)) * 60
            suffix = ' S0' if 'switch' in file else ''
            if homes != ['G28 X', 'G28 Y'] or moves != [f'G1 E-{length:g} F{feed:g}{suffix}', 'G1 Z10 F1200']:
                raise ValueError(('wrong retraction or homing', file, cfg, commands))
        yield dict(case=case, declarations=count, movements=len(moves), homing=len(homes), **row)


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
    rows = list(run(args))
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print(len(rows), 'matching sequences,', sum(r['commands'] for r in rows), 'lines,',
          sum(r['movements'] for r in rows), 'moves,', sum(r['homing'] for r in rows), 'homing commands,',
          sum(r['declarations'] for r in rows), 'new declarations')
    errors = [abs(row['replay_error_pct']) for row in rows]
    print('Reference replay error (%) median', round(median(errors), 3), 'max', round(max(errors), 3))
