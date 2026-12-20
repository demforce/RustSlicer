"""Compare vendor parking sequences and the duration of explicit motion against OrcaSlicer 2.5.4."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from hook_backlog import newly_supported
from parking_benchmark import END
from pressure_hook_benchmark import compare


def cases(args):
    if args.previous:
        for file, _, count in newly_supported(args, END):
            yield 'vendor', count, file, {}
    for length in [1, 5]:
        yield 'absolute', 0, 'Flashforge/machine/fdm_adventurer3_common', dict(
            use_relative_e_distances=0, retraction_length=length)
    for model in ['Q2', 'X-Smart 5', 'X-Plus 4']:
        for height in [2, 4, 5, 6, 250]:
            yield 'lift', 0, f'Qidi/machine/Qidi {model} 0.4 nozzle', dict(printable_height=height)
    for height in [2, 3, 250]:
        yield 'optional_z', 0, 'Anycubic/machine/Anycubic Kobra 0.4 nozzle', dict(
            travel_speed=123.5, printable_height=height)
    for name in ['0.1 DETAIL @MK3S', '0.2 QUALITY @MK3S', 'Standard']:
        yield 'current', 0, 'Prusa/machine/Prusa MK3S 0.25 nozzle', dict(print_settings_id=name)
    for model in ['Dremel/machine/Dremel 3D40', 'FLSun/machine/FLSun Q5',
                  'Volumic/machine/EXO42 (0.4 nozzle)', 'Anycubic/machine/Anycubic Kobra 2 Neo',
                  'Prusa/machine/Prusa CORE One MMU3', 'Flashforge/machine/Flashforge Guider 2s',
                  'Artillery/machine/Artillery M1 Pro']:
        file = model if model.endswith(')') else model + ' 0.4 nozzle'
        for relative in [0, 1]:
            yield 'mode', 0, file, dict(use_relative_e_distances=relative)


# These words have no physical trajectory or dwell assigned in GCodeProcessor.
# Control copies retain G28, explicit E/XYZ motion, speeds and all waits.
FIRMWARE = {'G27 P2', 'G162 Z F600', 'G162 X Y F2000', 'G162 Z F1800', 'M132 X Y A B',
            'M132 X Y Z A', 'M652', 'M18 S180', 'M18 S36000', 'M702',
            'SET_PRINT_MAIN_STATUS MAIN_STATUS=print_end', 'DISABLE_BOX_HEATER',
            'DISABLE_ALL_SENSOR', 'BUFFER_MONITORING ENABLE=0', 'UNLOAD_FILAMENT T=[current_extruder]'}


def run(args):
    for case, count, file, options in cases(args):
        cfg = dict(use_relative_e_distances=1, disable_m73=1, printable_height=250,
                   travel_speed=100) | options
        if cfg['use_relative_e_distances']:
            cfg['layer_change_gcode'] = 'G92 E0'
        row = compare(args, END, file, cfg, comments=True, estimate=args.estimate)
        lines, = json.loads(row['rust'])
        commands = [s.partition(';')[0].strip() for s in lines if not s.startswith(';')]
        moves = [s for s in commands if s.startswith(('G0 ', 'G1 ')) and s != 'G1 F12000']
        if case == 'current' and ('M907 E538' in commands) != ('@MK3S' in cfg['print_settings_id']):
            raise ValueError(('wrong motor current', file, cfg, lines))
        if case == 'optional_z' and (' Z' in moves[1]) != (cfg['printable_height'] > 2):
            raise ValueError(('wrong Z limit', file, cfg, lines))
        if file.startswith('Qidi/') and commands.count('UNLOAD_FILAMENT T=0') != 1:
            raise ValueError(('wrong filament', file, commands))
        source = json.loads((args.profiles / (file+'.json')).read_text(encoding='utf-8-sig'))[END]
        if isinstance(source, list):
            source, = source
        kept = [s for s in source.splitlines() if s.partition(';')[0].strip() not in FIRMWARE]
        control = {}
        if len(kept) != len(source.splitlines()):
            control = compare(args, END, file, cfg, comments=True, estimate=args.estimate,
                              source_override='\n'.join(kept))
            if any(row[key] != control[key] for key in ['orca_s', 'replay_s']):
                raise ValueError(('unexpected duration change', file, cfg, row, control))
        yield dict(case=case, declarations=count, movements=len(moves),
                   control_orca_s=control.get('orca_s', ''), control_replay_s=control.get('replay_s', ''), **row)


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
          sum(r['movements'] for r in rows), 'moves,', sum(r['declarations'] for r in rows), 'new declarations,',
          sum(bool(r['control_orca_s']) for r in rows), 'duration controls')
    errors = [abs(row['replay_error_pct']) for row in rows]
    print('Reference replay error (%) median', round(median(errors), 3), 'max', round(max(errors), 3))
