"""Generate the simulation's setting inventory from OrcaSlicer v2.5.4 PrintConfig.cpp."""
import argparse
from pathlib import Path
import re


def registrations(source):
    start = source.index('void PrintConfigDef::init_common_params()')
    stop = source.index('void PrintConfigDef::handle_legacy(')
    code = source[start:stop]
    code = re.sub(r'#if 0\b.*?#endif|/\*.*?\*/', '', code, flags=re.S)
    code = re.sub(r'//[^\n]*', '', code)
    groups = list(re.finditer(r'void PrintConfigDef::init_(\w+)\(\)', code))
    groups.append(None)
    for group, following in zip(groups, groups[1:]):
        name = group[1].removesuffix('_params')
        block = code[group.end():following.start() if following else None]
        for key, kind in re.findall(r'this->add\(\s*"(\w+)"\s*,\s*(co\w+)', block):
            yield key, kind[2:], name
        # Machine limits are registered in a loop over the AxisDefault table.
        for prefix, kind in re.findall(r'this->add\("([a-z_]+)"\s*\+\s*axis.name,\s*(co\w+)', block):
            axes = block.split('std::vector<AxisDefault> axes {', 1)[1].split('};', 1)[0]
            for axis in re.findall(r'{\s*"(\w+)"\s*,', axes):
                yield prefix + axis, kind[2:], name
        for key in re.findall(r'add_belt_remap\("(\w+)"', block):
            yield key, 'Enum', name
        for key in re.findall(r'"(\w+_plugin_config_overrides)"', block):
            yield key, 'String', name


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("upstream", type=Path)
    source = parser.parse_args().upstream / "src/libslic3r/PrintConfig.cpp"
    code = source.read_text()
    options = set(registrations(code))
    kinds = {key: kind for key, kind, _ in options}
    overrides = code.split("filament_extruder_override_keys = {", 1)[1].split("};", 1)[0]
    for key in re.findall(r'"(filament_\w+)"', overrides):
        options.add((key, kinds[key.removeprefix("filament_")], "fff"))
    rows = sorted(options)
    assert len({row[0] for row in rows}) == len(rows)
    Path('src/orca_options.tsv').write_text(''.join(f"{key}\t{kind}\t{group}\n"
                                                  for key, kind, group in rows))
    for group in sorted({r[2] for r in rows}):
        print(group, sum(r[2] == group for r in rows))
