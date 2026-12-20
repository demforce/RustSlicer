"""Extract configuration and dispatch inventories from the pinned upstream source."""
import hashlib
import json
from pathlib import Path
import re
import sys

UPSTREAM = "74449c731fb5ebcbb13dd950aa2016feef83a76c"
FILES = {
    "PrintConfig.cpp": "d24db8d744e567bf1156d432acbbea7b2ad178d6b6b350eecf8707c1ce3fab54",
    "Fill/FillBase.cpp": "831ef856076476b2bbec249755258fa1f1dcf76890ada7e006cecbf87310ff27",
    "SLAPrintSteps.cpp": "49c9077f847fcaf645915d4d6c87bd02a3ea947c3ec65563701b112a5aea2fc4",
}

def exact_source(root, name):
    data = (root / name).read_bytes()
    if hashlib.sha256(data).hexdigest() != FILES[name]:
        raise ValueError(f"{name} does not match the pinned OrcaSlicer v2.5.4 source")
    return data.decode()

def inventory(root):
    config = exact_source(root, "PrintConfig.cpp")
    definition = re.compile(r"^void PrintConfigDef::(\w+)\(", re.MULTILINE)
    functions = list(definition.finditer(config))
    groups = {}
    for current, following in zip(functions, functions[1:]):
        name = current.group(1).removeprefix("init_").removesuffix("_params")
        if name in {"common", "fff", "sla"}:
            body = config[current.end():following.start()]
            groups[name] = sorted(set(re.findall(r'this->add\(\s*"([^"]+)"', body)))
    if set(groups) != {"common", "fff", "sla"}:
        raise ValueError("configuration groups not found")
    fill = exact_source(root, "Fill/FillBase.cpp")
    factory = fill.split("Fill* Fill::new_from_type(const InfillPattern type)", 1)[1]
    factory = factory.split("Fill* Fill::new_from_type(const std::string", 1)[0]
    patterns = re.findall(r"^\s*case (ip\w+):", factory, re.MULTILINE)
    resin = exact_source(root, "SLAPrintSteps.cpp")
    sla_steps = re.findall(r"^void SLAPrint::Steps::(\w+)\(", resin, re.MULTILINE)
    return {
        "upstream_commit": UPSTREAM,
        "source_sha256": FILES,
        "config_declaration_counts": {group: len(keys) for group, keys in groups.items()},
        "source_registered_pattern_count": len(patterns),
        "config_keys_by_source_group": groups,
        "source_registered_infill_patterns": patterns,
        "sla_source_methods": sorted(set(sla_steps)),
        "note": "Source discovery only; a declaration is not proof of feature use or parity.",
    }

if __name__ == "__main__":
    print(json.dumps(inventory(Path(sys.argv[1])), indent=2))
