"""Recheck failed process presets with the machines declared compatible by their vendor."""
import argparse
from collections import Counter, defaultdict
import csv
import json
from pathlib import Path
import subprocess
import tempfile

from preset_frequency import scan
from preset_library_audit import KEYS


def machines(catalog, process):
    # Only use a name listed by the process or its nearest declaring ancestor.
    # Do not guess nozzle size or variant from free-form profile names.
    visited = set()
    while process and process not in visited:
        visited.add(process)
        row = catalog.get(('process', process), {})
        if 'compatible_printers' in row:
            names = row['compatible_printers']
            names = [names] if isinstance(names, str) else names
            for name in dict.fromkeys(names or []):
                printer = catalog.get(('machine', name))
                if printer and printer.get('instantiation') not in ('false', False):
                    yield name
            break
        process = row.get('inherits')


def audit(args):
    groups = defaultdict(dict)
    failed = defaultdict(list)

    def collect(vendor, group, profile):
        if profile.get('type') == group and profile.get('name'):
            groups[vendor][group, profile['name']] = profile

    scan(args.archive, collect)
    with args.catalog.open() as stream:
        for row in csv.DictReader(stream):
            if row['accepted'] == 'False' and row['kind'] == 'process':
                failed[row['vendor']].append((row['name'], row['error']))
    with tempfile.TemporaryDirectory() as tmp:
        library = Path(tmp)/'library.json'
        for vendor, processes in failed.items():
            catalog = groups['OrcaFilamentLibrary'] | groups[vendor]
            library.write_text(json.dumps(list(catalog.values())))
            cases = [(name, error, machine) for name, error in processes
                     for machine in list(machines(catalog, name)) or [None]]
            requests = ''.join(json.dumps({KEYS['machine']: m, KEYS['process']: n})+'\n'
                               for n, _, m in cases if m)
            output = subprocess.check_output([args.check, library], input=requests, text=True)
            replies = iter(output.splitlines())
            for name, error, machine in cases:
                result = json.loads(next(replies)) if machine else {}
                yield dict(vendor=vendor, process=name, original=error, machine=machine,
                           accepted=bool(machine) and 'error' not in result,
                           error=result.get('error', ''), warnings=len(result.get('warnings', [])))
            if next(replies, None) is not None:
                raise ValueError('Unexpected reply from preset_check')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', type=Path)
    parser.add_argument('catalog', type=Path, help='CSV from preset_library_audit.py')
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    args = parser.parse_args()
    rows = list(audit(args))
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=['vendor', 'process', 'original', 'machine',
                                                    'accepted', 'error', 'warnings'])
        writer.writeheader()
        writer.writerows(rows)
    totals = Counter()
    for r in rows:
        key = (r['vendor'], r['process'], r['original'])
        totals[key] = max(totals[key], 2 if r['accepted'] else int(bool(r['machine'])))
    print('processes by outcome (0 no match, 1 still rejected, 2 accepted)', dict(Counter(totals.values())))
    for error, n in Counter(k[2] for k in totals).most_common(10):
        print(error, n, 'accepted', sum(v == 2 for k, v in totals.items() if k[2] == error))
