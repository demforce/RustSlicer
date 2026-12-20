"""Compare conditional layer-change fan commands with OrcaSlicer 2.5.4."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from reference_suite import reference


def templates(source):
    example = json.loads(Path("examples/auxiliary.json").read_text())
    yield "example", example
    if not source:
        return
    profiles = source / "resources/profiles"
    for name in ("P2S", "X2D", "M1 Pro"):
        artillery = name == "M1 Pro"
        path = (profiles / "Artillery/machine/Artillery M1 Pro 0.4 nozzle.json" if artillery else
                profiles / f"BBL/machine/Bambu Lab {name} 0.4 nozzle template layer_change_gcode.json")
        script = json.loads(path.read_text())["layer_change_gcode"]
        yield name, example | dict(layer_change_gcode=script, use_relative_e_distances=int(artillery))


def cases(source):
    base = json.loads(Path("examples/seams.json").read_text())
    for name, cfg in templates(source):
        for case, delta in [
            ("base", {}),
            ("no_hold", dict(close_additional_fan_first_x_layers=0)),
            ("no_ramp", dict(additional_fan_full_speed_layer=0)),
            ("long_hold", dict(close_additional_fan_first_x_layers=20)),
            ("coincident", dict(additional_fan_full_speed_layer=2)),
            ("falling", dict(first_x_layer_fan_speed=100, additional_cooling_fan_speed=0)),
            ("fraction", dict(first_x_layer_fan_speed=9.125, additional_fan_full_speed_layer=9,
                              additional_cooling_fan_speed=67, during_print_exhaust_fan_speed=12)),
            ("cold", dict(chamber_temperature=24)),
            ("threshold", dict(chamber_temperature=39, temperature_vitrification=50)),
            ("hot", dict(chamber_temperature=40)),
            ("petg", dict(temperature_vitrification=51)),
            ("full", dict(additional_cooling_fan_speed=100, during_print_exhaust_fan_speed=100)),
            ("third_party", dict(temperature_vitrification=65, filament_vendor="Generic")),
            ("bambu", dict(temperature_vitrification=65, filament_vendor="Bambu Lab")),
            ("bambu_fine", dict(temperature_vitrification=65, filament_vendor="Bambu Lab",
                                nozzle_diameter=0.2, layer_height=0.1, initial_layer_print_height=0.1,
                                line_width=0.22, initial_layer_line_width=0.22,
                                inner_wall_line_width=0.22, outer_wall_line_width=0.22)),
        ]:
            yield name, case, base | cfg | delta


def commands(text):
    layers = []
    inside = False
    count = 0
    for line in map(str.strip, text.splitlines()):
        if line.startswith((";LAYER_CHANGE", ";LAYER:")):
            count += 1
        if line == "; BEGIN FAN":
            if inside or len(layers) + 1 != count:
                raise ValueError("Unexpected fan block")
            inside = True
            layers.append([])
        elif line == "; END FAN":
            if not inside:
                raise ValueError("Unpaired fan block")
            inside = False
        elif inside:
            command = line.partition(";")[0].strip()
            if command or line.startswith("; AUX "):
                layers[-1].append(command or line)
    if inside or not layers or len(layers) != count or not any(layers):
        raise ValueError("Missing layer commands")
    return layers


def compare(args, name, case, cfg, directory):
    path = Path("fixtures/cube.stl").resolve()
    profile = directory / "fan.json"
    # Exclude automatic extrusion resets, retractions and cooling outside the custom script.
    cfg["layer_change_gcode"] = "; BEGIN FAN\n" + cfg["layer_change_gcode"] + "\n; END FAN"
    profile.write_text(json.dumps(cfg))
    rust = subprocess.run([args.inspect, path, "--profile", profile], check=True,
                          capture_output=True, text=True)
    # filament_vendor is a preset field without a direct CLI flag.
    if "filament_vendor" in cfg:
        filament = directory / "filament.json"
        filament.write_text(json.dumps({
            "from": "system", "version": "2.5.4.0", "name": "Test filament", "type": "filament",
            "filament_settings_id": ["Test filament"], "filament_type": ["PETG"],
            "filament_vendor": [cfg.pop("filament_vendor")],
        }))
        cfg["load_filaments"] = filament
    orca = reference(args.orca.resolve(), path, "arachne", directory, overrides=cfg, raw=True)
    a, b = commands(rust.stdout), commands(orca)
    if a != b:
        print(name, case, len(a), len(b), next(((i, x, y) for i, (x, y) in
              enumerate(zip(a, b)) if x != y), "layer count"), flush=True)
    return dict(template=name, case=case, layers=len(b), lines=sum(map(len, b)),
                fan=sum(cmd.startswith("M106 ") for row in b for cmd in row),
                chamber=sum(cmd.startswith("M142 ") for row in b for cmd in row), passed=a == b)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--source", type=Path, help="Local OrcaSlicer v2.5.4 tree for three machine templates")
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--csv", type=Path)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    results = []
    for settings in cases(args.source):
        with tempfile.TemporaryDirectory(dir="fixtures") as folder:
            results.append(compare(args, *settings, Path(folder).resolve()))
    if args.csv:
        with args.csv.open("w", newline="") as stream:
            out = csv.DictWriter(stream, fieldnames=results[0])
            out.writeheader()
            out.writerows(results)
    print(sum(r["passed"] for r in results), "/", len(results), "cases,",
          sum(r["layers"] for r in results), "layer pairs,",
          sum(r["lines"] for r in results), "lines")
    if args.strict and not all(r["passed"] for r in results):
        raise ValueError("Layer fan mismatch")
