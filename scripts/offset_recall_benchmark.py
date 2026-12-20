"""Check home offset recall, adaptive probe limits, RepRap calls and terminal parking against OrcaSlicer 2.5.4."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from hook_backlog import newly_supported
from parking_benchmark import END
from pressure_hook_benchmark import MACHINE, compare


def cases(args):
    if args.previous:
        for key in [MACHINE, END]:
            for file, _, n in newly_supported(args, key):
                yield 'vendor', key, n, file, {}
    for mode in (0, 1):
        for file in ['Dremel/machine/Dremel 3D20 0.4 nozzle', 'Dremel/machine/Dremel 3D45 0.4 nozzle',
                     'Flashforge/machine/fdm_adventurer4_common', 'Flashforge/machine/fdm_artemis_common',
                     'Flashforge/machine/Flashforge Guider 2s 0.4 nozzle',
                     'Anycubic/machine/Anycubic Kobra Max 0.4 nozzle', 'Goofoo/machine/Goofoo GP1 0.4 nozzle',
                     'Wanhao/machine/fdm_wanhao_d9_common', 'Eryone/machine/fdm_machine_eryone_ER20_common']:
            yield 'mode', MACHINE, 0, file, dict(use_relative_e_distances=mode,
                                               nozzle_temperature_initial_layer=235, cool_plate_temp_initial_layer=65)
        for k in (0, 0.042, 0.12):
            yield 'advance', MACHINE, 0, 'Flashforge/machine/fdm_adventurer3_common', dict(
                use_relative_e_distances=mode, pressure_advance=k)
        for margin in (0, 1.5, 5):
            for name in ('Construct 1 0.4 nozzle', 'Construct 1 XL 0.6 nozzle'):
                yield 'mesh', MACHINE, 0, 'CONSTRUCT3D/machine/'+name, dict(
                    use_relative_e_distances=mode, adaptive_bed_mesh_margin=margin,
                    bed_mesh_probe_distance='2,3', gcode_flavor='reprapfirmware')
        for length, extra in [(0.8, 0), (1.5, 0.25), (2, -0.5)]:
            yield 'restart', MACHINE, 0, 'FELIX Printers/machine/fdm_felix_food_common', dict(
                use_relative_e_distances=mode, retraction_length=length, retract_restart_extra=extra,
                initial_layer_speed=28, nozzle_diameter=0.6, filament_diameter=2.85)
        for material in ['PLA', 'PETG']:
            yield 'arguments', MACHINE, 0, 'Vivedino/machine/fdm_rrf_common', dict(
                use_relative_e_distances=mode, filament_type=material, nozzle_diameter=0.6,
                gcode_flavor='reprapfirmware', printable_area='0x0,240x0,240x160,0x160')
        for height in [2, 5, 7, 250]:
            yield 'height', END, 0, 'Meltingplot/machine/fdm_machine_common', dict(
                use_relative_e_distances=mode, printable_height=height, gcode_flavor='reprapfirmware')
        yield 'deselect', END, 0, 'CONSTRUCT3D/machine/Construct 1 XL 0.6 nozzle', dict(
            use_relative_e_distances=mode, gcode_flavor='reprapfirmware')
        yield 'reprime', END, 0, 'Lulzbot/machine/Lulzbot Taz 6 0.5 nozzle', dict(use_relative_e_distances=mode)


def run(args):
    for case, key, n, file, params in cases(args):
        cfg = dict(use_relative_e_distances=1, disable_m73=1, travel_speed=100,
                   line_width=0.4, outer_wall_line_width=0.4, printable_height=250) | params
        if cfg['use_relative_e_distances']:
            cfg['layer_change_gcode'] = 'G92 E0'
        row = compare(args, key, file, cfg, comments=True, preamble=key == MACHINE, estimate=args.estimate)
        row.setdefault('preamble', '')
        lines, = json.loads(row['rust'])
        commands = [s.partition(';')[0].strip() for s in lines if not s.startswith(';')]
        moves = [s for s in commands if s.split()[0] in ('G0', 'G1')]
        recalls = [s for s in commands if s.startswith('M132 ')]
        if file.startswith(('Flashforge/', 'Dremel/')) and (len(recalls) != 1 or
                commands.index('G28') > commands.index(recalls[0])):
            raise ValueError(('wrong recall', file, cfg, commands))
        if case == 'advance' and f"M900 K{cfg['pressure_advance']} T0" not in commands:
            raise ValueError(('wrong pressure advance', file, cfg, commands))
        if case == 'restart':
            amount = 2*cfg['retraction_length'] + cfg['retract_restart_extra'] + 0.5
            if f'G1 E{amount:g} F15' not in commands:
                raise ValueError(('wrong restart', file, cfg, commands))
        if case == 'height' and moves != [f"G1 Z{min(7, cfg['printable_height'])} F600"]:
            raise ValueError(('wrong clipped lift', file, cfg, commands))
        if case == 'arguments' and f'B"{cfg["filament_type"]}"' not in commands[-1]:
            raise ValueError(('wrong macro material', file, cfg, commands))
        if case == 'deselect' and commands[commands.index('T-1')+1:] != [
                'M104 S0', 'M104 S0', 'M140 S0', 'M107', 'M84']:
            raise ValueError(('wrong shutdown', file, commands))
        if case == 'reprime':
            block = commands[commands.index('G91')+1:commands.index('G90')]
            extrusion = [float(w[1:]) for cmd in block for w in cmd.split() if w.startswith('E')]
            if extrusion != [-1, -5, 6]:
                raise ValueError(('unbalanced retraction', file, commands))
        yield dict(case=case, declarations=n, movements=len(moves), recalls=len(recalls), **row)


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
