"""Compare Rust preset choices with isolated OrcaSlicer v2.5.4 C++ functions."""
import argparse
import csv
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import tempfile

HASHES = {
    'Preset.cpp': '4de7b4aacd90882670541c12e2f28f3de05bf203a18272f13cefaef9d9e681c1',
    'PrintConfig.cpp': 'd24db8d744e567bf1156d432acbbea7b2ad178d6b6b350eecf8707c1ce3fab54',
    'PresetBundle.cpp': 'a5f597a51e256b0da1fcc898e845ef6c9fd54edc084126cb5e3914c81b6888f0',
}

# Small stand-ins for the config containers and ASCII trimming/splitting.
# Alias derivation, exclusions and process expansion come from the pinned tag.
TYPES = r"""
#include <algorithm>
#include <iomanip>
#include <iostream>
#include <map>
#include <set>
#include <string>
#include <vector>
namespace boost {
    void trim_right(std::string& s) {s.erase(s.find_last_not_of(" \t")+1);}
    const bool token_compress_on=true;
    char is_any_of(const char* x) {return *x;}
    void trim(std::string& s) {trim_right(s);s.erase(0,s.find_first_not_of(" \t"));}
    void split(std::vector<std::string>& parts,const std::string& s,char c,bool) {
        size_t a=0;
        while(a<s.size()) {
            auto b=s.find(c,a);
            parts.push_back(s.substr(a,b-a));
            if(b==s.npos)break;
            a=s.find_first_not_of(c,b);
        }
    }
}
struct Column {virtual ~Column()=default;};
struct ConfigOptionStrings:Column {
    std::vector<std::string> values;
    const std::string& get_at(size_t i) const {return values.at(i);}
};
struct ConfigOptionInts:Column {std::vector<int> values;};
struct DynamicPrintConfig {
    ConfigOptionStrings printers, variants, groups;
    ConfigOptionInts ids;
    Column* option(const std::string& key) {
        if(key=="print_extruder_id")return &ids;
        if(key=="print_extruder_variant")return &variants;
        if(key=="extruder_variant_list")return &groups;
        return &printers;
    }
    const Column* option(const std::string& key)const {
        return const_cast<DynamicPrintConfig*>(this)->option(key);
    }
};
struct PresetBundle {static constexpr const char* ORCA_FILAMENT_LIBRARY="OrcaFilamentLibrary";};
struct Vendor {std::string name;};
struct Preset {
    Vendor* vendor;
    std::string alias;
    std::vector<std::string> renamed_from;
    DynamicPrintConfig config;
    std::set<std::string> m_excluded_from;
};
struct PresetCollection {
    std::vector<Preset> m_presets;
    void update_library_profile_excluded_from();
};
"""
MAIN = r"""
int main() {
    Vendor common{PresetBundle::ORCA_FILAMENT_LIBRARY}, vendor{"Maker"};
    int count;
    std::cin>>count;
    PresetCollection catalogue;
    for(int i=0;i<count;++i) {
        int shared;
        std::string preset_name, printer;
        Preset out;
        std::cin>>shared>>std::quoted(preset_name)>>std::quoted(out.alias)>>std::quoted(printer);
        out.vendor=shared?&common:&vendor;
        DERIVE_ALIAS
        if(!printer.empty())out.config.printers.values.push_back(printer);
        catalogue.m_presets.push_back(out);
    }
    catalogue.update_library_profile_excluded_from();
    for(const auto& row:catalogue.m_presets){
        for(const auto& p:row.m_excluded_from)std::cout<<p<<" ";
        std::cout<<"\n";
    }
    while(std::cin>>count) {
        DynamicPrintConfig proc,printer;
        proc.ids.values={1};
        proc.variants.values={"Direct Drive Standard"};
        for(int i=0;i<count;++i){
            std::string s;
            std::cin>>std::quoted(s);
            printer.groups.values.push_back(s);
        }
        ensure_process_variant_columns(proc,printer);
        for(size_t j=0;j<proc.ids.values.size();++j)
            std::cout<<proc.ids.values[j]<<":"<<proc.variants.values[j]<<"|";
        std::cout<<"\n";
    }
}
"""


def build(source, exe):
    files = {}
    for name, digest in HASHES.items():
        data = (source / 'src/libslic3r' / name).read_bytes().replace(b'\r\n', b'\n')
        if sha256(data).hexdigest() != digest:
            raise ValueError(f'Expected the v2.5.4 source of {name}')
        files[name] = data.decode()

    def function(name, start):
        code = files[name]
        begin = code.index(start)
        return code[begin:code.index('\n}', begin)+2] + '\n'

    aliases = files['PresetBundle.cpp']
    first = aliases.index('if (out.alias.empty())', aliases.index('// Derive the profile logical name'))
    block = aliases[first:aliases.index('out.file_path =', first)]
    program = (TYPES + function('Preset.cpp', 'void PresetCollection::update_library_profile_excluded_from()')
               + function('PrintConfig.cpp', 'static void ensure_process_variant_columns(')
               + MAIN.replace('DERIVE_ALIAS', block))
    subprocess.run(['g++', '-std=c++17', '-x', 'c++', '-', '-o', exe], input=program, text=True, check=True)


def manifest(root, vendor, items):
    data = {}
    for i, row in enumerate(items):
        kind = row['type']
        relative = f'{kind}/{i}.json'
        path = root / vendor / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(row))
        data.setdefault(kind + '_list', []).append(dict(name=row['name'], sub_path=relative))
    file = root / (vendor + '.json')
    file.write_text(json.dumps(data))
    return file


def compare(args, directory):
    exe = directory / 'reference'
    build(args.source, exe)
    filaments = [
        (1, 'PLA @System', '', ''), (1, 'PETG @System', '', ''), (1, 'ABS Base', 'ABS', ''),
        (1, 'PETG @Shared', '', 'A'), (0, 'PLA   @Local', '', 'B'),
        (0, 'Local ABS', 'ABS', 'A'), (0, 'PLA @Local B', '', 'A'),
    ]
    standard = 'Direct Drive Standard'
    high = 'Direct Drive High Flow'
    layouts = [[standard] * count for count in (2, 4, 5, 8)]
    layouts += [[standard, high + ', ' + standard], [high + ',,' + standard, standard, ' ' + high + ' ']]
    lines = [str(len(filaments))]
    for shared, name, alias, printer in filaments:
        lines.append(f'{shared} {json.dumps(name)} {json.dumps(alias)} {json.dumps(printer)}')
    for layout in layouts:
        lines.append(str(len(layout)) + ' ' + ' '.join(map(json.dumps, layout)))
    output = subprocess.check_output([exe], input='\n'.join(lines)+'\n', text=True).splitlines()

    printers = [('A', ''), ('B', ''), ('C', ''), ('Copy', 'A')]
    local = [dict(type='machine', name=name, inherits=parent, **{'from': 'User' if parent else 'system'})
             for name, parent in printers]
    shared_rows = []
    for shared, name, alias, printer in filaments:
        target = shared_rows if shared else local
        target.append(dict(type='filament', name=name, alias=alias, compatible_printers=[printer] if printer else []))
    manifest(directory, 'OrcaFilamentLibrary', shared_rows)
    vendor = manifest(directory, 'Maker', local)

    def invoke(queries, *flags):
        data = ''.join(json.dumps(q)+'\n' for q in queries)
        response = subprocess.check_output([args.check, *flags], input=data, text=True)
        return list(map(json.loads, response.splitlines()))

    matches = invoke([dict(printer_settings_id=name) for name, _ in printers], '--suggest', 'filament',
                     '--shared-filaments', '--preset-vendor', vendor)
    for (name, parent), result in zip(printers, matches, strict=True):
        names = {r['name'] for r in result['matches']}
        for i, (_, filament, _, printer) in enumerate(filaments):
            excluded = output[i].split()
            expected = (not printer or printer in (name, parent)) and name not in excluded and parent not in excluded
            yield 'alias', name, filament, int(expected), int(filament in names)

    queries, expected = [], []
    for layout, columns in zip(layouts, output[len(filaments):], strict=True):
        for index, value in enumerate(columns.rstrip('|').split('|')):
            tool, variant = value.split(':')
            n = len(layout)
            queries.append(dict(nozzle_diameter=[0.4] * n, extruder_variant_list=layout,
                                print_extruder_id=[1], print_extruder_variant=[standard],
                                filament_map=[int(tool)], nozzle_volume_type=[variant.removeprefix('Direct Drive ')] * n))
            expected.append((tool, str(layout), index))
    for (tool, layout, index), result in zip(expected, invoke(queries), strict=True):
        yield 'process', tool, layout, index, result['tool']['process_row']


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    parser.add_argument('--csv', type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        rows = list(compare(args, Path(temp)))
    with args.csv.open('w', newline='') as stream:
        writer = csv.writer(stream)
        writer.writerow(['kind', 'printer_or_tool', 'profile_or_layout', 'reference', 'rust'])
        writer.writerows(rows)
    failures = [r for r in rows if r[-2] != r[-1]]
    print(len(rows), 'checks,', len(failures), 'differences')
    if failures:
        raise ValueError(failures[:5])
