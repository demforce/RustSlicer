"""Compare offline profiles with isolated OrcaSlicer v2.5.4 plugin code and host enums."""
import argparse
import csv
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile

HASHES = {
    'libslic3r/Config.cpp': '199fc394a323a0e245eb3a6f2e4d56b01d85755139377e419b52d8aaa58000a7',
    'libslic3r/Config.hpp': '310b2ab8cb2e32848a4b41fd361dc249054ed109e853ffd5818ddd5faa62703a',
    'libslic3r/PrintConfig.cpp': 'd24db8d744e567bf1156d432acbbea7b2ad178d6b6b350eecf8707c1ce3fab54',
    'slic3r/plugin/PluginConfig.cpp': '39f3a8b86eab0141102ebd23456572d9330303cecc12d4b80e8d177787465b12',
    'slic3r/plugin/PluginConfig.hpp': '5e1021b92cb71ded3981e8256e93ae307e81b95811c10883358247308308b3cd',
    'slic3r/plugin/PythonPluginInterface.hpp': '11644d0c7dea9a42383f3d212db754c821fe1f6aad88b8ad9dacb7d5b8ea248a',
    'slic3r/plugin/PluginManager.hpp': 'fe3fabf4380dfe6b8da85d1107d8ec2cfe1367f4cc136f376f51332d4f1266f2',
}

# The adapter only probes manifest resolution and presence of overrides. No plugin
# manager, scripting environment, network transport or device is initialized.
PRELUDE = """
#include <nlohmann/json.hpp>
#include <optional>
#include <set>
#include <iostream>
#define _u8L(s) s
namespace Slic3r {
"""
ADAPTER = """
using json = nlohmann::json;
struct Values { std::vector<std::string> values; };
json probe(const json& input) {
    std::string error;
    json out;
    Values manifest{input.at("plugins").get<std::vector<std::string>>()};
    auto plugins = &manifest;
    for (std::string scope : {"print", "printer", "filament"}) {
        CapabilityConfigDocument doc;
        bool ok = parse_plugin_overrides(input.value(scope + "_plugin_config_overrides", ""), doc, error);
        std::string field = scope == "print" ? "process" : scope;
        out["overrides"][field]["malformed"] = !ok;
        if (scope == "filament") continue;
        bool agent = scope == "printer";
        auto type = agent ? PluginCapabilityType::PrinterConnection : PluginCapabilityType::SlicingPipeline;
        Values capabilities;
        if (agent) capabilities.values.push_back(input.value("printer_agent", ""));
        else capabilities.values = input.at("slicing_pipeline_plugin").get<std::vector<std::string>>();
        if (!agent) out["pipeline"] = json::array();
        out["printer_agent"] = nullptr;
        // MANIFEST_LOOP
            bool found = false;
            if (ref) {
                auto key = ref->uuid.empty() ? ref->name : ref->uuid;
                found = doc.find({type, capability, key}).has_value();
            }
            json state = {{"reference",ref.has_value()}, {"override",found}};
            if (agent) out["printer_agent"] = state;
            else out["pipeline"].push_back(state);
        }
    }
    return out;
}
}
int main() {
    std::string input;
    while (std::getline(std::cin, input)) std::cout << Slic3r::probe(nlohmann::json::parse(input)).dump() << std::endl;
}
"""


def section(text, start, end):
    i = text.index(start)
    return text[i:text.index(end, i)]


def compile_oracle(src, out, include):
    files = {}
    for path, digest in HASHES.items():
        data = (src / path).read_bytes()
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f'Expected v2.5.4 source at {path}')
        files[Path(path).name] = data.decode()
    config = files['PluginConfig.cpp']
    loop = section(files['PluginManager.hpp'], 'for (const std::string& capability : capabilities.values)',
                   '// The manifest is derived')
    source = '\n'.join([
        PRELUDE,
        section(files['Config.hpp'], 'struct PluginCapabilityRef\n{', 'std::optional<PluginCapabilityRef> parse'),
        section(files['Config.cpp'], 'std::optional<PluginCapabilityRef> parse_capability_ref', '//BBS: add json support'),
        section(files['PythonPluginInterface.hpp'], 'enum class PluginCapabilityType', 'struct PluginContext'),
        section(files['PluginConfig.hpp'], 'struct CapabilityConfigEntry', 'bool parse_plugin_overrides'),
        section(config, 'constexpr const char* KEY_PLUGIN', '// PluginDescriptor::version'),
        section(config, 'CapabilityConfigDocument CapabilityConfigDocument::from_entries', 'bool CapabilityConfigDocument::contains'),
        section(config, 'bool parse_plugin_overrides', 'std::string serialize_plugin_overrides'),
        ADAPTER.replace('// MANIFEST_LOOP', loop),
    ])
    subprocess.run(['g++', '-std=c++17', '-I', include, '-x', 'c++', '-', '-o', out],
                   input=source, text=True, check=True)
    return files['PrintConfig.cpp']


def plugin_cases():
    entry = dict(plugin_key='A', capability='go', cap_config={'x': 7})
    typed = dict(entry, capability_type='slicing-pipeline')
    presets = {
        'empty': '', 'legacy': json.dumps([entry]), 'typed': json.dumps([typed]),
        'wrong-type': json.dumps([dict(entry, capability_type='script')]),
        'mixed-case': json.dumps([dict(entry, capability_type='PrIntEr-CONNECTION')]),
        'unknown-type': json.dumps([dict(entry, capability_type='future')]),
        'duplicates': json.dumps([entry, entry, 7, typed]),
        'invalid': '[', 'not-array': '{}',
    }
    for scope in ('print', 'printer', 'filament'):
        for label, raw in presets.items():
            yield scope + '-' + label, {
                'plugins': ['invalid', ';A;go', 'Name;A;go', 'Another;B;go', 'Local;;test'],
                'printer_agent': 'go', 'slicing_pipeline_plugin': ['go', 'test', '', 'missing', 'go'],
                scope + '_plugin_config_overrides': raw,
            }
    for i, ref in enumerate(['A;;go', 'B;;go', 'A;;', 'A;go', 'A;;go;extra', ';;go', 'X;A;go']):
        yield f'ref-{i}', {'plugins': [ref], 'printer_agent': 'go',
                          'slicing_pipeline_plugin': ['go', 'go;extra'],
                          'print_plugin_config_overrides': json.dumps([typed])}


def run(args, folder):
    oracle = folder / 'probe'
    config = compile_oracle(args.src, oracle, args.include)
    path = folder / 'case.json'
    rows = []

    def report(profile):
        path.write_text(json.dumps(profile))
        return json.loads(subprocess.check_output([args.inspect, '--integrations', path]))

    def compare(case, field, actual, expected):
        rows.append((case, field, actual, expected, actual == expected))

    cases = list(plugin_cases())
    reference = subprocess.check_output([oracle], text=True,
                                        input=''.join(json.dumps(p)+'\n' for _, p in cases))
    for (name, preset), line in zip(cases, reference.splitlines(), strict=True):
        expected = json.loads(line)
        actual = report(preset)
        for key in ('pipeline', 'printer_agent'):
            compare(name, key, actual[key], expected[key])
        for scope in ('printer', 'process', 'filament'):
            compare(name, scope, actual['overrides'][scope]['malformed'],
                    expected['overrides'][scope]['malformed'])

    for enum, key, field, base in [('PrintHostType', 'host_type', 'type', {}),
                                  ('AuthorizationType', 'printhost_authorization_type', 'auth', {'host_type':'prusalink'})]:
        table = section(config, 's_keys_map_' + enum + ' {', '};')
        names = {v: k for k, v in re.findall(r'\{ "([^"]+)",\s+(\w+)', table)}
        default = re.search(r'new ConfigOptionEnum<' + enum + r'>\((\w+)\)', config)[1]
        compare(enum, 'default', report(base)['host'][field], names[default])
        for name in names.values():
            compare(enum, name, report({**base, key:name})['host'][field], name)
    with args.csv.open('w', newline='') as stream:
        writer = csv.writer(stream)
        writer.writerow(['case', 'field', 'rust', 'orca', 'passed'])
        writer.writerows(rows)
    print(len(rows), 'checks,', sum(not row[-1] for row in rows), 'differences')
    if not all(row[-1] for row in rows):
        raise SystemExit(1)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('src', type=Path, help='OrcaSlicer-2.5.4/src')
    parser.add_argument('--include', type=Path, default=Path('/usr/include'), help='contains nlohmann/json.hpp')
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    with tempfile.TemporaryDirectory() as tmp:
        run(parser.parse_args(), Path(tmp))
