"""Compare complete simulated machine shutdowns to OrcaSlicer 2.5.4."""
import argparse
import csv
from itertools import product
import json
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from hook_backlog import newly_supported
from pressure_hook_benchmark import compare

END = "machine_end_gcode"


def cases():
    # The cube is 2 mm tall. Exercise the top limit, the 10 mm margin,
    # the clipped Z lift and the final move to 60% of the machine height.
    for file in ['Sovol/machine/Sovol SV02 0.4 nozzle', 'Wanhao/machine/fdm_wanhao_common']:
        for height, speed in product([2, 3, 12, 13, 80, 250], [70, 123.5]):
            yield file, dict(printable_height=height, travel_speed=speed,
                             printable_area='0x0,230x0,230x210,0x210')
    for height in (2, 15, 250):
        yield 'Geeetech/machine/Geeetech A10 Pro 0.8 nozzle', dict(printable_height=height)
    for file in ['TwoTrees/machine/fdm_machine_common',
                 'Creality/machine/Creality Ender-3 V3 KE 0.2 nozzle',
                 'Anycubic/machine/Anycubic Kobra 3 Max 0.4 nozzle']:
        for relative in (0, 1):
            yield file, dict(use_relative_e_distances=relative)
    for file in [
        'Creality/machine/Creality CR-10 V3 0.6 nozzle',
        'Creality/machine/Creality Ender-5 Plus 0.4 nozzle',
        'Prusa/machine/fdm_machine_common_xl',
    ]:
        for height in (2, 250):
            yield file, dict(printable_height=height)
    for sequence in ('by object', 'by layer'):
        yield 'Creality/machine/Creality K2 0.4 nozzle', dict(print_sequence=sequence)
    for file in ['Elegoo/machine/fdm_elegoo_common', 'Qidi/machine/fdm_machine_common']:
        yield file, dict(use_relative_e_distances=0)
    for file in [
        'Geeetech/machine/Geeetech Thunder 0.8 nozzle',
        'SeeMeCNC/machine/SeeMeCNC_Artemis_0_7mm',
        'Wanhao France/machine/D12 300 PRO M2 MONO DUAL PoopTool 0.4 nozzle',
        'Flashforge/machine/Flashforge Creator 5 Pro 0.25 nozzle',
        'Creality/machine/Creality Sermoon V1 Pro 0.4 nozzle',
    ]:
        yield file, {}


def run(args):
    selected = [(file, params, 0) for file, params in cases()]
    if args.previous:
        for file, raw, count in newly_supported(args, END):
            params = dict(print_sequence='by object') if 'print_sequence' in raw else {}
            selected.append((file, params, count))
    for file, params, declarations in selected:
        # Keep the automatic progress pass from inserting M73 inside the
        # marked block. It is tested separately by export_benchmark.py.
        cfg = dict(use_relative_e_distances=1, printable_height=250, travel_speed=100, disable_m73=1) | params
        if cfg['use_relative_e_distances']:
            cfg['layer_change_gcode'] = 'G92 E0'
        row = compare(args, END, file, cfg, comments=True, estimate=args.estimate)
        row['new_declarations'] = declarations
        lines, = json.loads(row['rust'])
        row['lines'] = len(lines)
        commands = [line.split(';')[0].strip() for line in lines if not line.startswith(';')]
        row['commands'] = len(commands)
        row['movements'] = sum(line.startswith(('G0 ', 'G1 ', 'G2 ', 'G3 ')) for line in commands)
        row['homing'] = sum(line.split()[0] == 'G28' for line in commands)
        if params.get('print_sequence') == 'by layer':
            if commands != ['END_PRINT']:
                raise ValueError(('unexpected per-object parking', file, params))
        elif not row['movements'] and not row['homing']:
            raise ValueError(('missing parking move', file, params))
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
