"""Offline regression of the desktop A1 writer against independent planar Studio slices."""
import argparse
import csv
import hashlib
import json
import math
import re
import statistics
import subprocess
import zlib
from collections import Counter
from pathlib import Path
from zipfile import ZipFile

from a1_branches import audit
from a1_compare import AREA, ROOT, VERSION, require, split_once, studio_blocks, studio_reference
from a1_profiles import digest, save

CASES = ('Cube', 'Hole', 'Flat', 'Gentle', 'Ramp', 'Wave', 'Dome', 'Saddle', 'Ridge', 'Diagonal')
MODES = {'Projected': 'XY', 'Spatial': 'XYZ'}
AXES = 'XYZE'


def commands(text):
    return [' '.join(words) for line in text.splitlines()
            if (words := line.split(';')[0].split())]


def rust_blocks(data, mode):
    code, checksum = split_once(data.decode(), '; ORCA_CRC32 ')
    require(checksum == f'{zlib.crc32(code.encode()):08X}\n', 'CRC errato')
    _, rest = split_once(code, '; CONFIG_BLOCK_START\n')
    config, executable = split_once(rest, '; CONFIG_BLOCK_END\n\n; EXECUTABLE_BLOCK_START\n')
    start, rest = split_once(executable, '; ORCA_RUST_A1_MODEL_BEGIN v2\n')
    model, end = split_once(rest, '; ORCA_RUST_A1_MODEL_END\n')
    end, tail = split_once(end, 'M73 P100 R0\n; EXECUTABLE_BLOCK_END\n')
    require(not tail and model.startswith(f'; VOLUME_MODEL {mode}\n'), 'Formato A1 inatteso')
    return config, start, model, end


def archive_check(path, data, layers):
    with ZipFile(path) as archive:
        plate = archive.read('Metadata/plate_1.gcode')
        require(plate == data, 'G-code 3MF diverso dal file singolo')
        require(archive.read('Metadata/plate_1.gcode.md5').decode() ==
                hashlib.md5(plate).hexdigest().upper(), 'MD5 diverso nel 3MF')
        require(f'layer_ranges="0 {layers-1}"' in archive.read('Metadata/slice_info.config').decode(),
                'Intervallo strati diverso nel 3MF')
    return digest(path.read_bytes())


def metrics(model, params, mode=None, diagonal=None):
    """Absolute XYZ, relative E. Only linear deposits. G3 lifts have coincident XY endpoints."""
    limits = {kind: [float(params[f'machine_max_{kind}_{axis}'].split(',')[0]) for axis in 'xyze']
              for kind in ('speed', 'acceleration')}
    pos = (158., 1., 0.2)  # Assumed second calibration line. Does not affect deposited volume.
    layers = []
    feed = accel = balance = retracted = peak_z = 0.
    speeds, accelerations = [0.] * 4, [0.] * 4
    ops, optional, skipped_ops = Counter(), Counter(), Counter()
    fans, notifications, progress = [], [], []
    skipping = retracting = False
    first_walls = outlines = 0
    height = None
    for index, raw in enumerate(model.splitlines(), 1):
        line = raw.strip()
        if line == '; SKIPPABLE_START':
            require(not skipping, 'Blocco annidato')
            skipping = True
        if line == '; SKIPPABLE_END':
            require(skipping, 'Fine blocco inattesa')
            skipping = False
        if skipping:
            if line.startswith('; SKIPTYPE: '):
                optional[line.split()[-1]] += 1
            if line.split(';')[0].strip():
                skipped_ops[line.split()[0]] += 1
            continue
        if line == '; CHANGE_LAYER':
            layers.append(dict(layer=len(layers)+1, volume_mm3=0., xy_mm=0., length_mm=0.,
                               z_min=math.inf, z_max=0., x_min=math.inf, y_min=math.inf,
                               x_max=0., y_max=0., deposits=0, combined=0, diagonal_xyz=0,
                               peak_mm3_s=0., peak_deposit_z_mm_s=0., retractions=0,
                               min_segment_mm=math.inf, peak_deposit_mm_s=0.))
        if line.startswith('; ORCA_FIRST_WALLS '):
            require(not layers and not first_walls, 'Conteggio perimetri duplicato')
            first_walls = int(line.split()[-1])
            require(first_walls > 0, 'Perimetri assenti')
        if line.startswith('; ORCA_OUTLINES '):
            outlines = int(line.split()[-1])
            require(outlines > 0 and (len(layers) > 1 or outlines == first_walls), 'Contorni incoerenti')
        if line.startswith('; ORCA_HEIGHT '):
            require(height is None, 'Spessore duplicato')
            height = float(line.split()[-1])
        words = line.split(';')[0].split()
        if not words:
            continue
        op = words[0]
        ops[op] += 1
        require(op in {'G1', 'G0', 'G3', 'G17', 'G90', 'G21', 'M83', 'M73', 'M991', 'M1003',
                       'M106', 'M204', 'M109', 'M190'}, f'Comando fuori dominio {op} riga {index}')
        args = {w[0]: float(w[1:]) for w in words[1:]}
        require(len(args) == len(words)-1 and all(math.isfinite(v) for v in args.values()),
                'Argomenti duplicati o non finiti')
        if op == 'M204':
            accel = args['S']
        if op == 'M106':
            fans.append([len(layers), args['S']])
        if op == 'M991':
            notifications.append(args['P'])
        if op == 'M73' and 'L' in args:
            progress.append(args['L'])
        if op not in ('G1', 'G0', 'G3'):
            continue
        require(layers, 'Movimento fuori strato')
        l = layers[-1]
        if op == 'G3':
            require(not mode and set(args) <= set('ZIJPF') and args.get('P') == 1
                    and 'Z' in args, 'Arco non supportato')
        else:
            require(set(args) <= set('XYZEF'), 'Parametro di movimento inatteso')
        old = pos
        pos = tuple(args.get(k, v) for k, v in zip('XYZ', old))
        require(all(0 <= v <= 256 for v in pos), 'Movimento fuori piatto')
        feed = args.get('F', feed)
        require(feed > 0, 'Velocità non valida')
        e = args.get('E', 0.)
        dx, dy, dz = delta = tuple(b-a for a, b in zip(old, pos))
        xy = math.hypot(dx, dy)
        length = math.hypot(*delta)
        if mode and (length or e):
            require(accel > 0, 'Accelerazione non definita')
            for i, d in enumerate((*delta, e)):
                proportion = abs(d) / (length or abs(e))
                speeds[i] = max(speeds[i], proportion * feed / 60)
                accelerations[i] = max(accelerations[i], proportion * accel)
        if e <= 0 or not xy:
            if e < 0:
                retracted -= e
                # A wipe can split one pull into several E- commands.
                # Count the onset, independent of accumulated rounding in E.
                if not retracting:
                    l['retractions'] += 1
                retracting = True
            elif e > 0 and abs(balance + e) < 1e-4:
                retracting = False
            balance += e
            continue
        require(abs(balance) < 1e-4, 'Retrazione non compensata prima della deposizione')
        if mode:
            require(height is not None and 0.079999 <= height <= 0.280001, 'Spessore inatteso')
            section = 0.4 * height
            if l['deposits'] < (first_walls if len(layers) == 1 else outlines):
                section = (0.4 - height)*height + math.pi*(height/2)**2
            expected = section * float(params['filament_flow_ratio']) * (xy if mode == 'XY' else length)
            require(abs(e*AREA - expected) < 0.000003, 'Volume incoerente con il percorso')
            height = None
        else:
            require(not dz, 'Riferimento Studio non planare')
        for k, a, b in zip('xyz', old, pos):
            l[k+'_min'] = min(l[k+'_min'], a, b)
            l[k+'_max'] = max(l[k+'_max'], a, b)
        seconds = length * 60 / feed
        if diagonal is not None:
            # Analytical reference for the 12 mm ramp centred at X=128.
            # Test actual rounded G1 endpoints instead of trusting the writer.
            for x, y, z in (old, pos):
                target = 0.2 + (len(layers)-1) * (1.4+(x-122)/30) / 9
                require(abs(z-target) <= 0.000002, 'Quota fuori rampa')
            if dx and dy:
                require(abs(dx+dy) <= 0.000002, 'Direzione diagonale errata')
                if len(layers) > 1:
                    require(dz*dx > 0, 'Variazione Z mancante o invertita')
                    diagonal.append(dict(source=mode, layer=len(layers), model_line=index,
                                         x0=old[0], y0=old[1], z0=old[2], x1=pos[0],
                                         y1=pos[1], z1=pos[2], e_mm=e, feed_mm_min=feed,
                                         vz_mm_s=dz/seconds, flow_mm3_s=e*AREA/seconds))
        l['deposits'] += 1
        l['combined'] += int(bool(dz))
        l['diagonal_xyz'] += int(bool(dx and dy and dz))
        l['xy_mm'] += xy
        l['length_mm'] += length
        l['volume_mm3'] += e * AREA
        l['peak_mm3_s'] = max(l['peak_mm3_s'], e * AREA / seconds)
        l['peak_deposit_z_mm_s'] = max(l['peak_deposit_z_mm_s'], abs(dz) / seconds)
        l['peak_deposit_mm_s'] = max(l['peak_deposit_mm_s'], feed / 60)
        l['min_segment_mm'] = min(l['min_segment_mm'], length)
        peak_z = max(peak_z, l['peak_deposit_z_mm_s'])
    require(layers and all(l['deposits'] for l in layers) and not skipping and height is None,
            'Modello incompleto')
    require(progress == list(range(1, len(layers)+1)) and notifications == list(range(len(layers))),
            'Notifiche strati incoerenti')
    require(layers[0]['z_min'] == layers[0]['z_max'] == 0.2, 'Primo strato inatteso')
    require(abs(balance + float(params['retraction_length'])) < 1e-4, 'Retrazione finale errata')
    totals = {k: sum(l[k] for l in layers) for k in
              ('volume_mm3', 'deposits', 'combined', 'diagonal_xyz', 'xy_mm', 'retractions')}
    require(abs(totals['retractions'] * float(params['retraction_length']) - retracted) < 1e-4,
            'Totale retrazioni diverso dalla lunghezza attesa')
    flow = max(l['peak_mm3_s'] for l in layers)
    if mode:
        for kind, peaks in [('speed', speeds), ('acceleration', accelerations)]:
            require(all(v <= cap + 1e-5 for v, cap in zip(peaks, limits[kind])), f'Limite {kind}')
        require(flow <= float(params['filament_max_volumetric_speed']), 'Portata eccessiva')
        totals.update(speed_xyze=speeds, acceleration_xyze=accelerations)
    return dict(**totals, peak_mm3_s=flow, peak_deposit_z_mm_s=peak_z, layers=layers,
                retracted_mm=retracted, final_balance_mm=balance, ops=ops, optional=optional,
                skipped_ops=skipped_ops, fan_commands=fans, last_xyz=pos,
                max_z=max(l['z_max'] for l in layers))


def compare_sequences(ref, candidate, studio_top, rust_top):
    require(commands(ref[0]) == commands(candidate[0]), 'Sequenza di avvio diversa')
    a, b = commands(ref[1]), commands(candidate[1])
    changes = []
    for left, right in zip(a, b, strict=True):
        if left == right:
            continue
        x, y = left.split(), right.split()
        require(x[0] == y[0] == 'G1' and x[1].startswith('Z') and y[1].startswith('Z')
                and x[2:] == y[2:], f'Fine stampa diversa {left} / {right}')
        offset = float(x[1][1:]) - studio_top
        require(any(abs(offset-h) < 1e-5 for h in (0.4, 100, 98))
                and abs(float(y[1][1:])-rust_top-offset) < 1e-5, 'Quota di uscita inattesa')
        changes.append(dict(studio=left, rust=right))
    if abs(studio_top - rust_top) > 1e-5:
        require(len(changes) == 3, 'Quote di uscita non adattate al pezzo')
    return changes


def service_signatures(model, report, rust, paths=None):
    """Check optional branches separately from the unconditional move counters."""
    layers = model.split('; CHANGE_LAYER\n')[1:]
    require(len(layers) == len(report['layers']), 'Strati incoerenti')
    signatures, recovery = [], []
    for i, layer in enumerate(layers):
        recovery.extend((i, op) for op in commands(layer) if op.startswith('M1003 '))
        block, = re.findall(r'; SKIPPABLE_START\n(.*?); SKIPPABLE_END\n', layer, re.S)
        lift = report['layers'][i]['z_max'] + 0.4
        normalized = []
        for op in commands(block):
            if op.startswith('M73 P'):
                continue
            # Studio can insert a full-speed fan command inside the
            # timelapse branch at a bridge. Record separately from motion.
            if (not rust and op == 'M106 S255' and normalized
                    and 'M1002 judge_flag timelapse_record_flag' in normalized and 'M623' not in normalized):
                report.setdefault('service_fans', []).append([i+1, op, normalized[-1]])
                continue
            if op.startswith('G1 Z') or (i >= 3 and op.startswith('G0 Z')):
                z = op.split()[1]
                require(abs(float(z[1:])-lift) <= 0.000002, 'Quota servizio inattesa')
                op = op.replace(z, 'Z@lift@', 1)
            normalized.append(op)
        signatures.append(normalized)
        if rust:
            before, after = split_once(layer, '; ORCA_SERVICE_BEGIN\n')
            service, _ = split_once(after, '; ORCA_SERVICE_END\n')
            ops = commands(before)
            require(ops[-1].startswith('G1 Z') and abs(float(ops[-1].split()[1][1:])-lift) < 2e-6,
                    'Sollevamento mancante prima del servizio')
            require(next(o for o in reversed(ops) if o.startswith('G1 E')).startswith('G1 E-'),
                    'Servizio senza retrazione')
            xy = next(o for o in reversed(ops) if o.startswith('G1 X')).split()[1:3]
            resume = commands(split_once(service, '; SKIPPABLE_END\n')[1])
            require(resume == ['G90', 'M83', 'M204 S1500', ops[-1], f'G1 {xy[0]} {xy[1]} F6000'],
                    'Rientro dal servizio incoerente')
            entry = tuple(float(v[1:]) for v in (*xy, ops[-1].split()[1]))
            rows = audit(commands(block), resume, entry, i+1, report['layers'][i]['z_max'])
            if paths is not None:
                paths.extend(dict(layer=i+1, **row) for row in rows)
    require(recovery == [(1, 'M1003 S1'), (len(layers)-1, 'M1003 S0')], 'Sequenza M1003 errata')
    return signatures


def compare_firmware(studio, candidate):
    # The reference may have more planar layers. Compare the corresponding
    # phase, including all repetitions of the post-third-layer branch.
    require(len(studio) >= 4 and len(candidate) >= 4, 'Prova firmware incompleta')
    for sequence in [studio, candidate]:
        require(all(layer == sequence[3] for layer in sequence[3:]),
                'Ramo firmware tardivo incoerente')
    require(studio[:4] == candidate[:4], 'Sequenza condizionale diversa da Studio')


def csv_table(path, rows):
    with path.open('w', newline='', encoding='utf-8') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0], lineterminator='\n')
        writer.writeheader()
        writer.writerows(rows)


def capabilities(bbl, firmware):
    # This file describes Studio's UI features, not the machine's interpreter.
    path = bbl.resolve().parents[1] / 'printers' / 'N2S.json'
    data = path.read_bytes()
    require(digest(data) == '8389d4fcb58bb552872c39280beb5bc4e5d85305dde720042ce25bb23fa7c85a',
            'Tabella N2S di Studio diversa dalla revisione controllata')
    entries = json.loads(data)
    base = entries['00.00.00.00']
    opts = base['print']
    require(base['model_id'] == 'N2S' and base['display_name'] == 'Bambu Lab A1',
            'Profilo macchina errato')
    require(firmware is None or re.fullmatch(r'[0-9]{2}(?:[.][0-9]{2}){3}', firmware),
            'Versione firmware non valida')
    return dict(model=base['model_id'], firmware_reported=firmware,
                exact_entry=firmware in entries, studio_entries=list(entries),
                sha256=digest(data), firmware_execution_verified=False,
                base_wrapping_detection=base['support_wrapping_detection'],
                base_features={k: opts[k] for k in ('support_timelapse', 'support_bed_leveling',
                               'support_auto_recovery_step_loss', 'nozzle_temp_range',
                               'bed_temperature_limit', 'support_first_layer_inspect')})


def run(studio, bbl, output, repeats=3, firmware_version=None, advanced=False, sandwich=False):
    require(1 <= repeats <= 10, 'Numero di ripetizioni fuori intervallo')
    device = capabilities(bbl, firmware_version)
    output = output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    rust = output / 'rust'
    advanced = advanced or sandwich
    overrides = dict(top_shell_layers="3", top_shell_thickness="0") if advanced else {}
    if sandwich:
        overrides.update(wall_loops="3", sparse_infill_pattern="grid", sparse_infill_density="30%",
                         bottom_shell_layers="2", top_shell_layers="2")
    subprocess.run(['cargo', 'run', '--release', '--locked', '--offline', '--example', 'a1_lab', '--',
                    str(rust)] + (['--sandwich'] if sandwich else ['--controls'] + (['--advanced'] if advanced else [])), cwd=ROOT, check=True)
    results = dict(advanced=advanced, process_overrides=overrides, studio_version=VERSION, repeats=repeats, physical_tested=False, device=device,
                   profile=json.loads((ROOT/'profiles/a1/sources.json').read_bytes()), cases={})
    table, layers, matrix, xyz = [], [], [], []
    for case in (('Ramp', 'Wave', 'Dome', 'Saddle') if sandwich else CASES):
        stl = rust / (case+'.stl')
        group = dict(stl_sha256=digest(stl.read_bytes()), studio=[], rust={})
        results['cases'][case] = group
        profiles, sequences, firmware = [], [], []
        for i in range(repeats):
            folder = output / 'studio' / case / str(i+1)
            data, code = studio_reference(studio, bbl, stl, folder, overrides)
            require(digest(data) == group['stl_sha256'], 'Modello differente')
            require(json.loads((folder/'sources.json').read_bytes()) == results['profile'],
                    'Profili differenti')
            config, params, start, body, end = studio_blocks(code.decode().replace('\r\n', '\n'), overrides)
            profiles.append([line.rstrip() for line in config.splitlines()])
            sequences.append((start, end))
            ref = metrics(body, params)
            firmware.append(service_signatures(body, ref, False))
            require(sandwich or not ref.get('service_fans'), 'Ventola di servizio inattesa')
            ref.update(gcode_sha256=digest(code),
                       glfw_warning='glfwInit return error' in (folder/'studio.log').read_text(errors='replace'))
            group['studio'].append(ref)
        for method, mode in MODES.items():
            path = rust / f'{case}-{method}.experimental.gcode'
            code = path.read_bytes()
            cfg, start, body, end = rust_blocks(code, mode)
            require(('; ORCA_VARIABLE_PATHS ' in body) == advanced, 'Motore inatteso')
            require(all(cfg.splitlines() == p for p in profiles), 'Configurazione diversa')
            require(commands(body)[:5] == ['G21', 'G90', 'M83', 'M190 S65', 'M109 S220'],
                    'Stato o temperature iniziali diverse')
            segments = [] if case == 'Diagonal' else None
            report = metrics(body, params, mode, segments)
            if segments is not None:
                require(len(report['layers']) == 10 and report['retractions'] <= 2*group['studio'][0]['retractions'],
                        'Strati o retrazioni diagonali inattesi')
                for i in range(2, 11):
                    directions = {r['vz_mm_s'] > 0 for r in segments if r['layer'] == i}
                    require(len(directions) == 2, 'Diagonali in salita o discesa mancanti')
                xyz.extend(segments)
            report.update(gcode_sha256=digest(code),
                          archive_sha256=archive_check(Path(str(path)+'.3mf'), code, len(report['layers'])))
            report['shutdown_changes'] = []
            for seq, ref in zip(sequences, group['studio']):
                report['shutdown_changes'].append(compare_sequences(
                    seq, (start, end), ref['max_z'], report['max_z']))
                for k in ('x_min', 'x_max', 'y_min', 'y_max'):
                    require(abs(ref['layers'][0][k] - report['layers'][0][k]) <= 0.01,
                            'Impronta del primo strato diversa')
            paths = []
            signature = service_signatures(body, report, True, paths)
            matrix.extend(dict(case=case, source=mode, **row) for row in paths)
            for reference in firmware:
                compare_firmware(reference, signature)
            report.update(verified_service_layers=len(signature), recovery_verified=True)
            group['rust'][mode] = report
        reference_volumes = [s['volume_mm3'] for s in group['studio']]
        median = statistics.median(reference_volumes)
        first = statistics.median(s['layers'][0]['volume_mm3'] for s in group['studio'])
        pulls = statistics.median(s['retractions'] for s in group['studio'])
        group.update(studio_mm3_median=median, studio_mm3_min=min(reference_volumes),
                     studio_mm3_max=max(reference_volumes), config_keys=len(params))
        rows = [(f'Studio-{i+1}', r) for i, r in enumerate(group['studio'])]
        for label, item in rows + list(group['rust'].items()):
            first_delta = 100*(item['layers'][0]['volume_mm3']/first-1)
            ratio = item['retractions']/pulls
            if label in MODES.values() and case in ('Flat', 'Hole', 'Cube'):
                require(abs(first_delta) <= 3 and abs(100*(item['volume_mm3']/median-1)) <= 3
                        and ratio <= 2, f'Soglie di regressione superate: {case} {label}')
            table.append(dict(case=case, source=label, layers=len(item['layers']),
                              first_layer_delta_pct=first_delta, retraction_ratio=ratio,
                              m204_count=item['ops']['M204'],
                              timelapse=item['optional']['timelapse'],
                              head_wrap_detect=item['optional']['head_wrap_detect'],
                              delta_vs_studio_median_pct=100*(item['volume_mm3']/median-1),
                              **{k: item[k] for k in ('volume_mm3', 'peak_mm3_s', 'max_z',
                                 'peak_deposit_z_mm_s', 'deposits', 'combined', 'diagonal_xyz',
                                 'retractions', 'retracted_mm', 'final_balance_mm', 'gcode_sha256')}))
            layers.extend(dict(case=case, source=label, **l) for l in item['layers'])
        print(f"{case:7} Studio {median:7.3f} mm³ | XY {group['rust']['XY']['volume_mm3']:7.3f} "
              f"| XYZ {group['rust']['XYZ']['volume_mm3']:7.3f}")
    require(sandwich or results['cases']['Ramp']['stl_sha256'] == results['cases']['Diagonal']['stl_sha256'],
            'La prova diagonale deve usare la stessa rampa')
    results_dir = output / 'results'
    results_dir.mkdir()
    save(results_dir/'metrics.json', results)
    csv_table(results_dir/'summary.csv', table)
    csv_table(results_dir/'layers.csv', layers)
    csv_table(results_dir/'branches.csv', matrix)
    if xyz:
        csv_table(results_dir/'xyz.csv', xyz)
    print(f'Analisi completata. Nessun collaudo fisico. Dati in {results_dir}')


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('--studio', type=Path, required=True)
    cli.add_argument('--bbl', type=Path, required=True)
    cli.add_argument('--firmware', help='Versione A1 dichiarata, senza collegamento alla macchina')
    cli.add_argument('--sandwich', action='store_true', help='Tre pareti, due strati pieni e griglia al 30%')
    cli.add_argument('--advanced', action='store_true', help='Confronta il pianificatore avanzato A1 CAD')
    cli.add_argument('--repeats', type=int, default=3)
    cli.add_argument('output', type=Path, help='Nuova cartella, solo uso offline')
    args = cli.parse_args()
    run(args.studio, args.bbl, args.output, args.repeats, args.firmware, args.advanced, args.sandwich)
