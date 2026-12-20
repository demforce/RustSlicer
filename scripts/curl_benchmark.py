"""Measure overhang feed rates on growing and straight walls against OrcaSlicer 2.5.4."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median
import tempfile

from bridge_support_benchmark import check_version
from fixtures import curl_wall, save
from rate_benchmark import read
from reference_suite import reference
from threemf_benchmark import run


def check(data, ref):
    rates, durations, moves = data
    targets, times, paths = ref
    keys = rates.keys() | targets.keys()
    layers = {i for i, _ in keys}
    if layers != set(range(21)) or not moves or not paths:
        raise ValueError('Expected 21 nonempty layers')
    mismatches = {i for i, role in keys if rates.get((i, role)) != targets.get((i, role))}
    err = sum(abs(durations.get(k, 0)-times.get(k, 0)) for k in keys)
    time_pct = 100*err/sum(times.values())
    filament = sum(m[-1] for m in moves)
    filament_pct = 100*abs(filament/sum(m[-1] for m in paths)-1)
    return dict(passed=int(time_pct <= 2 and filament_pct <= .5 and rates.keys() == targets.keys()),
                exact=len(layers)-len(mismatches), time_pct=time_pct, filament_pct=filament_pct,
                moves=len(moves), seconds=sum(durations.values()), filament_mm=filament)


def details(data, layer):
    rates, durations, _ = data
    return dict(seconds=sum(t for (i, _), t in durations.items() if i == layer),
                mm_s={role: [v/60 for v in values] for (i, role), values in rates.items() if i == layer})


def series(args, folder, layers):
    base = json.loads(Path('examples/curl.json').read_text())
    # Orca's CLI accepts a scalar for the first index of a vector option.
    options = dict(base, slowdown_for_curled_perimeters=int(not args.no_curl))
    profile = folder/'profile.json'
    profile.write_text(json.dumps(options))
    control = folder/'control.json'
    control.write_text(json.dumps(dict(base, slowdown_for_curled_perimeters=int(args.no_curl))))
    for count in ((8, 16, 32) if args.facets else (4,)):
        for a in (2, 5):
            for delta in (.12, .18, .22, .28, .32, .38, .43):
                fixture = folder/f'wall-{count}-{a}-{delta}.stl'
                save(fixture, curl_wall(a, delta, count))
                for mode in ('arachne', 'classic'):
                    times = []
                    for _ in range(args.repeats):
                        text = reference(args.orca, fixture, mode, folder, timings=times,
                                         overrides=options, raw=True)
                    ref = read(text, True)
                    row = dict(facets=count, radius=a, step=delta, generator=mode,
                               orca_ms=median(times), orca_moves=len(ref[2]),
                               orca_seconds=sum(ref[1].values()), orca_filament_mm=sum(m[-1] for m in ref[2]))
                    sources = {"orca": ref}
                    opposite = None
                    for key, exe in [('', args.inspect), ('before_', args.baseline)]:
                        if not exe:
                            continue
                        cmd = [exe, fixture, f'--wall-generator={mode}', '--profile']
                        if args.baseline:
                            raw, _ = run([*cmd, control])
                            if opposite is not None and raw != opposite:
                                raise ValueError(f'G-code changed with the opposite curl setting for {row}')
                            opposite = raw
                        times, previous = [], None
                        for _ in range(args.repeats):
                            raw, elapsed = run([*cmd, profile])
                            if previous is not None and previous != raw:
                                raise ValueError(f'Unstable output for {row}')
                            previous = raw
                            times.append(elapsed)
                        data = read(raw, False)
                        sources[key.rstrip('_') or 'rust'] = data
                        stats = check(data, ref)
                        row.update({key+k: v for k, v in stats.items()})
                        row[key+'rust_ms'] = median(times)
                    if args.layers:
                        layers.append(dict(facets=count, radius=a, step=delta, generator=mode,
                                           layers=[{k: details(v, i) for k, v in sources.items()}
                                                   for i in range(21)]))
                    yield row


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('orca', type=Path)
    p.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    p.add_argument('--baseline', type=Path)
    p.add_argument('--csv', type=Path)
    p.add_argument('--layers', type=Path, help='JSON with layer times and ordered speeds by role')
    p.add_argument('--strict', action='store_true')
    p.add_argument('--facets', action='store_true')
    p.add_argument('--no-curl', action='store_true',
                   help='Measure overhang speeds without predicted lift in both slicers')
    p.add_argument('--repeats', type=int, default=1)
    args = p.parse_args()
    if args.repeats < 1:
        p.error('Positive repeats required')
    args.orca = args.orca.resolve()
    check_version(args.orca)
    with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
        layers = []
        rows = list(series(args, Path(tmp).resolve(), layers))
    if args.layers:
        args.layers.write_text(json.dumps(layers, allow_nan=False))
    if args.csv:
        with args.csv.open('w', newline='') as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0])
            out.writeheader()
            out.writerows(rows)
    for key in (['before_', ''] if args.baseline else ['']):
        print(f"{key.rstrip('_') or 'current'} {sum(r[key+'passed'] for r in rows)}/{len(rows)}, "
              f"exact rates {sum(r[key+'exact'] for r in rows)}/{21*len(rows)} layers")
        for stat in ['time_pct', 'filament_pct', 'rust_ms', 'orca_ms']:
            data = [r[key+stat if stat != 'orca_ms' else stat] for r in rows]
            print(f"  {stat}: median {median(data):.5f} max {max(data):.5f}")
    if args.strict and not all(r['passed'] for r in rows):
        raise SystemExit(1)
