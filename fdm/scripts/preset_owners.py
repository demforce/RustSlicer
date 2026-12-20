"""Generate ownership masks for the three OrcaSlicer FFF preset columns."""
import argparse
from pathlib import Path
import re


def entries(source, label):
    data = re.sub(r'//[^\n]*|/\*.*?\*/', '', source, flags=re.S)
    array = re.search(r'\b' + label + r'\s*(?:=\s*)?\{([^{}]+)\}\s*;', data)
    if not array:
        raise ValueError(label)
    return set(re.findall(r'"([A-Za-z0-9_]+)"', array[1]))


def generate(folder):
    preset = (folder/'Preset.cpp').read_text()
    groups = [entries(preset, 's_Preset_' + group + '_options')
              for group in ('print', 'filament', 'printer', 'machine_limits')]
    groups[2].update(groups.pop())
    groups[2].update(entries((folder/'PrintConfig.cpp').read_text(), 'm_extruder_option_keys'))
    print('// Generated from OrcaSlicer 2.5.4 by scripts/preset_owners.py.')
    print('// Bits 0, 1 and 2 denote process, filament and printer respectively.')
    print('pub(super) fn owners(key: &str) -> u8 {\n    match key {')
    for key in sorted(set.union(*groups)):
        mask = sum(1 << i for i, group in enumerate(groups) if key in group)
        print(f'        "{key}" => {mask},')
    print('        _ => 0,\n    }\n}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    generate(parser.parse_args().source/'src/libslic3r')
