"""Compare heater macros, homing and conditional Vyper parking with OrcaSlicer 2.5.4."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory

from bridge_support_benchmark import check_version
from hook_backlog import check, newly_supported
from parking_benchmark import END
from pressure_hook_benchmark import MACHINE, compare
from reference_suite import reference

LONGER = 'LONGER/machine/fdm_machine_common'
DELTA = 'DeltaMaker/machine/fdm_machine_common'
VYPER = 'Anycubic/machine/Anycubic Vyper 0.4 nozzle'
BLOCKS = 'Blocks/machine/fdm_machine_common'


def verify_bad_variable(args):
    raw = json.loads((args.profiles / (BLOCKS+'.json')).read_text(encoding='utf-8-sig'))[MACHINE]
    if list(check(args.check, [(MACHINE, json.dumps(raw))])) != ['inactive']:
        raise ValueError('unexpected acceptance of nozzle_temperature_inital_layer')
    with TemporaryDirectory() as tmp:
        try:
            reference(args.orca.resolve(), Path('fixtures/cube.stl').resolve(), 'arachne', Path(tmp),
                      raw=True, overrides={MACHINE: raw})
        except ValueError as exc:
            if 'Variable does not exist' not in str(exc) or '[nozzle_temperature_inital_layer]' not in str(exc):
                raise
        else:
            raise ValueError('expected rejection of nozzle_temperature_inital_layer by OrcaSlicer')
    print('Blocks misspelling rejected by both parsers')


def cases(args):
    if args.previous:
        for key in [MACHINE, END]:
            for file, _, n in newly_supported(args, key):
                yield 'vendor', key, n, file, {}
    for mode in (0, 1):
        for model in ('Pro', 'Plus'):
            for temp in (55, 76, 105):
                yield 'wipe', MACHINE, 0, f'Artillery/machine/Artillery Sidewinder X3 {model} 0.4 nozzle', dict(
                    use_relative_e_distances=mode, nozzle_temperature_initial_layer=235,
                    cool_plate_temp_initial_layer=65, temperature_vitrification=temp)
        for family in ('mbl', 'chx'):
            for delta in (-221, -220, -12, 0, 20):
                yield 'standby', MACHINE, 0, 'Meltingplot/machine/fdm_machine_meltingplot_'+family, dict(
                    use_relative_e_distances=mode, standby_temperature_delta=delta,
                    cool_plate_temp_initial_layer=60)
        for speed in (60, 123.5, 250):
            yield 'travel', MACHINE, 0, LONGER, dict(use_relative_e_distances=mode, travel_speed=speed,
                                                    nozzle_temperature_initial_layer=215)
        for target in (190, 245):
            yield 'home', MACHINE, 0, DELTA, dict(use_relative_e_distances=mode,
                                                 nozzle_temperature_initial_layer=target)
        for height, offset in ((2, 0), (3, 0), (20, -0.1), (32, 0), (250, 0.15)):
            yield 'lift', END, 0, VYPER, dict(use_relative_e_distances=mode, printable_height=height,
                                             z_offset=offset)


def run(args):
    for case, key, n, file, params in cases(args):
        cfg = dict(use_relative_e_distances=1, disable_m73=1, travel_speed=100, printable_height=250,
                   line_width=0.4, outer_wall_line_width=0.4, nozzle_temperature_initial_layer=220,
                   cool_plate_temp_initial_layer=55) | params
        if file.startswith('Meltingplot/'):
            cfg['gcode_flavor'] = 'reprapfirmware'
        elif file == LONGER:
            cfg['gcode_flavor'] = 'klipper'
        if cfg['use_relative_e_distances']:
            cfg['layer_change_gcode'] = 'G92 E0'
        row = compare(args, key, file, cfg, comments=True, preamble=key == MACHINE,
                      startup_heaters=key == MACHINE, estimate=args.estimate)
        row.setdefault('preamble', '')
        row.setdefault('automatic_heaters', '')
        lines, = json.loads(row['rust'])
        commands = [s.partition(';')[0].strip() for s in lines if not s.startswith(';')]
        moves = [s for s in commands if s.startswith(('G0 ', 'G1 '))]
        if key == MACHINE:
            expected = ['M190 S55'] if file == DELTA else []
            if json.loads(row['automatic_heaters']) != expected:
                raise ValueError(('unexpected preheat', file, cfg, row))
        if case == 'wipe' and commands[3:7] != [
                f"M109 S{cfg['temperature_vitrification']}", 'G28', 'NOZZLE_WIPE', 'M140 S65']:
            raise ValueError(('wrong wipe temperature', file, cfg, commands))
        if case == 'standby':
            targets = f"R{220 + cfg['standby_temperature_delta']} S220"
            tools = ['G10 P0 '+targets] if file.endswith('_mbl') else ['G10 P0 S220', 'M568 P0 '+targets+' A2']
            if commands != ['M140 P0 S60', *tools, 'M83', 'G90', 'M98 P"0:/sys/meltingplot/print_start"']:
                raise ValueError(('wrong standby', file, cfg, commands))
        if case == 'travel' and sum(s.endswith(f"TRAVEL_SPEED={cfg['travel_speed']}") for s in commands) != 3:
            raise ValueError(('wrong travel speed', file, cfg, commands))
        if file == DELTA and (commands.count('G28') != 2 or commands[-3:] != ['G91', 'G1 Z-40 F4000', 'G90']):
            raise ValueError(('wrong Z mode', file, cfg, commands))
        if case == 'lift':
            height = cfg['printable_height']
            lift = 'G1' if height == 2 else f"G1 Z{min(32, height) + cfg['z_offset']:g}"
            if commands[2] != lift or commands[-2:] != ['G1 X0 Y200 F3000', 'M84']:
                raise ValueError(('wrong lift', file, cfg, commands))
        # Firmware macros have no body in the exported text. Test their
        # contribution separately from motion estimation on the rest of the job.
        control = {}
        if file == LONGER or file.startswith('Meltingplot/'):
            control = compare(args, key, file, cfg, comments=True, estimate=args.estimate,
                              source_override='M117 CONTROL')
            if any(row[k] != control[k] for k in ('orca_s', 'replay_s')):
                raise ValueError(('unexpected duration change', file, cfg, row, control))
        yield dict(case=case, declarations=n, movements=len(moves),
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
    verify_bad_variable(args)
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
