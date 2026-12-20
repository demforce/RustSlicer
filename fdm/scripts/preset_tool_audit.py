"""Group unresolved FFF machines by inherited nozzle and tool settings, without changing them."""
import argparse
from collections import Counter, defaultdict
import csv
import json
from pathlib import Path

from preset_frequency import scan


def values(profile, key):
    raw = profile.get(key, [])
    return list(map(str, raw)) if isinstance(raw, list) else [str(raw)]


def audit(args):
    machines = {}

    def add(vendor, kind, preset):
        if kind == 'machine' and preset.get('type') == kind and preset.get('name'):
            key = vendor, preset['name']
            if key in machines:
                raise ValueError(f'Duplicate machine {key}')
            machines[key] = preset

    scan(args.archive, add)

    def inherited(vendor, name):
        chain = []
        while name:
            if name in chain or len(chain) >= 64:
                raise ValueError(f'Invalid inheritance: {vendor} {name}')
            chain.append(name)
            name = machines[vendor, name].get('inherits')
        profile = {}
        for ancestor in reversed(chain):
            profile.update(machines[vendor, ancestor])
        return profile

    linked = defaultdict(set)
    with args.pairs.open(newline='') as stream:
        for row in csv.DictReader(stream):
            if row['machine']:
                linked[row['vendor'], row['process']].add(row['machine'])
    with args.rejected.open(newline='') as stream:
        for row in csv.DictReader(stream):
            if row['accepted_with_machine'] == 'True' or row['simulated_with']:
                continue
            vendor, kind, name = row['vendor'], row['kind'], row['name']
            candidates = [name] if kind == 'machine' else sorted(linked[vendor, name])
            if not candidates or kind not in ('process', 'machine'):
                raise ValueError(f'Missing machine for {vendor} {name}')
            for machine in candidates:
                profile = inherited(vendor, machine)
                raw = values(profile, 'nozzle_diameter')
                diameters = [float(x) for v in raw for x in v.split(',')]
                offsets = [x.strip() for v in values(profile, 'extruder_offset') for x in v.split(',')]
                if not diameters:
                    raise ValueError(f'No diameter for {vendor} {machine}')
                yield dict(vendor=vendor, kind=kind, name=name, machine=machine,
                           first_error=row['error_with_machine'] or row['first_error'],
                           nozzles=len(diameters), diameters_mm=json.dumps(diameters),
                           same_diameter=len(set(diameters)) == 1, offsets=json.dumps(offsets),
                           distinct_offsets=len(set(offsets)), comma_list=any(',' in v for v in raw),
                           extruder_types=json.dumps(values(profile, 'extruder_type')),
                           volume_types=json.dumps(values(profile, 'default_nozzle_volume_type')),
                           single_extruder_multi_material=','.join(values(profile, 'single_extruder_multi_material')),
                           process_default=profile.get('default_print_profile', ''))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', type=Path)
    parser.add_argument('rejected', type=Path)
    parser.add_argument('pairs', type=Path)
    parser.add_argument('--csv', type=Path, required=True)
    args = parser.parse_args()
    rows = list(audit(args))
    if not rows:
        raise ValueError('No remaining machines')
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print('presets', len({(r['vendor'], r['kind'], r['name']) for r in rows}), 'selections', len(rows))
    for kind in ('machine', 'process'):
        group = [r for r in rows if r['kind'] == kind]
        print(kind, 'selections by nozzle count', Counter(r['nozzles'] for r in group),
              'same diameter', sum(r['same_diameter'] for r in group))
