"""Resolve a local Bambu Studio preset bundle, including the machine templates."""
import hashlib
import json
from pathlib import Path

MACHINE = "Bambu Lab A1 0.4 nozzle"
PROCESS = "0.20mm Standard @BBL A1"
FILAMENT = "Bambu PLA Basic @BBL A1"
BED = "Textured PEI Plate"

# Common parameters for comparing the Rust rectangular toolpath with Studio.
COMMON = {
    "layer_height": "0.2", "initial_layer_print_height": "0.2",
    "wall_loops": "1", "wall_generator": "classic",
    "sparse_infill_density": "100%", "sparse_infill_pattern": "zig-zag",
    "top_surface_pattern": "zig-zag", "bottom_surface_pattern": "zig-zag",
    "infill_direction": "0", "infill_wall_overlap": "0%",
    "elefant_foot_compensation": "0", "enable_arc_fitting": "0",
    "brim_type": "no_brim", "skirt_loops": "0", "enable_support": "0",
    "curr_bed_type": BED,
    **{k: "0.4" for k in (
        "line_width", "outer_wall_line_width", "inner_wall_line_width",
        "initial_layer_line_width", "initial_layer_infill_line_width",
        "sparse_infill_line_width", "internal_solid_infill_line_width",
        "top_surface_line_width")},
}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def resolve(folder, name, sources, parents=()):
    if name in parents or any(c in name for c in "/\\"):
        raise ValueError(f"Riferimento profilo non valido: {name}")
    path = folder / (name + ".json")
    data = path.read_bytes()
    sources[f"{folder.name}/{path.name}"] = digest(data)
    local = json.loads(data)
    if local["name"] != name:
        raise ValueError(f"Nome incoerente in {path}")
    base = local.pop("inherits", None)
    chain = parents + (name,)
    merged = resolve(folder, base, sources, chain) if base else {}
    for include in local.pop("include", []):
        template = resolve(folder, include, sources, chain)
        merged.update({k: v for k, v in template.items()
                       if k not in ("name", "instantiation", "type", "from")})
    return merged | local


def save(path, data):
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def import_profiles(bbl, output):
    sources = {}
    manifest = bbl.with_suffix(".json").read_bytes()
    version = json.loads(manifest)["version"]
    if version != "02.09.00.89":
        raise ValueError(f"Bundle BBL non verificato: {version}")
    profiles = {}
    for kind, name in (("machine", MACHINE), ("process", PROCESS), ("filament", FILAMENT)):
        preset = resolve(bbl / kind, name, sources)
        if preset["type"] != kind or preset["instantiation"] != "true":
            raise ValueError(f"Profilo non utilizzabile: {name}")
        if kind != "machine" and MACHINE not in preset["compatible_printers"]:
            raise ValueError(f"Profilo incompatibile con A1: {name}")
        profiles[kind] = preset
    # Pin all 16 source files including templates. Bundles with locally
    # modified commands can retain the original vendor version.
    if digest(json.dumps(sources, sort_keys=True).encode()) != (
            "703932ca2689c2a066821aaf1f9eaf3e039a2fcca066da5a025acdcac1a0690c"):
        raise ValueError("File BBL diversi dalla release Linux verificata")
    machine = profiles["machine"]
    if (machine["printer_model"] != "Bambu Lab A1" or machine["nozzle_diameter"] != ["0.4"]
            or machine["printable_area"] != ["0x0", "256x0", "256x256", "0x256"]
            or machine["printable_height"] != "256" or machine["bed_exclude_area"]
            or not all(machine.get(k) for k in ("machine_start_gcode", "machine_end_gcode"))):
        raise ValueError("Configurazione macchina A1 incompleta o inattesa")
    profiles["process"].update(COMMON)
    for kind, preset in profiles.items():
        save(output / (kind + ".json"), preset)
    save(output / "sources.json", {"BBL": version, "BBL.json": digest(manifest),
                                   "sha256": sources, "overrides": COMMON})
    return profiles
