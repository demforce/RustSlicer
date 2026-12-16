"""Generate the desktop A1 preset from a verified Studio slice of samples/ridge.stl."""
import argparse
import json
from pathlib import Path
import re
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from a1_profiles import import_profiles
from a1_compare import ROOT, studio_blocks, studio_reference, require


def replace_one(data, key, value):
    require(data.count(key) == 1, 'Campo mancante o ambiguo ' + key)
    return data.replace(key, value)


def templates(archive):
    names = {
        'types': '[Content_Types].xml',
        'root': '_rels/.rels',
        'plate': 'Metadata/_rels/model_settings.config.rels',
        'model': 'Metadata/model_settings.config',
        'slice': 'Metadata/slice_info.config',
    }
    result = {key + '.xml': archive.read(path).decode() for key, path in names.items()}
    info = result['slice.xml']
    require('key="X-BBL-Client-Version" value="02.09.02.65"' in info, 'Versione Studio inattesa')
    for key in ['prediction', 'weight', 'first_layer_time', 'printer_model_id']:
        info = re.sub(f'key="{key}" value="[^"]*"', f'key="{key}" value="@{key}@"', info)
    for key in ['used_m', 'used_g', 'layer_ranges']:
        info = re.sub(f'{key}="[^"]*"', f'{key}="@{key}@"', info)
    result['slice.xml'] = info.replace('model.stl', 'OrcaRust-A1')
    model = result['model.xml'].replace('face_count="12"', 'face_count="@count@"')
    model = replace_one(model, '1 0 0 14 0 1 0 14 0 0 1 1 0 0 0 1',
                        '1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1')
    model = re.sub('source_offset_(.)" value="[^"]+"', r'source_offset_\1" value="0"', model)
    result['model.xml'] = re.sub(' uuid="[^"]*"', '', model).replace('model.stl', 'OrcaRust-A1')
    return result


def services(model):
    """Keep the rendered commands from three distinct Studio layer phases."""
    files = {}
    layers = model.split('; CHANGE_LAYER\n')[1:]
    require(len(layers) == 10, 'Numero strati di riferimento inatteso')
    for i, layer in enumerate(layers):
        block, = re.findall(r'; SKIPPABLE_START\n(.*?); SKIPPABLE_END', layer, re.S)
        lines = []
        for raw in block.splitlines():
            line = raw.strip()
            if line.startswith('; SKIPTYPE:'):
                lines.append(line)
            command = line.split(';')[0].strip()
            if command and not command.startswith('M73 P'):
                lines.append(' '.join(command.split()))
        text = '\n'.join(lines) + '\n'
        text = replace_one(text, 'G1 X0 Y128 F18000', 'G1 X0 Y@CY@ F18000')
        lift = f'{(i+3)/5:g}'
        text = replace_one(text, f'G1 Z{lift}\n', 'G1 Z@LIFT@\n')
        if i >= 3:
            require(text.count(f'G0 Z{lift} F4000') == 2, 'Quota servizio inattesa')
            text = text.replace(f'G0 Z{lift} F4000', 'G0 Z@LIFT@ F4000')
        name = 'early' if i < 2 else 'third' if i == 2 else 'late'
        require(files.setdefault(name + '.txt', text) == text, 'Servizio A1 non ripetibile')
    return files


def render(source, bbl):
    with TemporaryDirectory() as tmp:
        import_profiles(bbl, Path(tmp))
        for name in ('sources', 'machine', 'process', 'filament'):
            require(json.loads((source / (name + '.json')).read_bytes()) ==
                    json.loads((Path(tmp) / (name + '.json')).read_bytes()), 'Preset inatteso')
    require((source / 'model.stl').read_bytes() == (ROOT / 'samples/ridge.stl').read_bytes(),
            'Usare ridge.stl')
    with ZipFile(source / 'reference.3mf') as archive:
        raw = archive.read('Metadata/plate_1.gcode')
        project = json.loads(archive.read('Metadata/project_settings.config'))
        files = templates(archive)
    require(raw == (source / 'plate_1.gcode').read_bytes(), 'G-code diverso nel 3MF')
    config, _, start, model, end = studio_blocks(raw.decode().replace('\r\n', '\n'))
    files.update(services(model))
    start = replace_one(start, 'G29 A1 X124 Y124 I8 J8', 'G29 A1 X@X@ Y@Y@ I@W@ J@D@')
    for key, value in [('G1 Z2.4 F900', 'G1 Z@LIFT@ F900'), ('G1 X0 Y128 F18000', 'G1 X0 Y@CY@ F18000'),
                       ('G1 Z102 F600', 'G1 Z@HIGH@ F600'), ('G1 Z100\n', 'G1 Z@PARK@\n')]:
        end = replace_one(end, key, value)
    files.update({
        'start.txt': start, 'end.txt': end, 'config.txt': config,
        'sources.json': (source / 'sources.json').read_text(encoding='utf-8'),
        'project.json': json.dumps(project, indent=2, sort_keys=True, ensure_ascii=False),
    })
    out = ROOT / 'profiles/a1'
    out.mkdir(exist_ok=True, parents=True)
    for name, value in files.items():
        data = ''.join(line.rstrip() + '\n' for line in value.rstrip().splitlines())
        (out / name).write_bytes(data.encode('utf-8'))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    parser.add_argument('bbl', type=Path)
    parser.add_argument('--studio', type=Path, help='Generate the reference in a new source folder')
    args = parser.parse_args()
    if args.studio:
        studio_reference(args.studio, args.bbl, ROOT / 'samples/ridge.stl', args.source)
    render(args.source, args.bbl)
