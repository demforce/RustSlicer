"""Count explicit settings in machine, filament and process JSON from an OrcaSlicer source archive."""
import argparse
from collections import Counter
import csv
import json
from pathlib import Path
import subprocess
import tarfile


def populated(value):
    """Literal presence heuristic only. Zero can still be a meaningful setting."""
    if isinstance(value, list):
        return any(map(populated, value))
    if isinstance(value, str):
        return value.strip().lower() not in ("", "0", "false", "nil", "null")
    return bool(value)


def scan(archive, visit=None):
    counts = {k: Counter() for k in ('machine', 'filament', 'process')}
    totals = Counter()
    skipped = 0
    with tarfile.open(archive, 'r|gz') as stream:
        for record in stream:
            path = Path(record.name)
            if path.parts[1:3] != ('resources', 'profiles') or path.suffix != '.json' or not record.isfile():
                continue
            if len(path.parts) < 6 or path.parts[4] not in counts:
                continue
            if record.size > 4_000_000:
                skipped += 1
                continue
            try:
                profile = json.loads(stream.extractfile(record).read())
            except ValueError:
                skipped += 1
                continue
            if isinstance(profile, dict):
                group = path.parts[4]
                totals[group] += 1
                counts[group].update(profile.keys())
                if visit is not None:
                    visit(path.parts[3], group, profile)
    print(dict(totals), "skipped", skipped)
    if not all(totals[k] for k in counts):
        raise ValueError('Missing source presets')
    return counts


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--csv', type=Path, required=True)
    args = parser.parse_args()
    nonzero = Counter()

    def record(vendor, kind, preset):
        nonzero.update(k for k, v in preset.items() if populated(v))

    counts = scan(args.archive, record)
    catalog = subprocess.check_output([args.inspect, '--list-options'], text=True).splitlines()
    with args.csv.open('w', newline='') as stream:
        out = csv.writer(stream)
        out.writerow(['key', 'type', 'family', 'status', *counts, 'total', 'nonzero'])
        for line in catalog:
            fields = line.split('\t')
            values = [counter[fields[0]] for counter in counts.values()]
            out.writerow([*fields, *values, sum(values), nonzero[fields[0]]])
