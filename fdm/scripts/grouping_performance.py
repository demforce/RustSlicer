"""Measure end-to-end cube planning and check that grouping preserves the base report."""
import argparse
import csv
import json
import os
from pathlib import Path
import statistics
import subprocess
import time


def measure(binary, profile):
    cmd = [binary, 'fixtures/cube.stl', '--density', '100', '--bottom', '3', '--top', '3',
           '--material-plan', profile]
    start = time.perf_counter_ns()
    report = subprocess.check_output(cmd, env=dict(os.environ, RAYON_NUM_THREADS='2'))
    elapsed = (time.perf_counter_ns() - start) / 1e6
    return elapsed, json.loads(report)


def compare(args, profile):
    binaries = [args.previous, args.inspect]
    times = [[], []]
    expected = None
    for i in range(args.repeats + 3):
        for j in (i % 2, 1 - i % 2):
            elapsed, result = measure(binaries[j], profile)
            assignment = result.pop('grouping', None)
            if (assignment is not None) != (j == 1 and profile.stem == 'grouping'):
                raise ValueError(f'Unexpected assignment status for {profile}')
            if expected is None:
                expected = result
            if result != expected:
                raise ValueError(f'Base report changed for {profile}')
            if i >= 3:
                times[j].append(elapsed)
    return [profile.name, args.repeats, *(round(statistics.median(t), 4) for t in times), True]


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('previous', type=Path, help='inspect binary before the grouping patch')
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--repeats', type=int, default=15)
    parser.add_argument('--csv', type=Path, required=True)
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error('repeats must be positive')
    with args.csv.open('w', newline='') as stream:
        writer = csv.writer(stream)
        writer.writerow(['profile', 'runs_per_cli', 'previous_ms', 'current_ms', 'same_base_report'])
        for name in ['materials','change','priming','grouping']:
            row = compare(args, Path('examples/planning') / (name+'.json'))
            writer.writerow(row)
            print(*row)
