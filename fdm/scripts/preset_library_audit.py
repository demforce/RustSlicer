"""Audit the selectable JSON presets in the published OrcaSlicer 2.5.4 archive without slicing."""
import argparse
from collections import Counter, defaultdict
import csv
import json
from pathlib import Path
import subprocess
import tempfile

from preset_frequency import scan

KEYS = dict(machine='printer_settings_id', process='print_settings_id', filament='filament_settings_id')


def audit(args):
    groups = defaultdict(dict)

    def collect(vendor, group, profile):
        if profile.get('type') != group or not profile.get('name'):
            return
        key = group, profile['name']
        if key in groups[vendor]:
            raise ValueError(f'Duplicate preset {vendor} {key}')
        groups[vendor][key] = profile

    scan(args.archive, collect)
    with tempfile.TemporaryDirectory() as tmp:
        library = Path(tmp)/'library.json'
        for vendor, presets in groups.items():
            # Use local names first and the common filament library for base profiles.
            catalog = groups['OrcaFilamentLibrary'] | presets
            library.write_text(json.dumps(list(catalog.values())))
            requests = [(kind, name) for (kind, name), row in presets.items()
                        if row.get('instantiation') not in ('false', False)]
            text = ''.join(json.dumps({KEYS[k]: n})+'\n' for k, n in requests)
            replies = subprocess.check_output([args.check, library], input=text, text=True)
            for (kind, name), reply in zip(requests, replies.splitlines(), strict=True):
                result = json.loads(reply)
                yield dict(vendor=vendor, kind=kind, name=name, accepted='error' not in result,
                           error=result.get('error', ''), inactive=len(result.get('inactive', [])),
                           warnings=len(result.get('warnings', [])))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', type=Path)
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    parser.add_argument('--csv', type=Path)
    args = parser.parse_args()
    rows = list(audit(args))
    if args.csv:
        with args.csv.open('w', newline='') as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0])
            out.writeheader()
            out.writerows(rows)
    for k in [*KEYS, 'total']:
        subset = [r for r in rows if k == 'total' or r['kind'] == k]
        ok = [r for r in subset if r['accepted']]
        print(k, len(ok), '/', len(subset), 'accepted,', sum(r['warnings'] > 0 for r in ok),
              'with preset warnings,', sum(r['inactive'] > 0 for r in ok), 'with inactive keys')
    for error, n in Counter(r['error'].split(':')[0] for r in rows if not r['accepted']).most_common(10):
        print(n, error)
