"""Rank unsupported preset script families without running imported commands."""
import argparse
from collections import Counter, defaultdict
import csv
from itertools import combinations
import json
import math
from pathlib import Path
import re
import subprocess

from preset_frequency import scan

KEYS = ('before_layer_change_gcode', 'layer_change_gcode', 'machine_start_gcode', 'machine_end_gcode',
        'filament_start_gcode', 'filament_end_gcode', 'time_lapse_gcode', 'wrapping_detection_gcode')


def family(raw):
    value = json.loads(raw)
    bodies = value if isinstance(value, list) else [value]
    text = '\n'.join(line.partition(';')[0] for body in bodies for line in str(body).splitlines())
    # For prioritization only. Acceptance always comes from the actual Rust parser.
    if re.search(r'\bG(?:0?[0123]|28|29)(?!\d)', text, re.I):
        return 'motion-or-homing'
    if re.search(r'\b(?:M572|M900|SET_PRESSURE_ADVANCE)\b', text, re.I):
        return 'pressure-advance'
    if re.search(r'\bM(?:104|109|140|141|190|191)\b', text, re.I):
        return 'temperature'
    if re.search(r'\bM10[67]\b', text, re.I):
        return 'fan'
    if re.search(r'\b(?:START_PRINT|PRINT_START|END_PRINT|PRINT_END)\b', text):
        return 'printer-macro'
    return 'other' if text.strip() else 'comments-or-empty'


def commands(raw):
    """Approximate the command order, ignoring arguments and inline guards."""
    value = json.loads(raw)
    bodies = value if isinstance(value, list) else [value]
    for body in bodies:
        for line in str(body).splitlines():
            code = re.sub(r'\{[^{}]*\}', ' ', line.partition(';')[0]).strip()
            if code:
                match = re.match(r'[GMT]\d+(?:\.\d+)?|[A-Za-z_][A-Za-z_0-9]*', code, re.I)
                yield match[0].upper() if match else '?'


def linear_start(key, sequence):
    # A shortlist for review. Each argument, branch and coordinate mode
    # will still need validation before any of these scripts can be used.
    simple = set('G0 G1 G4 G21 G28 G90 G91 G92 M82 M83 M104 M106 M107 M109 M117 '
                 'M140 M190 M204 M220 M221 M300 M400 T T0'.split())
    items = set(sequence.split())
    return key == 'machine_start_gcode' and 'G1' in items and items <= simple


def purge_radii(lines):
    """Report start and end radii for literal, absolute XY purge arcs.

    Use only an explicit approach or the end of the preceding arc. Unknown
    motions, offsets, relative positioning and conditional paths invalidate
    the inferred start. This is a review aid, never a path correction.
    """
    origin = None
    absolute = True
    for i, line in enumerate(lines, 1):
        words = line.split()
        if not words:
            continue
        cmd, *args = words
        if cmd in ('G90', 'G91'):
            absolute = cmd == 'G90'
            origin = None
            continue
        if cmd == 'M107' or (cmd == 'G92' and all(a.startswith('E') for a in args)):
            continue
        if not absolute or cmd not in ('G0', 'G1', 'G2', 'G3', 'G02', 'G03'):
            origin = None
            continue
        if not all(re.fullmatch(r'[XYZIJEF][+-]?(?:\d+(?:\.\d*)?|\.\d+)', a) for a in args):
            origin = None
            continue
        values = {a[0]: float(a[1:]) for a in args}
        if len(values) != len(args) or not all(map(math.isfinite, values.values())):
            origin = None
            continue
        if cmd in ('G0', 'G1') and not {'X', 'Y'} & values.keys():
            continue
        if not {'X', 'Y'} <= values.keys():
            origin = None
            continue
        end = values['X'], values['Y']
        if origin and cmd in ('G2', 'G3', 'G02', 'G03') and 'I' in values and 'E' in values:
            dx, dy = values['I'], values.get('J', 0)
            first = math.hypot(dx, dy)
            last = math.dist(end, (origin[0] + dx, origin[1] + dy))
            if math.isfinite(first) and math.isfinite(last):
                yield [i, round(first, 6), round(last, 6)]
        origin = end


def feature_report(binary, path, pending):
    """One row per distinct inactive value. Flags can overlap within a row."""
    positive = re.compile(r'\b([XYZE])\+(?=\d)')
    patterns = {
        'explicit_plus': positive,
        'velocity_limit': r'(?m)^\s*SET_VELOCITY_LIMIT\b',
        'travel_macro': r'\bTRAVEL_SPEED=\[travel_speed\]',
        'vitrification': r'\btemperature_vitrification\b',
        'standby_delta': r'\bstandby_temperature_delta\b',
        'legacy_spelling': r'\[(?:nozzle_temperature_inital_layer|chamber_temperatures)\]',
        'outer_wall_flow': r'\bouter_wall_volumetric_speed\b',
        'tool_guard': r'\bis_extruder_used\[',
        'arc': r'\bG0?[23]\b',
        'bed_leveling': r'\b(?:M420|G29|BED_MESH_CALIBRATE)\b',
        'relative_xyz': r'\bG91\b',
        'first_height_after_pause': r'(?ms)^\s*G4 +P3000\s*$.*?^\s*G0 +Z\[initial_layer_print_height\] +F600\s*$',
        'center_purge': r'(?m)^\s*G0?[23] +X[-+.\d]+ +Y[-+.\d]+ +I[-+.\d]+ +[^;\n]*\bE[-+.\d]+',
    }
    # Probe only literal XY arcs with a signed radius. This reports
    # scripts whose other commands already parse, never a printable path.
    number = r'[+-]?(?:[0-9]+(?:[.][0-9]*)?|[.][0-9]+)'
    radius_arc = re.compile(rf'G0?[23] +X({number}) +Y({number}) +R{number} +E({number}) +F({number})')
    # Full-circle lifts with no XY endpoint. Preserve the Z expression
    # and feed in a parser-only copy to identify other missing features.
    helix = re.compile(
        rf'G0?[23] +(?:I{number} +J{number} +Z(?P<last>\{{[^{{}}]+\}})'
        rf'|Z(?P<first>\{{[^{{}}]+\}}) +I{number} +J{number})(?: +P1)? +F(?P<feed>{number})')
    simple_leveling = {'M420 S0', 'M420 S1', 'M420 S1 Z3', 'G29', 'BED_MESH_CALIBRATE'}
    # Probe families of terminal firmware commands separately from
    # their surrounding motion. Never export these stripped copies.
    park_groups = {
        'unload': {'SET_PRINT_MAIN_STATUS MAIN_STATUS=print_end', 'DISABLE_BOX_HEATER',
                   'DISABLE_ALL_SENSOR', 'BUFFER_MONITORING ENABLE=0', 'UNLOAD_FILAMENT T=[current_extruder]'},
        'park': {'G27 P2'},
        'home_max': {'G162 Z F600', 'G162 X Y F2000', 'G162 Z F1800',
                     'M132 X Y A B', 'M132 X Y Z A', 'M652', 'M140 S0 T0'},
        'motor_timeout': {'M18 S180', 'M18 X Y E', 'M18 S36000'},
    }
    # Report syntax-only candidates. Inserting a home in a copy tests
    # whether the rest of the script is understood, never whether a real
    # machine may safely assume it is homed, hot or in absolute mode.
    start_groups = {
        'home_offsets': {'M132 X Y Z A', 'M132 X Y A B', 'M132 X Y Z A B'},
        'fan_check': {'M107 P0', 'M107 P1', 'M2012 P8 S1 F100'},
        'mesh_profile': {'BED_MESH_PROFILE LOAD=default'},
        'mode_argument': {'G90 E0'},
        'extruder_origin': {'G92 E-19'},
        'feed_only': {'G1 F3600'},
        'probe_speed': {'G29 S12000'},
        'prehome_z': {'G0 Z3 F300'},
        'legacy_flow': {'M900 W[line_width] H[layer_height] D[filament_diameter]', 'M200 D0', '@BEDLEVELVISUALIZER'},
        'wipe_macro': {'NOZZLE_WIPE', 'DRAW_LINE_ONLY'},
        'tilt': {'G4 P200', 'Z_TILT_ADJUST', 'G28 Z'},
    }
    rows, probe = [], []
    candidates = []
    for (key, raw), (count, example) in pending.items():
        value = json.loads(raw)
        bodies = value if isinstance(value, list) else [value]
        lines = [line.partition(';')[0] for body in bodies for line in str(body).splitlines()]
        text = '\n'.join(lines)
        flags = {name: bool(re.search(pattern, text)) for name, pattern in patterns.items()}
        # An approximate order check only. Mutually exclusive branches can
        # contain different modes. Rust checks the actual branch at render time.
        relative = False
        for word in commands(raw):
            if word in ('G90', 'G91'):
                relative = word == 'G91'
            elif word == 'G28' and relative:
                flags['home_after_g91'] = True
        flags.setdefault('home_after_g91', False)
        # Keep literal quotation marks distinct from an empty script.
        # Count slots before selecting a tool so a second body is visible.
        row = dict(key=key, declarations=count, example_vendor=example[0], example_profile=example[1],
                   slots=len(bodies), quoted_blank=bool(re.fullmatch(r'"[ \t]*"', text.strip())),
                   filament_motion=key.startswith('filament_') and bool(re.search(r'\bG0?[01]\b', text)),
                   **flags, compiled_without_plus='', leveling_lines='', compiled_without_leveling='',
                   radius_arcs=0, compiled_with_chords='', helical_lifts=0, compiled_with_vertical_lifts='')
        radii = list(purge_radii(lines)) if flags['center_purge'] else []
        row.update(purge_radii_mm=json.dumps(radii), active_lines=sum(bool(s.strip()) for s in lines))
        row.update(park_group='', compiled_without_park_group='')
        row.update(start_group='', compiled_without_start_group='', compiled_with_home='',
                   relative_purge=False, negative_x_expression=False, compiled_with_plain_spaces='')
        # Check short machine scripts by omitting one command, then
        # two if none of the single omissions allow the rest to parse.
        # These copies never reach the slicer or the exported profiles.
        row.update(omission_trials=0, compiled_omissions=[], pair_trials=0, compiled_pairs=[])
        if key in ('machine_start_gcode', 'machine_end_gcode') and len(bodies) == 1 and isinstance(bodies[0], str):
            active = [(i, s.strip()) for i, s in enumerate(lines) if s.strip()]
            if 1 < len(active) <= 40:
                commands_only = [(i, code) for i, code in active if re.match(r'[A-Za-z_]', code) and '{if ' not in code]
                candidates.append((row, bodies[0].splitlines(), isinstance(value, list), commands_only, len(active)))
        if key == 'machine_start_gcode' and len(bodies) == 1 and isinstance(bodies[0], str):
            def start_probe(column, body):
                copy = [body] if isinstance(value, list) else body
                probe.append((row, column, (key, json.dumps(copy))))
            # A relative purge ends with a retraction and planner sync.
            # Do not mistake a short G91 lift before G28 for the purge.
            ops = list(commands(raw))
            row['relative_purge'] = (ops[-2:] == ['G1', 'M400']
                                     and ('G91', 'M83') in zip(ops, ops[1:])
                                     and bool(re.search(r'(?m)^\s*G1 +Z-\d', text)))
            row['negative_x_expression'] = bool(re.search(r'\bX-\{', text))
            if '\xa0' in text:
                start_probe('compiled_with_plain_spaces', bodies[0].replace('\xa0', ' '))
            if 'G28' not in commands(raw) and 'G1' in commands(raw):
                start_probe('compiled_with_home', 'G28\n' + bodies[0])
            present = {line.strip() for line in lines}
            groups = [(name, words) for name, words in start_groups.items() if words & present]
            if len(groups) == 1:
                group, words = groups[0]
                row['start_group'] = group
                copy = '\n'.join(line for line in bodies[0].split('\n') if line.partition(';')[0].strip() not in words)
                start_probe('compiled_without_start_group', copy)
        if key == 'machine_end_gcode' and len(bodies) == 1:
            commands_present = {line.strip() for line in lines}
            groups = [(name, words) for name, words in park_groups.items() if words & commands_present]
            if len(groups) == 1:
                group, words = groups[0]
                row['park_group'] = group
                copy = '\n'.join(line for line in bodies[0].split('\n') if line.partition(';')[0].strip() not in words)
                raw_copy = json.dumps([copy] if isinstance(value, list) else copy)
                probe.append((row, 'compiled_without_park_group', (key, raw_copy)))
        if key in ('machine_end_gcode', 'filament_start_gcode') and flags['arc']:
            def replace_lift(body):
                lines = []
                for line in body.split('\n'):
                    code, sep, comment = line.partition(';')
                    match = helix.fullmatch(code.strip())
                    if match:
                        code = f"G1 Z{match['last'] or match['first']} F{match['feed']}"
                        row['helical_lifts'] += 1
                    lines.append(code + sep + comment)
                return '\n'.join(lines)
            adjusted = [replace_lift(body) for body in bodies]
            if row['helical_lifts']:
                raw_copy = json.dumps(adjusted if isinstance(value, list) else adjusted[0])
                probe.append((row, 'compiled_with_vertical_lifts', (key, raw_copy)))
        if key == 'machine_start_gcode' and len(bodies) == 1 and isinstance(bodies[0], str) and flags['arc']:
            adjusted = []
            for line in bodies[0].split('\n'):
                code, sep, comment = line.partition(';')
                match = radius_arc.fullmatch(code.strip())
                if match:
                    x, y, e, f = match.groups()
                    code = f'G1 X{x} Y{y} E{e} F{f}'
                    row['radius_arcs'] += 1
                adjusted.append(code + sep + comment)
            if row['radius_arcs']:
                body = '\n'.join(adjusted)
                raw_copy = json.dumps([body] if isinstance(value, list) else body)
                probe.append((row, 'compiled_with_chords', (key, raw_copy)))
        if flags['explicit_plus']:
            # A syntax probe on a copy. Never emit or execute the modified script.
            def strip_sign(body):
                return '\n'.join(positive.sub(r'\1', code) + sep + comment
                                 for code, sep, comment in (line.partition(';') for line in body.split('\n')))
            adjusted = [strip_sign(body) for body in value] if isinstance(value, list) else strip_sign(value)
            probe.append((row, 'compiled_without_plus', (key, json.dumps(adjusted))))
        matches = [line.strip() for line in lines if line.strip() in simple_leveling]
        if key == 'machine_start_gcode' and matches:
            row['leveling_lines'] = ' / '.join(matches)

            def without_leveling(body):
                return '\n'.join((sep + comment if code.strip() in simple_leveling else code + sep + comment)
                                 for code, sep, comment in (line.partition(';') for line in body.split('\n')))
            adjusted = [without_leveling(body) for body in value] if isinstance(value, list) else without_leveling(value)
            probe.append((row, 'compiled_without_leveling', (key, json.dumps(adjusted))))
        rows.append(row)
    if probe:
        results = check(binary, [entry for _, _, entry in probe])
        for (row, column, _), result in zip(probe, results, strict=True):
            row[column] = result == 'compiled'
    for count, trials, hits in [(1, 'omission_trials', 'compiled_omissions'), (2, 'pair_trials', 'compiled_pairs')]:
        requests = []
        for row, original, vector, instructions, length in candidates:
            if length <= count or row['compiled_omissions']:
                continue
            for selected in combinations(instructions, count):
                omitted = {i for i, code in selected}
                copy = '\n'.join(line for i, line in enumerate(original) if i not in omitted)
                entry = row['key'], json.dumps([copy] if vector else copy)
                row[trials] += 1
                requests.append((row, selected, entry))
        if requests:
            results = check(binary, [entry for _, _, entry in requests])
            for (row, selected, _), result in zip(requests, results, strict=True):
                if result == 'compiled':
                    lines = [[i+1, code] for i, code in selected]
                    row[hits].append(lines[0] if count == 1 else lines)
    for row in rows:
        for column in ['compiled_omissions', 'compiled_pairs']:
            row[column] = json.dumps(row[column])
    with path.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=['key', 'declarations', 'example_vendor', 'example_profile',
                                                   'slots', 'quoted_blank', 'filament_motion',
                                                   *patterns, 'purge_radii_mm', 'active_lines', 'home_after_g91', 'compiled_without_plus',
                                                   'leveling_lines', 'compiled_without_leveling',
                                                   'radius_arcs', 'compiled_with_chords',
                                                   'helical_lifts', 'compiled_with_vertical_lifts',
                                                   'park_group', 'compiled_without_park_group',
                                                   'start_group', 'compiled_without_start_group', 'compiled_with_home',
                                                   'relative_purge', 'negative_x_expression', 'compiled_with_plain_spaces',
                                                   'omission_trials', 'compiled_omissions',
                                                   'pair_trials', 'compiled_pairs'])
        writer.writeheader()
        writer.writerows(sorted(rows, key=lambda row: -row['declarations']))


def check(binary, declarations):
    data = ''.join(json.dumps({key: json.loads(raw), 'use_relative_e_distances': True})+'\n'
                   for key, raw in declarations)
    output = subprocess.check_output([binary], input=data, text=True, timeout=120)
    for (key, _), reply in zip(declarations, output.splitlines(), strict=True):
        result = json.loads(reply)
        if 'error' in result:
            yield 'error'
        else:
            yield 'inactive' if key in result['inactive'] else 'compiled'


def declaration_files(profiles, hook):
    # Group duplicate scripts, including shared base
    # profiles. Preserve the distinction between arrays and scalar fields.
    sources = {}
    kind = 'filament' if hook.startswith('filament_') else 'machine'
    for path in sorted(profiles.glob(f'*/{kind}/**/*.json')):
        data = json.loads(path.read_text(encoding='utf-8-sig'))
        if hook in data:
            key = hook, json.dumps(data[hook], sort_keys=True)
            sources.setdefault(key, []).append(path.relative_to(profiles).as_posix()[:-5])
    return sources


def newly_supported(args, hook):
    sources = declaration_files(args.profiles, hook)
    before = check(args.previous, sources)
    after = check(args.check, sources)
    for ((_, raw), files), old, new in zip(sources.items(), before, after, strict=True):
        if old == 'compiled' and new != old:
            raise ValueError(('Lost preset script', files))
        if old == 'inactive' and new == 'compiled':
            yield files[0], raw, len(files)


def report(args):
    counts = Counter()
    examples = {}
    vendors = defaultdict(Counter)

    def collect(vendor, kind, preset):
        for key in KEYS:
            if key in preset:
                entry = key, json.dumps(preset[key], sort_keys=True)
                counts[entry] += 1
                if args.sequences or args.features:
                    examples.setdefault(entry, (vendor, preset.get('name', '')))
                    vendors[entry][vendor] += 1

    scan(args.archive, collect)
    previous = check(args.previous, counts) if args.previous else ['unknown']*len(counts)
    groups = Counter()
    pending = Counter()
    sample = {}
    features = {}
    distribution = defaultdict(Counter)
    for ((key, raw), count), old, new in zip(counts.items(), previous, check(args.check, counts), strict=True):
        groups[key, family(raw), old, new] += count
        if args.features and new == 'inactive':
            features[key, raw] = count, examples[key, raw]
        if args.sequences and new == 'inactive':
            sequence = key, ' '.join(commands(raw))
            pending[sequence] += count
            distribution[sequence].update(vendors[key, raw])
            sample.setdefault(sequence, examples[key, raw])
        if old == 'compiled' and new != old:
            raise ValueError(('Lost script', key, family(raw)))
    if args.features:
        feature_report(args.check, args.features, features)
    if args.sequences:
        with args.sequences.open('w', newline='') as stream:
            writer = csv.writer(stream)
            writer.writerow(['key', 'declarations', 'commands', 'example_vendor', 'example_profile',
                             'linear_start', 'vendors'])
            for (key, sequence), count in pending.most_common():
                writer.writerow([key, count, sequence, *sample[key, sequence], linear_start(key, sequence),
                                 json.dumps(distribution[key, sequence], sort_keys=True)])
    with args.csv.open('w', newline='') as stream:
        writer = csv.writer(stream)
        writer.writerow(['key', 'family', 'previous', 'current', 'declarations'])
        for fields, n in groups.most_common():
            writer.writerow([*fields, n])
    for key in KEYS:
        total = Counter()
        for (name, group, old, new), n in groups.items():
            if name == key:
                total[new] += n
                if old in ('inactive', 'error') and new == 'compiled':
                    total['gained'] += n
        print(key, dict(total))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', type=Path)
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    parser.add_argument('--previous', type=Path, help='optional preset_check binary from the previous build')
    parser.add_argument('--features', type=Path, help='inspect overlapping dependencies of inactive scripts')
    parser.add_argument('--sequences', type=Path, help='also rank approximate inactive command sequences')
    parser.add_argument('--csv', type=Path, required=True)
    report(parser.parse_args())
