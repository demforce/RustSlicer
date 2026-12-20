"""Compare the printer conditions in the 2.5.4 presets with Orca's own expression evaluator."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from preset_frequency import scan
from profile_info_benchmark import collect as collect_config
from reference_suite import reference


def cases():
    for model in ['PRINTER_MODEL_COREONE', 'PRINTER_MODEL_COREONE_L', 'MK4S']:
        for nozzle in [.25, .3, .4, .5, .6, .8]:
            for flow in ['', ' HF_NOZZLE']:
                yield model + ' printer' + flow, nozzle, False
    yield 'MK4S', .4, True
    yield 'PRINTER_VENDOR_PRUSA3D PRINTER_MODEL_MK3', .4, False
    yield 'MK4IS', .4, False
    yield 'PRINTER_MODEL_COREONE_S', .4, False


def compare_machine(opts, folder):
    # The reference CLI accepts model/variant only via a machine preset.
    values = dict(fan_direction='right', support_cooling_filter='1', cooling_filter_enabled='1',
                  support_multi_bed_types='1', single_extruder_multi_material='1', extruder_type=['Bowden'],
                  default_filament_colour=['#123456'], printer_technology='FFF',
                  default_nozzle_volume_type=['High Flow'], default_bed_type='High Temp Plate',
                  printer_variant='0.4', default_print_profile='Demo', default_filament_profile=['PLA'])
    ref_file, lib = folder/'machine.json', folder/'presets.json'
    machine = dict(values, nozzle_diameter=['0.4'], printer_model='Workshop', type='machine',
                   version='2.5.4.0', from_version='2.5.4.0', name='Machine')
    machine['from'] = 'system'
    ref_file.write_text(json.dumps(machine))
    lib.write_text(json.dumps([machine, dict(name='Demo', type='process'), dict(name='PLA', type='filament')]))
    hook = '; MACHINE '+' / '.join('{'+k+('[0]' if isinstance(v, list) else '')+'}' for k, v in values.items())
    fixture = Path('fixtures/cube.stl').resolve()
    ref = reference(opts.orca.resolve(), fixture, 'arachne', folder, raw=True,
                    overrides=dict(load_settings=ref_file, layer_change_gcode=hook))
    rust = subprocess.run([opts.inspect, fixture, '--preset-library', lib, '--printer-settings-id', 'Machine',
                           '--layer-change-gcode', hook], capture_output=True, text=True, check=True).stdout
    def messages(code):
        return [line for line in code.splitlines() if line.startswith('; MACHINE ')]
    if len(messages(ref)) != 10 or messages(rust) != messages(ref):
        raise ValueError('Different machine messages')
    actual, _ = collect_config(rust, False)
    expected, _ = collect_config(ref, False)
    for k in values:
        if actual[k] != expected[k]:
            raise ValueError(f'{k} differs: {actual[k]} vs {expected[k]}')
    print(len(values), 'config fields and 10 machine messages match')


def compare(opts, conditions, folder):
    fixture = Path('fixtures/cube.stl').resolve()
    # Only use the published, bounded boolean expressions. They are never
    # shell commands and the reference hook contains comment lines only.
    if len(conditions) != 42 or any(len(c) > 512 or any(ch in c for ch in '{}\r\n') for c in conditions):
        raise ValueError('Expected the 42 OrcaSlicer v2.5.4 printer expressions')
    hook = '\n'.join(f'; RULE {i} {{if {c}}}yes{{else}}no{{endif}}' for i, c in enumerate(conditions))
    for notes, nozzle, multi in cases():
        settings = dict(printer_notes=notes, nozzle_diameter=nozzle, single_extruder_multi_material=int(multi))
        (folder/'plate_1.gcode').unlink(missing_ok=True)
        code = reference(opts.orca.resolve(), fixture, 'arachne', folder, raw=True,
                         overrides=settings | dict(layer_change_gcode=hook))
        expected = [line for line in code.splitlines() if line.startswith('; RULE ')]
        if len(expected) != 10*len(conditions) or expected != expected[:len(conditions)]*10:
            raise ValueError('Unexpected or inconsistent results across layers')
        inputs = ''.join(json.dumps(settings | dict(compatible_printers_condition=c))+'\n' for c in conditions)
        result = subprocess.check_output([opts.check], input=inputs, text=True)
        for i, (rule, line) in enumerate(zip(conditions, result.splitlines(), strict=True)):
            data = json.loads(line)
            if 'error' in data or data["inactive"]:
                raise ValueError((rule, data))
            actual = 'no' if data['warnings'] else 'yes'
            yield dict(notes=notes, nozzle=nozzle, multi=multi, condition=rule,
                       rust=actual, orca=expected[i].split()[-1], match=expected[i] == f'; RULE {i} {actual}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('archive', type=Path)
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--csv', type=Path)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    expressions = set()

    def collect(vendor, group, row):
        if condition := row.get('compatible_printers_condition'):
            expressions.add(condition)

    scan(args.archive, collect)
    with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
        compare_machine(args, Path(tmp).resolve())
        rows = list(compare(args, sorted(expressions), Path(tmp).resolve()))
    if args.csv:
        with args.csv.open('w', newline='') as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0])
            out.writeheader()
            out.writerows(rows)
    failed = [r for r in rows if not r['match']]
    print(len(rows)-len(failed), '/', len(rows), 'matching decisions,', len(expressions), 'expressions,',
          len(set(r['condition'] for r in rows if r['orca'] == 'yes')), 'with positive controls')
    if failed:
        raise ValueError(failed[:2])
