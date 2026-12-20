"""Compare expanded vendor comments, thermal zones and printer arguments with OrcaSlicer 2.5.4."""
import argparse
import csv
from itertools import product
import json
from pathlib import Path

from bridge_support_benchmark import check_version
from pressure_hook_benchmark import AFTER, BEFORE, FILAMENT, MACHINE, compare

FINISH = 'machine_end_gcode'


def cases():
    for path in ['OrcaFilamentLibrary/filament/addnorth/BBL/addnorth PLA E-PLA',
                 'Afinia/filament/fdm_filament_pla', 'Afinia/filament/fdm_filament_common']:
        for temp, filtration in product([35, 46, 55, 60], [0, 1]):
            yield FILAMENT, path, dict(cool_plate_temp=temp, cool_plate_temp_initial_layer=temp,
                                       support_air_filtration=1, activate_air_filtration=filtration,
                                       during_print_exhaust_fan_speed=50)
    for name in ['rPETG @0.8', 'rPP @0.8', 'rPP @1.75']:
        yield FILAMENT, f're3D/filament/re3D {name} nozzle', {}
    yield AFTER, 'Goofoo/machine/Goofoo GP1 0.4 nozzle', {}
    yield BEFORE, 'Vivedino/machine/Xplorer Single 0.4 nozzle', {}
    for temp in (55, 71):
        yield BEFORE, 'Elegoo/machine/EN4SERIES/Elegoo Neptune 4 Pro 0.4 nozzle', dict(cool_plate_temp_initial_layer=temp)
    for x, y in product((400, 810, 1000), (400, 805, 1000)):
        yield AFTER, 'Elegoo/machine/EOSGIGA/Elegoo OrangeStorm Giga 0.4 nozzle', dict(
            printable_area=f'0x0,{x}x0,{x}x{y},0x{y}')
    for percent in (0, 50, 72, 100):
        yield MACHINE, 'Anycubic/machine/Anycubic Kobra S1 Max 0.25 nozzle', dict(additional_cooling_fan_speed=percent)
    for material in ['PLA', 'PETG', 'PA-CF']:
        yield MACHINE, 'Ginger Additive/machine/fdm_machine_common', dict(filament_type=material)
        yield MACHINE, 'Printcepts/machine/BabyBelt Pro 0.4 nozzle', dict(filament_type=material,
                                                                          hot_plate_temp_initial_layer=65)
    for name, mode in product(['fdm_lh_common', 'fdm_lh_mmu_common'], ['Fine Quiet', 'Regular']):
        yield MACHINE, 'LH/machine/'+name, dict(print_settings_id=mode)
    yield MACHINE, 'Ginger Additive/machine/Ginger_G1_common', {}
    yield MACHINE, 'CoLiDo/machine/CoLiDo DIY 4.0 0.4 nozzle', dict(initial_layer_speed=23)
    yield MACHINE, 'RH3D/machine/fdm_machine_common', dict(notes='Material-2')
    yield MACHINE, 'Kingroon/machine/Kingroon KP3S PRO V2 0.4 nozzle', dict(layer_change_gcode='G92 E0')
    yield MACHINE, 'SecKit/machine/fdm_klipper_common', dict(use_relative_e_distances=0)
    for path in ['LONGER/machine/fdm_machine_common', 'Vivedino/machine/fdm_rrf_common',
                 'LH/machine/fdm_lh_mmu_common', 'OpenEYE/machine/OpenEYE Peacock V2 0.4 nozzle',
                 'Anycubic/machine/Anycubic Kobra S1 Max 0.25 nozzle',
                 'Anycubic/machine/Anycubic Kobra X 0.4 nozzle', 'Custom/machine/fdm_repetier_common']:
        yield FINISH, path, dict(use_relative_e_distances=0)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--csv', type=Path, required=True)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    rows = []
    for case in cases():
        result = compare(args, *case, comments=True)
        result['lines'] = result.pop('commands')
        result['commands'] = sum(not line.startswith(';') for group in json.loads(result['rust']) for line in group)
        rows.append(result)
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print(len(rows), 'matching sequences,', sum(r['events'] for r in rows), 'events,',
          sum(r['lines'] for r in rows), 'lines,', sum(r['commands'] for r in rows), 'commands')
