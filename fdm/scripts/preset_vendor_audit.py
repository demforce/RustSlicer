"""Verify direct loading and machine suggestions against OrcaSlicer's source profile tree."""
import argparse
from collections import Counter, defaultdict
import csv
import json
from pathlib import Path
import subprocess
from time import perf_counter

from preset_library_audit import KEYS


def audit(args):
    groups = defaultdict(list)
    with args.catalog.open() as stream:
        for row in csv.DictReader(stream):
            groups[row['vendor']].append(row)
    for vendor, rows in groups.items():
        path = args.profiles / (vendor + '.json')
        source = ['--preset-vendor', path]
        start = perf_counter()
        names = json.loads(subprocess.check_output([args.check, '--list-presets', *source]))
        elapsed = (perf_counter() - start) * 1000
        indexed = {(k, n) for k, entries in names.items() for n in entries}
        requests = [(r['kind'], r['name']) for r in rows if (r['kind'], r['name']) in indexed]
        if set(requests) != indexed:
            raise ValueError(f'Unexpected names for {vendor}: {indexed - set(requests)}')
        text = ''.join(json.dumps({KEYS[k]: n})+'\n' for k, n in requests)
        output = subprocess.check_output([args.check, *source], input=text, text=True)
        checks = dict(zip(requests, map(json.loads, output.splitlines()), strict=True))
        failed = [n for (k, n), r in checks.items() if k == 'process' and 'error' in r]
        suggestions = {}
        if failed:
            text = ''.join(json.dumps({KEYS['process']: n})+'\n' for n in failed)
            output = subprocess.check_output([args.check, '--suggest', 'machine', *source],
                                             input=text, text=True)
            pairs = []
            for name, result in zip(failed, map(json.loads, output.splitlines()), strict=True):
                matches = result['matches']
                if matches != sorted(matches, key=lambda x: (len(x['warnings']), bool(x['filament']), x['name'])):
                    raise ValueError(f'Unexpected order for {name}')
                suggestions[name] = matches
                pairs.extend((name, m) for m in matches)
            selections = []
            for name, match in pairs:
                selection = {KEYS['process']: name, KEYS['machine']: match['name']}
                if match['filament']:
                    if match['filament'] not in names['filament']:
                        raise ValueError(f'Unexpected filament for {name}')
                    selection[KEYS['filament']] = match['filament']
                selections.append(selection)
            text = ''.join(json.dumps(s)+'\n' for s in selections)
            output = subprocess.check_output([args.check, *source], input=text, text=True)
            for (name, match), r in zip(pairs, map(json.loads, output.splitlines()), strict=True):
                if ('error' in r or r['incompatible'] or match['name'] not in names['machine']
                        or any(match[k] != r[k] for k in ('nozzle', 'height', 'warnings'))
                        or match['inactive'] != len(r['inactive'])):
                    raise ValueError(f'Invalid suggestion for {name}: {match} / {r}')
        for row in rows:
            key = row['kind'], row['name']
            check = checks.get(key, {})
            matches = suggestions.get(key[1], []) if key[0] == 'process' else []
            yield dict(vendor=vendor, kind=key[0], name=key[1], listed=key in indexed,
                       standalone=row['accepted'], accepted=key in indexed and 'error' not in check,
                       error=check.get('error', ''), matches=len(matches),
                       clean=sum(not m['warnings'] for m in matches),
                       machines=json.dumps([m['name'] for m in matches], ensure_ascii=False),
                       variants=json.dumps({m['name']: m['filament'] for m in matches if m['filament']},
                                           ensure_ascii=False),
                       list_ms=round(elapsed, 2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('profiles', type=Path, help='OrcaSlicer resources/profiles folder')
    parser.add_argument('catalog', type=Path, help='CSV from preset_library_audit.py')
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    results = parser.parse_args()
    records = list(audit(results))
    with results.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=records[0])
        writer.writeheader()
        writer.writerows(records)
    print(len({r['vendor'] for r in records}), 'catalogs', len(records), 'names in file scan')
    print(Counter((r['kind'], r['listed'], r['accepted']) for r in records))
    print('different acceptance on listed presets', sum(r['listed'] and str(r['accepted']) != r['standalone']
                                                        for r in records))
    print('processes with suggestions', sum(bool(r['matches']) for r in records),
          'without warnings', sum(bool(r['clean']) for r in records))
    print('suggestions checked', sum(r['matches'] for r in records),
          'without warnings', sum(r['clean'] for r in records))
