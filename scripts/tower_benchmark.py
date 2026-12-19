"""Compare the effective single-filament tower flag and profile with OrcaSlicer 2.5.4.

The Rust output contains a footprint estimate, not the tower's extrusion paths.
"""
import argparse
import csv
import json
from pathlib import Path
import re
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from reference_suite import reference

BASE = dict(extruder_clearance_radius=30, extruder_clearance_height_to_rod=60,
            extruder_clearance_height_to_lid=101, extruder_clearance_dist_to_rod=41,
            wipe_tower_x=20, wipe_tower_y=40, wipe_tower_extra_rib_length=9,
            wipe_tower_rotation_angle=45, prime_tower_width=38, wipe_tower_cone_angle=21,
            wipe_tower_rib_width=6, prime_tower_brim_width=-1)
CUBE = Path('fixtures/cube.stl').resolve()


def cases():
    for method in ('type1', 'type2'):
        for wall in ('rectangle', 'rib', 'cone'):
            for enabled, smooth, wrapping in [(0, 0, 0), (1, 0, 0), (1, 1, 0), (1, 0, 1), (1, 1, 1)]:
                fields = BASE | dict(enable_prime_tower=enabled, wipe_tower_type=method, wipe_tower_wall_type=wall)
                yield fields, dict(enable_wrapping_detection=wrapping, timelapse_type=smooth,
                                   use_relative_e_distances=1, layer_change_gcode='G92 E0')


def compare(opts, folder, fields, context):
    profile = folder / 'profile.json'
    profile.write_text(json.dumps(fields | context))
    result = subprocess.run([opts.inspect, CUBE, '--profile', profile], text=True, capture_output=True, check=True)
    ref = reference(opts.orca.resolve(), CUBE, 'arachne', folder, raw=True, overrides=fields | context)

    def exported(text):
        config = dict(s[2:].split(' = ', 1) for s in text.splitlines() if s.startswith('; ') and ' = ' in s)
        return {key: config[key] for key in fields}

    ours, other = exported(result.stdout), exported(ref)
    if ours != other:
        raise ValueError((fields, context, ours, other))
    preview = re.search(r'Torre stimata ([.0-9]+) × ([.0-9]+) mm · bordo ([.0-9]+) mm · dislivello massimo ([.0-9]+)',
                        result.stderr)
    if bool(preview) != (other['enable_prime_tower'] == '1'):
        raise ValueError((other, result.stderr))
    w, d, b, rise = preview.groups() if preview else ('',) * 4
    return dict(method=fields['wipe_tower_type'], wall=fields['wipe_tower_wall_type'],
                requested=fields['enable_prime_tower'], smooth=context['timelapse_type'],
                wrapping=context['enable_wrapping_detection'], rust=ours['enable_prime_tower'],
                orca=other['enable_prime_tower'], fields=len(ours), rust_width=w, rust_depth=d,
                rust_brim=b, rust_allowed_rise=rise)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    args = parser.parse_args()
    check_version(args.orca.resolve())
    data = []
    for values, settings in cases():
        with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
            data.append(compare(args, Path(tmp).resolve(), values, settings))
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=data[0])
        writer.writeheader()
        writer.writerows(data)
    print(len(data), 'cases', sum(r['fields'] for r in data), 'matching configuration fields')
