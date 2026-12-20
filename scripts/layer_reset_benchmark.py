"""Compare standalone E-zero resets with the OrcaSlicer 2.5.4 CLI on a ten-layer cube."""
import argparse
import csv
from itertools import product
from pathlib import Path
import subprocess
import tempfile

from reference_suite import reference
from preset_slice_audit import validate_gcode


def measure(args, key, relative, command):
    fixture = Path('fixtures/cube.stl').resolve()
    marker = ';RESET_TEST'
    script = f'{command}\n{marker}'
    overrides = {'use_relative_e_distances': relative, key: script}
    with tempfile.TemporaryDirectory() as tmp:
        try:
            code = reference(args.orca.resolve(), fixture, 'arachne', Path(tmp), raw=True,
                             overrides=overrides)
            expected = code.splitlines().count(marker)
            if expected != 10 or code.count(command + '\n' + marker) != expected:
                raise RuntimeError((key, relative, command, expected))
        except ValueError as exc:
            if 'G92 E0' not in str(exc) or key not in str(exc):
                raise
            expected = 0

    run = subprocess.run([args.inspect, fixture, '--use-relative-e-distances', str(relative),
                          '--' + key.replace('_', '-'), script],
                         text=True, capture_output=True, timeout=60)
    if run.returncode == 0:
        layers, _ = validate_gcode(run.stdout, command, run.stderr)
        found = run.stdout.count(command + '\n' + marker)
        if found != layers:
            raise ValueError((key, relative, command, found, layers))
    elif run.returncode == 1 and 'G92 E0' in run.stderr and not run.stdout:
        found = 0
    else:
        raise RuntimeError(run.stderr)
    if found != expected:
        raise ValueError((key, relative, command, found, expected))
    return dict(key=key, relative=relative, command=command, rust=found, orca=expected,
                accepted=bool(expected))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    args = parser.parse_args()
    commands = ['G92 E0', 'G92E0.', 'G92 E.0 ;note', 'G92 E0.000', 'G92E.000',
                'G92 e0', 'g92 E0.0', 'g92 e.00']
    hooks = ['before_layer_change_gcode', 'layer_change_gcode']
    rows = [measure(args, *case) for case in product(hooks, (0, 1), commands)]
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print('matched', len(rows), 'accepted', sum(r['accepted'] for r in rows),
          'resets', sum(r['rust'] for r in rows))
