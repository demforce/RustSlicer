"""Time Hybrid preparation or compare complete tree exports across worker counts."""
import argparse
import csv
from hashlib import sha256
from pathlib import Path
from statistics import median
import tempfile

from branch_benchmark import cases as wall_counts
from fixtures import arch, save
from seam_timing import command
from tree_root_benchmark import cases, clearance_cases


def profiles(folder):
    for series, suite in (('roots', cases), ('gaps', clearance_cases)):
        for style, ledge, height, angle, name, overrides in suite():
            model = folder / 'part.stl'
            save(model, arch(angle, cantilever=ledge, height=height))
            shape = 'ledge' if ledge else 'arch'
            yield series, f'{shape}-{height}-{angle}-{name}', model, overrides | dict(support_style=style)
    for name, cfg in wall_counts():
        yield 'walls', f"{name}-{cfg['tree_support_wall_count']}", Path('fixtures', name+'.stl'), cfg


def verify(args, folder):
    for series, case, model, options in profiles(folder):
        cli = [model, '--profile', 'examples/hybrid.json']
        for k, v in options.items():
            cli.extend(['--'+k.replace('_', '-'), str(v)])
        reference = command([args.baseline/'inspect', *cli], 1)
        if b';TYPE:Support\n' not in reference:
            raise ValueError(f'No support in {series} {case} {options}')
        for threads in (1, 4):
            if command([args.examples/'inspect', *cli], threads) != reference:
                raise ValueError(f'Export differs for {series} {case} {options} {threads=}')
        yield dict(series=series, case=case, style=options['support_style'],
                   bytes=len(reference), sha256=sha256(reference).hexdigest())


def measure(args):
    for model in ('tall-arch', 'tall-ledge'):
        fixture = Path('fixtures', model+'.stl')
        for threads in (1, 2, 4):
            times = [[], []]
            peaks = [[], []]
            for i in range(args.repeats):
                for j in ((0, 1) if i % 2 == 0 else (1, 0)):
                    bench = (args.baseline, args.examples)[j]/'bench'
                    numbers = command([bench, fixture, 'hybrid', str(args.batch)], threads).split()
                    if numbers[-3] != b'us/run' or numbers[-1] != b'KiB':
                        raise ValueError(numbers)
                    times[j].append(float(numbers[-4]))
                    peaks[j].append(int(numbers[-2]))
            old, new = map(median, times)
            old_peak, new_peak = map(median, peaks)
            row = dict(model=model, threads=threads, repeats=args.repeats, jobs_per_sample=args.batch,
                       before_us=old, current_us=new, reduction_pct=round(100*(1-new/old), 2),
                       before_kib=old_peak, current_kib=new_peak)
            print(row, flush=True)
            yield row


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline', required=True, type=Path, help='Previous directory with inspect and bench')
    parser.add_argument('--examples', type=Path, default=Path('target/release/examples'))
    parser.add_argument('--repeats', type=int, default=9)
    parser.add_argument('--batch', type=int, default=3)
    parser.add_argument('--csv', type=Path)
    parser.add_argument('--verify', action='store_true', help='Compare G-code instead of timing preparation')
    args = parser.parse_args()
    if args.repeats < 1 or args.batch < 1:
        parser.error('Positive repeats and batch size required')
    if args.verify:
        with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
            rows = list(verify(args, Path(tmp)))
        print(f'{len(rows)} identical exports with both one and four workers')
    else:
        rows = list(measure(args))
    if args.csv:
        with args.csv.open('w', newline='') as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0])
            out.writeheader()
            out.writerows(rows)
