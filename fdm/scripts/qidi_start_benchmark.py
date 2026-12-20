"""Compare first-layer purge paths, calibration strips and heater sequences with OrcaSlicer 2.5.4."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory

from bridge_support_benchmark import check_version
from fixtures import write
from hook_backlog import check, newly_supported
from parking_benchmark import END
from pressure_hook_benchmark import MACHINE, compare
from reference_suite import reference

X_COMMON = 'Qidi/machine/fdm_machine_x_common'


def canonical_variant(args):
    raw = json.loads((args.profiles / (X_COMMON+'.json')).read_text(encoding='utf-8-sig'))[MACHINE]
    # The plural name is a profile alias, not a script variable. Neither
    # slicer should silently repair the original while loading the profile.
    if list(check(args.check, [(MACHINE, json.dumps(raw))])) != ['inactive']:
        raise ValueError('unexpected acceptance of chamber_temperatures')
    with TemporaryDirectory() as tmp:
        try:
            reference(args.orca.resolve(), Path('fixtures/cube.stl').resolve(), 'arachne', Path(tmp),
                      raw=True, overrides={MACHINE: raw})
        except ValueError as exc:
            if 'Variable does not exist' not in str(exc) or '[chamber_temperatures]' not in str(exc):
                raise
        else:
            raise ValueError('expected rejection of chamber_temperatures by OrcaSlicer')
    return raw.replace('[chamber_temperatures]', '[chamber_temperature]')


def check_mutations(args):
    """Incomplete calibration, heater and parking scripts must stay inactive."""
    cases = []
    variants = {
        'Qidi/machine/Qidi Q2 0.4 nozzle': [
            ('M141 S[chamber_temperature]', 'M141 S40'),
            ('M140 S[bed_temperature_initial_layer_single]', 'M140 S70')],
        'Qidi/machine/Qidi Q2C 0.4 nozzle': [
            ('G1 X1 Z-0.300', 'G1 X1 Z-0.301'), ('G90\nM400', 'G90'), ('X153', 'X155'), ('G91', 'G90')],
        'Qidi/machine/Qidi X-Plus 4 0.4 nozzle': [('G4 P3000', 'G4 P1000')],
        'FELIX Printers/machine/fdm_felix_food_double_common': [
            ('M104 S{nozzle_temperature[0]} T1', 'M104 S180 T1')],
        'Creality/machine/Creality Ender-3 V4 0.4 nozzle': [
            ('G1 X4', 'G1 X5'), ('G91', 'G90'), ('M140 S0', ''), ('Z-0.300', 'Z-0.4'), ('E.3742', 'E.3743')],
        'Lulzbot/machine/Lulzbot Mini 1 0.5 nozzle': [('G1 E5', 'G1 E4')],
    }
    for file, edits in variants.items():
        key = END if file.startswith('Lulzbot/') else MACHINE
        raw = json.loads((args.profiles / (file+'.json')).read_text(encoding='utf-8-sig'))[key]
        for old, new in edits:
            if old not in raw:
                raise ValueError(('missing test fragment', file, old))
            cases.append((key, json.dumps(raw.replace(old, new))))
    for case, result in zip(cases, check(args.check, cases), strict=True):
        if result != 'inactive':
            raise ValueError(('unexpected mutation result', case, result))
    print(len(cases), 'mutations rejected')


def cases(args):
    if args.previous:
        for key in [MACHINE, END]:
            for file, _, n in newly_supported(args, key):
                yield 'vendor', key, n, file, {}
    for mode in (0, 1):
        for height, width, depth, diameter in [(0.15, 100, 100, 0.4), (0.2, 200, 200, 0.4), (0.28, 240, 300, 0.6)]:
            for name in ['fdm_q_common', 'fdm_qidi_x3_common', 'fdm_machine_x_common',
                         'Qidi Q1 Pro 0.4 nozzle', 'Qidi X-Plus 4 0.4 nozzle']:
                file = 'Qidi/machine/' + name
                yield 'corrected' if file == X_COMMON else 'bounds', MACHINE, 0, file, dict(
                    use_relative_e_distances=mode, initial_layer_print_height=height, nozzle_diameter=diameter,
                    printable_area=f'0x0,{width}x0,{width}x{depth},0x{depth}', chamber_temperature=38)
        for limit, speed, height in [(2, 60, 0.15), (12, 60, 0.2), (24, 125, 0.28)]:
            for file in ('Qidi/machine/Qidi Q2 0.4 nozzle', 'Qidi/machine/Qidi Q2C 0.4 nozzle',
                         'Creality/machine/Creality Ender-3 V4 0.4 nozzle'):
                yield 'flow', MACHINE, 0, file, dict(
                    use_relative_e_distances=mode, initial_layer_print_height=height,
                    nozzle_temperature_initial_layer=235, cool_plate_temp_initial_layer=65,
                    chamber_temperature=40, chamber_minimal_temperature=12,
                    filament_max_volumetric_speed=limit, outer_wall_speed=speed)
        for target in [0, 210]:
            for bed in [0, 55]:
                yield 'twin', MACHINE, 0, 'FELIX Printers/machine/fdm_felix_food_double_common', dict(
                    use_relative_e_distances=mode, nozzle_temperature=target, cool_plate_temp_initial_layer=bed,
                    retraction_length=1.5, retract_restart_extra=0.25, initial_layer_speed=28)
        yield 'home', MACHINE, 0, 'Anker/machine/fdm_marlin_common', dict(
            use_relative_e_distances=mode, nozzle_temperature_initial_layer=235, cool_plate_temp_initial_layer=65)
        yield 'reprime', END, 0, 'Lulzbot/machine/Lulzbot Mini 1 0.5 nozzle', dict(use_relative_e_distances=mode)


def run(args):
    corrected = canonical_variant(args)
    for case, key, n, file, params in cases(args):
        cfg = dict(use_relative_e_distances=1, disable_m73=1, travel_speed=100,
                   line_width=0.4, outer_wall_line_width=0.4, printable_height=250,
                   filament_max_volumetric_speed=12, outer_wall_speed=60) | params
        if cfg['use_relative_e_distances']:
            cfg['layer_change_gcode'] = 'G92 E0'
        height = cfg.get('initial_layer_print_height', 0.2)
        with TemporaryDirectory() as tmp:
            # Keep nine regular layers above the varying first layer.
            fixture = Path(tmp) / 'block.stl'
            write(fixture, 10, 18, height=1.8 + height)
            row = compare(args, key, file, cfg, comments=True, preamble=key == MACHINE, estimate=args.estimate,
                          fixture=fixture, source_override=corrected if case == 'corrected' else None)
        row.setdefault('preamble', '')
        lines, = json.loads(row['rust'])
        commands = [s.partition(';')[0].strip() for s in lines if not s.startswith(';')]
        moves = [s for s in commands if s.split()[0] in ('G0', 'G1')]
        if file.startswith('Qidi/'):
            strips = 2 if 'Qidi Q2' in file else 1
            if commands.count(f'G0 Z{height} F600') != strips or commands.count('G4 P3000') != 1:
                raise ValueError(('wrong purge height or pause', file, cfg, commands))
        if case == 'twin':
            targets = [cmd for cmd in commands if cmd.startswith(('M104 ', 'M190 '))]
            expected = ['M190 S55'] if cfg['cool_plate_temp_initial_layer'] else []
            if cfg['nozzle_temperature']:
                expected.extend(['M104 S210 T0', 'M104 S210 T1'])
            if targets != expected:
                raise ValueError(('wrong heater guards', file, cfg, commands))
        if case == 'reprime' and commands[4:7] != ['G92 E5', 'G1 X5 Y5 Z158 E0 F10000', 'G1 E5']:
            raise ValueError(('wrong reprime', file, commands))
        yield dict(case=case, declarations=n, movements=len(moves), **row)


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
    check_mutations(args)
    rows = list(run(args))
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print(len(rows), 'matching sequences,', sum(r['commands'] for r in rows), 'lines,',
          sum(r['movements'] for r in rows), 'moves,', sum(r['declarations'] for r in rows), 'new declarations')
    errors = [abs(row['replay_error_pct']) for row in rows]
    print('Reference replay error (%) median', round(median(errors), 3), 'max', round(max(errors), 3))
