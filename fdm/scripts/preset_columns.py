"""Generate OrcaSlicer 2.5.4 per-variant key sets. Keep normal/silent pairs together."""
import argparse
from pathlib import Path
import re

if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    args = parser.parse_args()
    text = (args.source/'src/libslic3r/PrintConfig.cpp').read_text()
    print('// Generated from PrintConfig.cpp (OrcaSlicer v2.5.4) by scripts/preset_columns.py.')
    for group, key in [('PROCESS', 'print_options_with_variant'),
                       ('FILAMENT', 'filament_options_with_variant'),
                       ('PRINTER', 'printer_options_with_variant_1'),
                       ('PAIRS', 'printer_options_with_variant_2')]:
        block = text.split('std::set<std::string> '+key+' = {', 1)[1].split('};', 1)[0]
        names = sorted(set(re.findall(r'"([a-z0-9_]+)"', re.sub(r'//.*', '', block))))
        if not names:
            raise ValueError(f'No columns for {group}')
        print(f'pub(super) const {group}: &[&str] = &[')
        for name in names:
            print(f'    "{name}",')
        print('];')
