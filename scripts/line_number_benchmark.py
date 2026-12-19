"""Check numbering on complete simulations, optionally against a desktop postprocessor."""
import argparse
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from compare_reference import parse
from seam_timing import command


CASES = [
    ('cube', 'slicing', []),
    ('cantilever', 'roles', ['--sparse-infill-density', '100%']),
    ('arch-30', 'bridges', []),
    ('tube', 'arcs', []),
    ('bracket', 'seams', ['--wall-generator', 'classic']),
    ('thin-wall', 'walls', []),
    ('slot', 'walls', ['--wall-generator', 'classic']),
    ('fluted', 'seams', ['--seam-position', 'aligned_back']),
]


def verify(opts, path, model, profile, extra):
    args = [f'fixtures/{model}.stl', '--profile', f'examples/{profile}.json', *extra]
    plain = command([opts.inspect, *args], 1)
    if opts.baseline and plain != command([opts.baseline, *args], 1):
        raise ValueError(f'{model} default output changed')
    if not plain.startswith(b'; SIMULATION ONLY') or b';TYPE:Outer wall' not in plain:
        raise ValueError(f'{model} missing wall or simulation header')
    numbered = command([opts.inspect, *args, '--gcode-add-line-number', '1'], 4)
    if opts.oracle:
        path.write_bytes(plain)
        subprocess.run([opts.oracle, path], check=True)
        if path.read_bytes() != numbered:
            raise ValueError(f'{model} differs from reference postprocessor')
    expected = b''.join(f'N{i} '.encode() + line for i, line in enumerate(plain.splitlines(True), 1))
    if numbered != expected:
        raise ValueError(f'{model} line or prefix changed')
    if profile != 'arcs':
        if parse(plain.decode(), False, record_travel=True) != parse(numbered.decode(), False, record_travel=True):
            raise ValueError(f'{model} motion changed')
        try:
            parse(numbered.replace(b'\nN2 ', b'\nN3 ', 1).decode(), False)
        except ValueError as exc:
            if 'line number at line 2' not in str(exc):
                raise
        else:
            raise ValueError('Skipped number accepted')
    return numbered.count(b'\n')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--baseline', type=Path, help='Previous inspect executable')
    parser.add_argument('--oracle', type=Path, help='Executable numbering a temporary G-code file in place')
    options = parser.parse_args()
    with TemporaryDirectory() as d:
        total = 0
        for model, profile, extra in CASES:
            count = verify(options, Path(d, 'test.gcode'), model, profile, extra)
            total += count
            print(model, profile, count)
        print(f'{len(CASES)} simulations, {total} lines, oracle={bool(options.oracle)}')
