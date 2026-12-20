"""Compare complete vendor starts and paired leveling delays with OrcaSlicer 2.5.4."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from hook_backlog import newly_supported
from pressure_hook_benchmark import MACHINE, compare

ENDER = 'Creality/machine/Creality Ender-3 V2 Neo 0.4 nozzle'


def startup(args, file, relative, source=None, **options):
    cfg = dict(use_relative_e_distances=relative, disable_m73=1,
               machine_max_acceleration_extruding=600, machine_max_acceleration_retracting=1200,
               machine_max_acceleration_travel=1800, hot_plate_temp_initial_layer=67) | options
    if relative:
        cfg['layer_change_gcode'] = 'G92 E0'
    return compare(args, MACHINE, file, cfg, comments=True, preamble=True,
                   estimate=args.estimate, source_override=source)


def cases(args):
    if args.previous:
        for file, _, count in newly_supported(args, MACHINE):
            yield 'vendor', count, startup(args, file, 1), None
    for relative in (0, 1):
        for file in [ENDER, 'Prusa/machine/Prusa MINI 0.25 nozzle',
                     'Afinia/machine/fdm_machine_common',
                     'Wanhao/machine/fdm_wanhao_d9_mk1_common']:
            yield 'mode', 0, startup(args, file, relative), None
        # The motion, heaters and modes are identical within each pair.
        def probe(command):
            return startup(args, ENDER, relative, f'G28\n{command}\nG1 Z5 F300\nG1 X12 F600')

        baseline = probe('; G29')
        for command in ['G29', 'G29\nG29', 'G29\nM420 S1', 'M420 S1',
                        'M420 S0', 'M420 S1 Z3', 'BED_MESH_CALIBRATE']:
            yield 'delay', 0, probe(command), baseline
    for plate in ['Cool Plate', 'High Temp Plate', 'Textured PEI Plate']:
        file = 'Elegoo/machine/EN2SERIES/Elegoo Neptune 2 0.4 nozzle'
        yield 'plate', 0, startup(args, file, 1, curr_bed_type=plate,
                                  textured_plate_temp_initial_layer=61), None


def run(args):
    for case, count, row, control in cases(args):
        lines, = json.loads(row['rust'])
        commands = [s.partition(';')[0].strip() for s in lines]
        probes = commands.count('G29')
        row.update(case=case, declarations=count, probes=probes, orca_delta_s='', replay_delta_s='')
        if control:
            expected = 260 if probes else 0
            for key in ['orca', 'replay']:
                delta = row[key + '_s'] - control[key + '_s']
                if abs(delta - expected) > 0.001:
                    raise ValueError(('unexpected delay', key, commands, delta, expected))
                row[key + '_delta_s'] = round(delta, 6)
        yield row


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    parser.add_argument('--previous', type=Path, help='include all newly supported vendor startup scripts')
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
          sum(r['declarations'] for r in rows), 'new declarations')
    errors = [abs(row['replay_error_pct']) for row in rows]
    print('Reference replay error (%) median', round(median(errors), 3), 'max', round(max(errors), 3))
