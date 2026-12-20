"""Cross-check historical spellings and the resulting simulator settings for each vendor."""
import argparse
from collections import Counter
import csv
import json
from pathlib import Path
import subprocess

from preset_library_audit import KEYS


def spellings(manifest):
    index = json.loads(manifest.read_bytes())
    for kind in KEYS:
        records = index[kind + '_list']
        current = {row['name'] for row in records}
        for entry in records:
            relative = Path(entry['sub_path'])
            if relative.is_absolute() or '..' in relative.parts or relative.parts[0] != kind:
                raise ValueError(relative)
            item = json.loads((manifest.with_suffix('') / relative).read_bytes())
            if item.get('from', '').lower() == 'user':
                continue
            name = entry['name']
            history = item.get('renamed_from')
            if history:
                names, = csv.reader([history], delimiter=';', skipinitialspace=True, escapechar='\\')
            elif '@' in name and not item.get('alias'):
                names = [name.replace('@', '', 1)]
            else:
                continue
            for old in names:
                if old and old not in current:
                    yield kind, old, name, 'explicit' if history else 'derived'


def audit(opts):
    for path in sorted(opts.profiles.glob('*.json')):
        if path.name == 'blacklist.json':
            continue
        command = [opts.check, '--preset-vendor', path]
        history = json.loads(subprocess.check_output([opts.check, '--list-renames', *command[1:]]))
        expected = list(spellings(path))
        entries = {(k, old, new) for k, labels in history.items() for old, new in labels.items()}
        reference = {(k, old, new) for k, old, new, _ in expected}
        if entries != reference:
            raise ValueError((path, list(entries ^ reference)[:5]))
        inputs = ''.join(json.dumps({KEYS[k]: n})+'\n'
                         for k, old, new, _ in expected for n in (old, new))
        output = subprocess.check_output(command, input=inputs, text=True)
        replies = iter(map(json.loads, output.splitlines()))
        for (kind, old, new, source), actual, current in zip(expected, replies, replies, strict=True):
            if actual != current:
                raise ValueError((path, kind, old, new, actual, current))
            yield dict(vendor=path.stem, kind=kind, old=old, current=new, source=source,
                       accepted='error' not in actual, identical=actual == current)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    args = parser.parse_args()
    rows = list(audit(args))
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print(len(rows), 'matching results', sum(r['accepted'] for r in rows), 'accepted')
    print(Counter((r['kind'], r['source']) for r in rows))
