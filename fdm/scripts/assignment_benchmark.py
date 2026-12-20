"""Check single-tool selectors, legacy migration and fan bounds against OrcaSlicer 2.5.4."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from reference_suite import reference

CUBE = Path('fixtures/cube.stl').resolve()
BASE = {'from': 'system', 'from_version': '2.5.4.0', 'version': '2.5.4.0', 'name': 'Sample'}
MODEL = ['outer_wall_filament_id', 'inner_wall_filament_id', 'sparse_infill_filament_id',
         'internal_solid_filament_id', 'top_surface_filament_id', 'bottom_surface_filament_id']
KEYS = MODEL + ['support_filament', 'support_interface_filament', 'support_interface_not_for_body']
HOOK = '; SLOTS ' + ' '.join('{' + key + '}' for key in KEYS)


def cases():
    yield 'defaults', {}
    yield 'object', {'extruder': 1}
    yield 'override', {'extruder': 1, 'inner_wall_filament_id': 2, 'top_surface_filament_id': 0}
    yield 'separate', {'support_filament': 1, 'support_interface_filament': 1,
                       'support_interface_not_for_body': 0}
    for key in KEYS[:-1]:
        for index in [1, 2]:
            yield f'{key}-{index}', {key: index}
    for index in [1, 2]:
        yield f'legacy-{index}', {k: index for k in [
            'wall_filament', 'inner_wall_filament', 'sparse_infill_filament', 'solid_infill_filament',
            'top_solid_infill_filament', 'bottom_solid_infill_filament', 'support_material_extruder',
            'support_material_interface_extruder']}


def compare(args, path, case, values):
    profile = path / 'profile.json'
    profile.write_text(json.dumps(values | {'layer_change_gcode': HOOK}))
    sim = subprocess.check_output([args.inspect, CUBE, '--profile', profile], text=True,
                                  stderr=subprocess.PIPE)
    overrides = values
    if case.startswith('legacy'):
        file = path / 'process.json'
        file.write_text(json.dumps(BASE | {'type': 'process'} | {k: str(v) for k, v in values.items()}))
        overrides = {'load_settings': file}
    ref = reference(args.orca.resolve(), CUBE, 'arachne', path, raw=True,
                    overrides=overrides | {'layer_change_gcode': HOOK})

    def read(data):
        lines = data.splitlines()
        block = dict(line[2:].split(' = ', 1) for line in lines if line.startswith('; ') and ' = ' in line)
        return [s for s in lines if s.startswith('; SLOTS ')], {k: block[k] for k in KEYS if k in block}

    messages, settings = read(sim)
    expected, config = read(ref)
    if len(messages) != 10 or messages != expected or any(config.get(k) != v for k, v in settings.items()):
        raise ValueError((case, messages[:1], expected[:1], settings, config))
    if values and not settings:
        raise ValueError(f'No selectors exported for {case}')
    return dict(case=case, rust=messages[0], orca=expected[0], checks=len(messages), fields=len(settings))


def fan_cases(args):
    for key, invalid in [('complete_print_exhaust_fan_speed', 255),
                         ('during_print_exhaust_fan_speed', 255), ('fan_max_speed', 1000)]:
        for active in (0, 1):
            for value in (0, 100, invalid):
                with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
                    path = Path(tmp).resolve()
                    file = path / 'filament.json'
                    data = BASE | {'type': 'filament', 'filament_type': ['PLA'], key: [str(value)],
                                   'activate_air_filtration': [str(active)]}
                    file.write_text(json.dumps(data))
                    params = dict(load_filaments=file, support_air_filtration=1)
                    try:
                        reference(args.orca.resolve(), CUBE, 'arachne', path, overrides=params, raw=True)
                        expected = True
                    except ValueError as exc:
                        if f'{key}: {value} not in range [0, 100]' not in str(exc):
                            raise
                        expected = False
                    request = json.dumps({'filament_settings_id': 'Sample', 'support_air_filtration': 1})
                    reply = json.loads(subprocess.check_output([args.check, file], input=request,
                                                               text=True))
                    error = reply.get('error', '')
                    if expected != (not error) or (error and (key not in error or str(value) not in error)):
                        raise ValueError((data, error, expected))
                    yield dict(key=key, value=value, enabled=active, rust=not error, orca=expected)


def save(path, records):
    with path.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=records[0])
        writer.writeheader()
        writer.writerows(records)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--csv', type=Path, required=True)
    opts = parser.parse_args()
    check_version(opts.orca.resolve())
    rows = []
    for case, values in cases():
        with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
            rows.append(compare(opts, Path(tmp).resolve(), case, values))
    save(opts.csv, rows)
    print(len(rows), 'cases', sum(r['checks'] for r in rows), 'layer messages',
          sum(r['fields'] for r in rows), 'configuration entries')
    fans = list(fan_cases(opts))
    save(opts.csv.with_suffix('.fans.csv'), fans)
    print(len(fans), 'fan checks', sum(not r['rust'] for r in fans), 'rejected')
