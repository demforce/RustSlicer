"""Group the first validation failure for each rejected OrcaSlicer preset."""
import argparse
import csv
import json
from collections import Counter, defaultdict
from pathlib import Path


def group(error):
    # A range violation is not a request to silently clamp the value.
    field, _, detail = error.partition(':')
    field = field.removeprefix('Valore non valido per ').rstrip('.')
    if field in ('Larghezza del ponte inferiore allo spessore dello strato',
                 'Larghezza di estrusione incompatibile con lo strato', 'Primo strato non valido'):
        return 4, 'Abbinamento di ugello, larghezza e altezza'
    if field.startswith('Altezza strato superiore al diametro'):
        return 4, 'Abbinamento di ugello, larghezza e altezza'
    if field.startswith('Preset ') and field.endswith(' mancante'):
        return 1, 'Riferimenti predefiniti mancanti'
    if field in ('Pulizia ugello incompatibile con retrazione firmware',
                 'G92 E0 al cambio strato richiede l’estrusione relativa'):
        return 2, 'Retrazione firmware e azzeramento di E'
    if field in ('complete_print_exhaust_fan_speed', 'during_print_exhaust_fan_speed',
                 'fan_max_speed', 'retraction_distances_when_cut'):
        return 3, 'Ventole e retrazione al taglio fuori intervallo'
    if field == 'Valore non supportato per support_type':
        return 6, 'Supporti manuali'
    if field in ('extruder_type', 'nozzle_diameter', 'deretraction_speed', 'default_nozzle_volume_type',
                 'retract_before_wipe', 'enable_overhang_bridge_fan', 'extruder_offset') and (
                     'un solo' in detail or 'una sola' in detail or (field == 'nozzle_diameter' and ',' in detail)):
        return 7, 'Più estrusori o più valori per opzione'
    return 5, 'Valori fuori limite, incompatibili o da verificare'


def classify(catalog, pairs):
    recovered, failures = set(), defaultdict(set)
    with pairs.open(newline='') as stream:
        for r in csv.DictReader(stream):
            key = r['vendor'], r['process']
            if r['accepted'] == 'True':
                recovered.add(key)
            elif r['machine'] and r['error']:
                failures[key].add(r['error'])
    with catalog.open(newline='') as stream:
        for row in csv.DictReader(stream):
            if row['accepted'] == 'True':
                continue
            priority, title = group(row['error'])
            key = row['vendor'], row['name']
            paired = row['kind'] == 'process' and key in recovered
            after = ''
            # For width and layer failures, if all declared printers agree
            # on a different blocker, group the process with that blocker.
            if priority == 4 and row['kind'] == 'process' and not paired and len(failures[key]) == 1:
                after = next(iter(failures[key]))
                priority, title = group(after)
            yield dict(priority=priority, group=title, vendor=row['vendor'], kind=row['kind'],
                       name=row['name'], accepted_with_machine=paired, first_error=row['error'],
                       error_with_machine=after)


def verified_cases(files):
    """Only credit a successful export of this exact preset, once per category."""
    for path in files:
        with path.open(newline='') as stream:
            for row in csv.DictReader(stream):
                if not row.get('sha256') or int(row['layers']) < 1 or row.get('incompatible') == 'True':
                    continue
                if 'selection' in row:
                    selection = json.loads(row['selection'])
                    kind, name = next((kind, selection[key]) for kind, key in
                                      [('process', 'print_settings_id'), ('filament', 'filament_settings_id'),
                                       ('machine', 'printer_settings_id')] if key in selection)
                else:
                    kind, name = row.get('kind', 'machine'), row['name']
                choice = row.get('choice') or row['correction']
                if kind == 'process' and row.get('machine') and not choice.startswith('{'):
                    choice = f"printer_settings_id={row['machine']}, {choice}"
                yield (row['vendor'], kind, name), choice


def report(catalog, pairs, output, simulations=None):
    rows = sorted(classify(catalog, pairs), key=lambda r: r['priority'])
    proofs = defaultdict(set)
    if simulations:
        for key, choice in verified_cases(simulations):
            proofs[key].add(choice)
    for row in rows:
        key = row['vendor'], row['kind'], row['name']
        row['simulated_with'] = ', '.join(sorted(proofs.get(key, ())))
    with output.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=['priority', 'group', 'vendor', 'kind', 'name',
                                                     'accepted_with_machine', 'first_error', 'error_with_machine',
                                                     'simulated_with'])
        writer.writeheader()
        writer.writerows(rows)
    groups = Counter((r['priority'], r['group']) for r in rows)
    resolved = Counter(r['priority'] for r in rows if r['accepted_with_machine'])
    edited = Counter(r['priority'] for r in rows if r['simulated_with'] and not r['accepted_with_machine'])
    print('## Priorità per i preset FFF\n')
    print(f'Il controllo dei preset singoli registra {len(rows)} rifiuti. '
          f'Fra questi, {sum(resolved.values())} processi funzionano già con almeno una macchina indicata dal produttore. '
          'Ogni preset compare una sola volta. Per gli errori di larghezza e altezza, il gruppo tiene conto del vincolo comune a tutte le macchine provate. Il CSV conserva anche il primo errore. '
          'Correggerlo può far emergere altri vincoli.\n')
    extra = ' Simulati dopo una scelta esplicita | Da verificare |' if simulations else ''
    print('| Gruppo | Vincolo | Rifiutati singolarmente | Accettati con macchina |' + extra)
    print('|---:|---|---:|---:|' + ('---:|---:|' if simulations else ''))
    for (number, title), count in groups.items():
        left = count - resolved[number] - edited[number]
        extra = f' {edited[number]} | {left} |' if simulations else ''
        print(f'| {number} | {title} | {count} | {resolved[number]} |' + extra)
    if simulations:
        left = len(rows) - sum(resolved.values()) - sum(edited.values())
        print(f'\nLe simulazioni con modifiche esplicite coprono {sum(edited.values())} preset aggiuntivi. '
              f'Per **{left} preset** manca ancora un riscontro tra quelli descritti nella tabella. La colonna `simulated_with` del CSV indica le scelte provate. '
              'Le simulazioni dei singoli materiali usano la macchina di base.')
    print('\nIl controllo con macchina include le coppie con avvisi. La scelta automatica richiede una combinazione senza avvisi. '
          'Per gli estrusori multipli si contano solo le simulazioni senza incompatibilità dichiarate.\n')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('catalog', type=Path)
    parser.add_argument('pairs', type=Path)
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--simulations', type=Path, nargs='+', help='CSV exports from reference, conflict, height and single-tool audits')
    args = parser.parse_args()
    report(args.catalog, args.pairs, args.csv, args.simulations)
