"""Compare single-filament project fields, heater targets and preset overrides with OrcaSlicer 2.5.4."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from profile_info_benchmark import collect
from reference_suite import reference

CUBE = Path('fixtures/cube.stl').resolve()
BASE = {'from': 'system', 'from_version': '2.5.4.0', 'version': '2.5.4.0'}
VECTORS = ['filament_printable', 'filament_extruder_compatibility', 'filament_multi_colour',
           'filament_colour_type', 'filament_map', 'physical_extruder_map', 'filament_volume_map',
           'filament_nozzle_map', 'filament_self_index', 'upward_compatible_machine']
MODES = ['Auto For Flush', 'Auto For Match', 'Manual', 'Nozzle Manual']


def run(opts, folder, model, formula, mode, index):
    machine = BASE | dict(type='machine', name=model+' 0.4', nozzle_diameter=['0.4'],
                          printer_model=model, printer_variant='0.4',
                          upward_compatible_machine=['Next 0.4', 'XL'],
                          bed_temperature_formula=formula)
    source = folder/'machine.json'
    source.write_text(json.dumps(machine))
    # Orca's CLI can expose empty mapping vectors to macros during
    # nozzle-manual selection. Still compare its final config value.
    fields = [k+'[0]' for k in VECTORS if mode != 'Nozzle Manual' or k not in ('filament_nozzle_map','filament_map','filament_volume_map')]
    fields += ['upward_compatible_machine[1]', 'bed_temperature_formula', 'filament_map_mode',
               'bed_temperature_initial_layer_single', 'first_layer_bed_temperature[0]',
               'bed_temperature_initial_layer[0]', 'bed_temperature[0]', 'first_layer_temperature[0]',
               'nozzle_temperature_initial_layer[0]', 'nozzle_temperature[0]']
    template = '\n'.join('; VALUE '+k.replace('[','_').replace(']','')+' {'+k+'}' for k in fields)
    params = dict(filament_map_mode=mode, filament_map=1, filament_nozzle_map=0, physical_extruder_map=0,
                  filament_volume_map=0, filament_printable=1 if index % 2 else 3,
                  filament_extruder_compatibility=(index*9) % 32, filament_colour_type=str(index % 2),
                  filament_multi_colour='#ABCDEF #FF0000', layer_change_gcode=template,
                  curr_bed_type='Textured PEI Plate', textured_plate_temp_initial_layer=67,
                  textured_plate_temp=52, nozzle_temperature_initial_layer=215, nozzle_temperature=210)
    ref = reference(opts.orca.resolve(), CUBE, 'arachne', folder, raw=True, overrides=params | dict(load_settings=source))
    config = folder/'profile.json'
    config.write_text(json.dumps(params | dict(printer_model=model, filament_self_index=[1],
                     upward_compatible_machine=machine['upward_compatible_machine'], bed_temperature_formula=formula)))
    rust = subprocess.run([opts.inspect, CUBE, '--profile', config], text=True, capture_output=True, check=True).stdout
    expected, ref_messages = collect(ref, False)
    actual, messages = collect(rust, False)
    if messages != ref_messages or len(messages) != 10*len(fields):
        raise ValueError((mode, model, set(messages) ^ set(ref_messages)))
    for key in VECTORS+['bed_temperature_formula', 'filament_map_mode']:
        if expected.get(key) != actual.get(key):
            raise ValueError((mode, model, key, expected.get(key), actual.get(key)))
    for cmd in ('M190 S67', 'M140 S52'):
        if not all(any(s.split(';')[0].strip() == cmd for s in code.splitlines()) for code in (rust, ref)):
            raise ValueError((mode, model, cmd))
    return dict(model=model, mode=mode, formula=formula, messages=len(messages),
                checked_headers=len(VECTORS)+2, targets=2)



def compatibility(opts, folder, model, mode, mask):
    machine = BASE | dict(type='machine', name=model+' 0.4', nozzle_diameter=['0.4'],
                          printer_model=model, printer_variant='0.4')
    source = folder/'machine.json'
    source.write_text(json.dumps(machine))
    params = dict(filament_map_mode=mode, filament_map=1, filament_nozzle_map=0,
                  physical_extruder_map=0, filament_volume_map=0, filament_printable=mask)
    try:
        reference(opts.orca.resolve(), CUBE, 'arachne', folder, raw=True, overrides=params | dict(load_settings=source))
        expected = True
    except ValueError as exc:
        if 'Grouping error: PLA cannot be placed in the left nozzle' not in str(exc):
            raise
        expected = False
    config = folder/'profile.json'
    config.write_text(json.dumps(params | dict(printer_model=model)))
    result = subprocess.run([opts.inspect, CUBE, '--profile', config], text=True, capture_output=True)
    if result.returncode and ('filament_printable' not in result.stderr or result.stdout):
        raise ValueError(result.stderr)
    if expected != (result.returncode == 0):
        raise ValueError((mode, model, mask, result.stderr))
    return dict(model=model, mode=mode, mask=mask, orca=expected, rust=result.returncode == 0)


def columns(opts, folder):
    machine = BASE | dict(type='machine', name='Machine', printer_model='Workshop', printer_variant='0.4',
                          nozzle_diameter=['0.4'], nozzle_hrc='10', machine_max_speed_x=['500', '200'])
    material = BASE | dict(type='filament', name='PLA', filament_type=['PLA'], filament_id='F100',
                           filament_cost=['12'], nozzle_temperature=['213'])
    process = BASE | dict(type='process', name='Quality', wall_loops='2', top_shell_layers='4')
    paths = [folder/(item['type']+'.json') for item in (machine, material, process)]
    for path, item in zip(paths, (machine, material, process)):
        path.write_text(json.dumps(item))
    lib = folder/'library.json'
    lib.write_text(json.dumps([machine, material, process]))
    changes = dict(wall_loops=3, top_shell_layers=5, nozzle_hrc=55, machine_max_speed_x=310,
                   filament_cost=21, nozzle_temperature=235)
    ref = reference(opts.orca.resolve(), CUBE, 'arachne', folder, raw=True, overrides=changes |
                    dict(load_settings=str(paths[0])+';'+str(paths[2]), load_filaments=paths[1]))
    cfg = folder/'profile.json'
    cfg.write_text(json.dumps(changes | dict(printer_settings_id='Machine', filament_settings_id='PLA',
                                            print_settings_id='Quality')))
    sim = subprocess.run([opts.inspect, CUBE, '--profile', cfg, '--preset-library', lib],
                         text=True, capture_output=True, check=True).stdout
    for code in [ref, sim]:
        block, _ = collect(code, False)
        text = block['different_settings_to_system']
        values, = csv.reader([text], delimiter=';')
        if len(values) != 3:
            raise ValueError(text)
        for group, keys in zip(values, [('wall_loops', 'top_shell_layers'), ('filament_cost', 'nozzle_temperature'),
                                        ('machine_max_speed_x', 'nozzle_hrc')]):
            if set(group.split(';')).intersection(changes) != set(keys):
                raise ValueError((text, keys))
    print('6 edits in 3 matching columns')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--csv', type=Path, required=True)
    opts = parser.parse_args()
    check_version(opts.orca.resolve())
    data = []
    for model in ['Workshop', 'Bambu Lab P1S']:
        for formula in ['by_first_filament', 'by_highest_temp']:
            for mode in MODES:
                with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
                    data.append(run(opts, Path(tmp).resolve(), model, formula, mode, len(data)))
    with opts.csv.open('w', newline='') as stream:
        out = csv.DictWriter(stream, fieldnames=data[0])
        out.writeheader()
        out.writerows(data)
    for key in ['messages', 'checked_headers', 'targets']:
        print(key, sum(r[key] for r in data))
    with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
        columns(opts, Path(tmp).resolve())
    masks = []
    for model in ['Workshop', 'Bambu Lab P1S']:
        for mode in MODES:
            for mask in range(4):
                with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
                    masks.append(compatibility(opts, Path(tmp).resolve(), model, mode, mask))
    with opts.csv.with_suffix('.masks.csv').open('w', newline='') as stream:
        out = csv.DictWriter(stream, fieldnames=masks[0])
        out.writeheader()
        out.writerows(masks)
    print(len(masks), 'matching assignments,', sum(not m['orca'] for m in masks), 'rejected')
