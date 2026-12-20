"""Check placement, sliced archives and display payloads against OrcaSlicer 2.5.4."""
import argparse
import base64
from collections import Counter
import csv
import hashlib
from io import BytesIO
import json
from pathlib import Path
import re
import subprocess
import tempfile
from xml.etree import ElementTree
from zipfile import ZipFile

from PIL import Image
from bridge_support_benchmark import check_version
from compare_reference import parse
from preset_frequency import scan
from reference_suite import reference

ROOT = Path('fixtures').resolve()
BINARY = Path('target/release/examples/inspect').resolve()


def adapter(source, folder):
    # The CLI has no rendering callback. Compile the two firmware encoders
    # directly from the supplied upstream checkout with an RGBA stdin adapter.
    cpp = (source/'src/libslic3r/GCode/Thumbnails.cpp').read_text()
    def section(start, end):
        offset = cpp.index(start)
        return cpp[offset:cpp.index(end, offset)]

    code = r'''
#include <algorithm>
#include <cstdlib>
#include <cstring>
#include <iostream>
#include <memory>
#include <sstream>
#include <string>
#include <vector>
#include <cstdint>
using namespace std::literals;
struct ThumbnailData { unsigned width, height; std::vector<unsigned char> pixels; };
struct CompressedImageBuffer {
    void *data = nullptr;
    size_t size = 0;
    virtual ~CompressedImageBuffer() {}
    virtual std::string_view tag() const = 0;
};
std::string get_hex(const unsigned int);
std::string rjust(std::string, unsigned int, char);
'''
    code += section('struct CompressedBIQU', 'std::unique_ptr<CompressedImageBuffer> compress_thumbnail_png')
    code += section('int ColPic_EncodeStr(', 'std::unique_ptr<CompressedImageBuffer> compress_thumbnail(const')
    code += section('typedef struct\n{\n    unsigned short colo16;', 'std::pair<GCodeThumbnailDefinitionsList')
    # Each BTT row has a semicolon and CRLF. Bound the final memory copy
    # to the string plus its terminator, without changing any emitted row.
    code = code.replace('data.height * (row_size + 4) + 1', 'data.height * (row_size + 3) + 1')
    code += r'''
int main(int argc, char **argv){
    ThumbnailData p{unsigned(std::stoul(argv[1])), unsigned(std::stoul(argv[2])), {}};
    p.pixels.resize(p.width*p.height*4);
    if(!std::cin.read((char*)p.pixels.data(),p.pixels.size())) return 1;
    auto b = compress_thumbnail_btt_tft(p);
    auto c = compress_thumbnail_colpic(p);
    std::cout << (const char*)b->data << (const char*)c->data;
}
'''
    path = folder/'encoder.cpp'
    path.write_text(code)
    executable = folder/'encoder'
    subprocess.run(['g++', '-std=c++17', '-O2', path, '-o', executable], check=True)
    return executable


def simulate(folder, model, settings, *args):
    profile = folder/'rust.json'
    profile.write_text(json.dumps(settings))
    return subprocess.run([BINARY, ROOT/(model+'.stl'), '--profile', profile, *args],
                          capture_output=True, check=True).stdout


def images(folder, encoder, model, w, h):
    size = f'{w}x{h}'
    settings = {'thumbnails': [size+'/'+k for k in ['PNG', 'JPG', 'QOI', 'COLPIC', 'BTT_TFT']],
                'filament_colour': '#2987D8'}
    code = simulate(folder, model, settings)
    blocks = re.findall(rb'; (thumbnail\w*) begin (\d+x\d+) (\d+)\n((?:; [A-Za-z0-9+/=]+\n)+); \1 end', code)
    assert len(blocks) == 3
    for (tag, dims, length, payload), expected in zip(blocks, ['PNG', 'JPEG', 'QOI']):
        rows = [line[2:] for line in payload.splitlines()]
        assert all(len(line) == 78 for line in rows[:-1]) and 0 < len(rows[-1]) <= 78
        encoded = b''.join(rows)
        assert len(encoded) == int(length) and dims.decode() == size
        raw = base64.b64decode(encoded, validate=True)
        if expected == 'QOI':
            assert raw[:4] == b'qoif' and raw[4:12] == w.to_bytes(4, 'big') + h.to_bytes(4, 'big')
            continue
        image = Image.open(BytesIO(raw))
        image.load()
        assert image.size == (w, h) and image.format == expected
        if expected == 'PNG':
            assert image.mode == 'RGBA' and image.getextrema()[3] == (0, 255)
            rgba = image.transpose(Image.Transpose.FLIP_TOP_BOTTOM).tobytes()
    btt = code.split(f';{w:04x}{h:04x}\r\n'.encode())[1].split(b'; bigtree thumbnail end\r\n')[0]
    colpic = code.split(b';gimage:')[1].split(b'\n')[0]
    result = subprocess.run([encoder, str(w), str(h)], check=True, input=rgba, capture_output=True)
    assert result.stdout == btt + colpic, (model, size, len(result.stdout), len(btt), len(colpic))
    return dict(model=model, size=size, btt_bytes=len(btt), colpic_bytes=len(colpic))


def center(code, orca):
    x, y, right, top = parse(code, orca)[0].bounds()
    return ((x+right)/2, (y+top)/2)


def positions(orca, work):
    points = [(0, 1), (.25, .75), (.1, .1), (.01, .99), (.12, .45), (.4, .6), (1, 0),
                 (.5, .5), (.501, .499), (.9, .7), (0, 0), (.7, .5), (.3, .5), (.5, .05)]
    for support in [None, 'normal(auto)', 'tree(auto)']:
        for x, y in points:
            with tempfile.TemporaryDirectory(dir=work) as tmp:
                folder = Path(tmp)
                prefs = dict(best_object_pos=f'{x},{y}', brim_type='no_brim')
                if support:
                    prefs.update(enable_support=1, support_type=support)
                code = reference(orca, ROOT/'cube.stl', 'arachne', folder, raw=True, overrides=prefs | dict(arrange=1))
                rust = simulate(folder, 'cube', prefs | dict(printable_area=['0x0','200x0','200x200','0x200']), '--arrange', '1')
                rx, ry = center(rust.decode(), False)
                ox, oy = center(code, True)
                yield dict(support=support or "off", x=x, y=y, rust_x=rx, rust_y=ry, orca_x=ox, orca_y=oy, error_mm=max(abs(rx-ox), abs(ry-oy)))


def archives(orca, folder):
    reference(orca, ROOT/'cube.stl', 'arachne', folder, raw=True, overrides=dict(export_3mf='sample.3mf'))
    simulate(folder, 'cube', dict(use_3mf=True), '--simulation-dir', folder)
    for name in ['sample.3mf', 'cube.simulation.gcode.3mf']:
        with ZipFile(folder/name) as archive:
            assert archive.testzip() is None
            for key in ['[Content_Types].xml', '_rels/.rels', '3D/3dmodel.model', 'Metadata/slice_info.config']:
                ElementTree.fromstring(archive.read(key))
            config = ElementTree.fromstring(archive.read('Metadata/model_settings.config'))
            path = config.find("./plate/metadata[@key='gcode_file']").attrib['value']
            relation = ElementTree.fromstring(archive.read('Metadata/_rels/model_settings.config.rels'))
            assert any(r.attrib['Target'] == '/'+path for r in relation)
            assert path == 'Metadata/plate_1.gcode'
            checksum = hashlib.md5(archive.read(path), usedforsecurity=False).hexdigest().upper()
            assert checksum == archive.read(path+'.md5').decode()
    info = subprocess.run([orca, '--info', 'cube.simulation.gcode.3mf'], cwd=folder, text=True,
                          capture_output=True, check=True)
    assert 'manifold = yes' in info.stdout and 'number_of_facets = 12' in info.stdout
    print('Two archives with matching G-code paths, relationships and valid checksums')


def presets(tar):
    counter = Counter()
    def visit(_, group, profile):
        values = {k: profile[k] for k in ['thumbnails', 'thumbnails_format', 'best_object_pos', 'use_3mf'] if k in profile}
        if values:
            counter[json.dumps(values, sort_keys=True)] += 1
    scan(tar, visit)
    output = subprocess.run([BINARY.with_name('preset_check')], text=True, capture_output=True,
                            input='\n'.join(counter), check=True).stdout.splitlines()
    for profile, row in zip(counter, output, strict=True):
        assert json.loads(row).get('inactive') == [], (profile, row)
    print(len(counter), 'combinations from', sum(counter.values()), 'profiles')


def table(path, rows):
    with path.open('w', newline='') as file:
        writer = csv.DictWriter(file, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('source', type=Path)
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--archive', type=Path)
    args = parser.parse_args()
    orca = args.orca.resolve()
    check_version(orca)
    with tempfile.TemporaryDirectory(dir=ROOT) as temp:
        work = Path(temp)
        executable = adapter(args.source, work)
        checks = [images(work, executable, model, w, h) for model in ['cube', 'bracket', 'hole', 'cylinder']
                  for w, h in [(48,48), (144,96), (300,300)]]
        table(args.csv, checks)
        print(len(checks), 'matching BTT and ColPic pairs')
        archives(orca, work)
        points = list(positions(orca, work))
        table(args.csv.with_suffix('.positions.csv'), points)
        print(len(points), 'positions, worst error in mm', max(row['error_mm'] for row in points))
        if args.archive:
            presets(args.archive)
        assert all(row['error_mm'] <= 0.001 for row in points)
