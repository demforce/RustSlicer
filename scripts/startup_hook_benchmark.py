"""Check linear startup moves and the exact mode handoff against OrcaSlicer 2.5.4."""
import argparse
import csv
from itertools import product
import json
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from hook_backlog import newly_supported
from pressure_hook_benchmark import MACHINE, compare


def cases():
    for file, relative in product([
        'Creality/machine/Creality K1 (0.4 nozzle)',
        'Creality/machine/Creality K2 0.2 nozzle',
        'Creality/machine/Creality Hi 0.2 nozzle',
        'Flashforge/machine/Flashforge Guider4 0.4 nozzle',
        'Flashforge/machine/Flashforge Guider4 0.25 nozzle',
        'Ratrig/machine/RatRig V-Core 4 IDEX 300 COPY MODE 0.4 nozzle',
        'Ratrig/machine/RatRig V-Core 4 IDEX 300 MIRROR MODE 0.4 nozzle',
        'BIQU/machine/fdm_biqu_common',
        'Creality/machine/Creality Ender-2 Pro 0.4 nozzle',
        'Creality/machine/Creality CR-10 0.4 nozzle',
        'Creality/machine/Creality Ender-3 V3 SE 0.2 nozzle',
        'Geeetech/machine/Geeetech A10 Pro 0.2 nozzle',
        'Geeetech/machine/Geeetech A20 0.2 nozzle',
        'Volumic/machine/SH65 (0.4 nozzle)',
        'Flashforge/machine/Flashforge AD5X 0.4 nozzle',
    ], [0, 1]):
        yield file, dict(use_relative_e_distances=relative, nozzle_temperature_initial_layer=235,
                         cool_plate_temp_initial_layer=65), 0
    for limit in (2, 12, 24):
        yield 'Flashforge/machine/Flashforge Creator 5 Pro 0.25 nozzle', dict(filament_max_volumetric_speed=limit), 0
    for file, speed in product(['Anycubic/machine/Anycubic Kobra 0.4 nozzle',
                                'CoLiDo/machine/CoLiDo 160 V2 0.4 nozzle',
                                'Kingroon/machine/Kingroon KP3S 3.0 0.4 nozzle'], [75, 120]):
        yield file, dict(travel_speed=speed, machine_max_acceleration_extruding=600,
                         machine_max_acceleration_retracting=1200, machine_max_acceleration_travel=1800), 0


def run(args):
    selected = list(cases())
    if args.previous:
        selected.extend((file, {}, n) for file, _, n in newly_supported(args, MACHINE))
    for file, params, declarations in selected:
        cfg = dict(use_relative_e_distances=1, disable_m73=1, travel_speed=100,
                   line_width=0.4, outer_wall_line_width=0.4, outer_wall_speed=60,
                   filament_max_volumetric_speed=12) | params
        if file.startswith('Meltingplot/'):
            cfg['gcode_flavor'] = 'reprapfirmware'
        if file.startswith('LONGER/'):
            cfg['gcode_flavor'] = 'klipper'
        if cfg['use_relative_e_distances']:
            cfg['layer_change_gcode'] = 'G92 E0'
        row = compare(args, MACHINE, file, cfg, comments=True, estimate=args.estimate, preamble=True)
        lines, = json.loads(row['rust'])
        commands = [line.partition(';')[0].strip() for line in lines if not line.startswith(';')]
        movements = [line for line in commands if line.split()[0] in ('G0', 'G1', 'G2', 'G3')]
        if any(cmd in ('IDEX_COPY', 'IDEX_MIRROR') for cmd in commands):
            if len(commands) != 3 or commands[0] != 'G28' or not commands[2].startswith('START_PRINT '):
                raise ValueError(('unexpected IDEX startup', file, commands))
        elif commands[-3:] == ['G28', 'G90', 'T0']:
            if commands[:4] != ['M107', f"M190 S{cfg.get('cool_plate_temp_initial_layer', 55)}",
                                f"M104 T0 S{cfg.get('nozzle_temperature_initial_layer', 220)}",
                                f"M109 T0 S{cfg.get('nozzle_temperature_initial_layer', 220)}"]:
                raise ValueError(('unexpected heater sequence', file, commands))
        elif commands[-2:] == ['G28', 'G92 E0'] and not movements:
            if commands[:2] != [f"M190 S{cfg.get('cool_plate_temp_initial_layer', 55)}",
                                f"M109 S{cfg.get('nozzle_temperature_initial_layer', 220)}"]:
                raise ValueError(('unexpected Repetier startup', file, commands))
        elif commands[:2] == ['M104 S0', 'M190 S0'] and not movements:
            if len(commands) != 3 or not commands[2].startswith('M98 P"start_print.g" A'):
                raise ValueError(('unexpected RepRap startup', file, commands))
        elif commands[0] == 'M4899 T3':
            if commands != ['M4899 T3', 'M104 S150', 'M190 S55', 'M109 S220', 'G28']:
                raise ValueError(('unexpected Anker startup', file, commands))
        elif commands[-1] == 'DRAW_LINE_ONLY':
            if commands[4:6] != ['G28', 'NOZZLE_WIPE'] or commands[-3:-1] != ['M140 S55', 'M109 S220']:
                raise ValueError(('unexpected wipe and reheat', file, commands))
        elif commands[-1] == 'M98 P"0:/sys/meltingplot/print_start"':
            if commands[0] != 'M140 P0 S55' or commands[-3:-1] != ['M83', 'G90'] or not commands[1].startswith('G10 P0 '):
                raise ValueError(('unexpected RepRap tool setup', file, commands))
        elif commands[0] == 'START_PRINT_PREPARE BED_TEMP=55':
            if len(commands) != 5 or commands[-1] != 'START_PRIME_LINES TRAVEL_SPEED=100':
                raise ValueError(('unexpected LONGER startup', file, commands))
        elif not movements:
            raise ValueError(('missing start moves', file, params))
        row.update(new_declarations=declarations, lines=len(lines), commands=len(commands),
                   movements=len(movements), homing=commands.count('G28'),
                   extrusion_words=sum(any(word.startswith('E') for word in move.split()) for move in movements))
        yield row


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--estimate', type=Path, default=Path('target/release/examples/estimate'))
    parser.add_argument('--previous', type=Path, help='also test all gains since this preset_check binary')
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    parser.add_argument('--csv', type=Path, required=True)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    rows = list(run(args))
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print(len(rows), 'matching sequences,', len({r['file'] for r in rows}), 'files,',
          sum(r['lines'] for r in rows), 'lines,', sum(r['movements'] for r in rows), 'moves,',
          sum(r['new_declarations'] for r in rows), 'new declarations')
    errors = [abs(row['replay_error_pct']) for row in rows]
    print('Reference replay error (%) median', round(median(errors), 3), 'max', round(max(errors), 3))
