"""Compare the slice from old option names with one using Orca's normalized settings."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import tempfile

from assignment_benchmark import BASE, CUBE
from bridge_support_benchmark import check_version
from reference_suite import reference

TARGETS = {
    'support_material_angle': 'support_angle',
    'support_material_enforce_layers': 'enforce_support_layers',
    'timelapse_no_toolhead': 'timelapse_type',
    'rotate_solid_infill_direction': 'solid_infill_rotate_template',
    'sparse_infill_anchor': 'infill_anchor',
    'sparse_infill_anchor_max': 'infill_anchor_max',
    'thumbnail_size': 'thumbnails',
    'top_one_wall_type': 'only_one_wall_top',
    'initial_layer_flow_ratio': 'bottom_solid_infill_flow_ratio',
    'wall_infill_order': 'wall_sequence',
    'bridge_fan_speed': 'overhang_fan_speed',
    'cooling': 'slow_down_for_layer_cooling',
    'chamber_temperatures': 'chamber_temperature',
}


def cases():
    yield 'process', dict(support_material_angle='43', support_material_enforce_layers='2',
                          timelapse_no_toolhead='1', rotate_solid_infill_direction='1',
                          sparse_infill_anchor='230%', sparse_infill_anchor_max='7',
                          thumbnail_size='110x110', top_one_wall_type='all', initial_layer_flow_ratio='1.02')
    yield 'process', dict(rotate_solid_infill_direction='0', sparse_infill_anchor='2,5')
    for order in ['infill/outer wall/inner wall', 'infill/inner wall/outer wall',
                  'inner wall/outer wall/infill', 'outer wall/inner wall/infill',
                  'inner-outer-inner wall/infill']:
        yield 'process', {'wall_infill_order': order}
    yield 'filament', dict(bridge_fan_speed=['68'], cooling=['0'], chamber_temperatures=['45'])


def compare(args, path, kind, options):
    file = path / 'legacy.json'
    file.write_text(json.dumps(BASE | {'type': kind} | options))
    switch = 'load_filaments' if kind == 'filament' else 'load_settings'
    ref = reference(args.orca.resolve(), CUBE, 'arachne', path, raw=True, overrides={switch: file})
    config = dict(s[2:].split(' = ', 1) for s in ref.splitlines() if s.startswith('; ') and ' = ' in s)
    normalized = {TARGETS[k]: config[TARGETS[k]] for k in options}

    def simulate(data):
        profile = path / 'profile.json'
        profile.write_text(json.dumps({'wall_loops': 3, 'sparse_infill_density': '20%'} | data))
        return subprocess.check_output([args.inspect, CUBE, '--profile', profile], stderr=subprocess.PIPE)

    if simulate(options) != simulate(normalized):
        raise ValueError((options, normalized))
    for k, v in options.items():
        yield dict(kind=kind, old=k, original=v, current=TARGETS[k], orca=normalized[TARGETS[k]], identical=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--csv', type=Path, required=True)
    opts = parser.parse_args()
    check_version(opts.orca.resolve())
    rows = []
    for kind, values in cases():
        with tempfile.TemporaryDirectory(dir='fixtures') as folder:
            rows.extend(compare(opts, Path(folder).resolve(), kind, values))
    with opts.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print(len({r['old'] for r in rows}), 'keys', len(rows), 'values', len(list(cases())), 'slices')
