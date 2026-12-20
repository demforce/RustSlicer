"""Measure explicit T selections, profile fields and preheat targets on OrcaSlicer 2.5.4."""
import argparse
from collections import Counter
import csv
import json
from pathlib import Path
import re
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from reference_suite import reference

CUBE = Path("fixtures/cube.stl").resolve()
KEYS = ["machine_load_filament_time", "machine_unload_filament_time", "machine_tool_change_time",
        "machine_hotend_change_time", "machine_prepare_compensation_time", "enable_pre_heating",
        "ooze_prevention", "standby_temperature_delta", "preheat_time", "preheat_steps",
        "filament_preheat_temperature_delta"]
HOOK = "; THERMAL " + " ".join("{" + k + ("[0]" if k.startswith("filament_") else "") + "}" for k in KEYS)
TIMES = dict(machine_load_filament_time=5, machine_unload_filament_time=7, machine_tool_change_time=13)


def run_orca(args, folder, options):
    code = reference(args.orca.resolve(), CUBE, "arachne", folder, raw=True, overrides=options)
    stats = json.loads((folder / "plate_1.statistics.json").read_text())
    return code, stats["summary"]["time"]


def rust(args, folder, config, code=None):
    path = folder / "config.json"
    path.write_text(json.dumps(config))
    if code is not None:
        return json.loads(subprocess.check_output([args.estimate, "--transitions", path], input=code, text=True))
    result = subprocess.run([args.inspect, CUBE, "--profile", path, "--time-cost", "12"], capture_output=True, text=True, check=True)
    return result.stdout, float(re.search(r"Durata stimata \[s\] = (\S+)", result.stderr)[1])


def messages(code):
    # Orca renders the two flags as true/false.
    return [[float(v.replace("true", "1").replace("false", "0")) for v in s.split()[2:]]
            for s in code.splitlines() if s.startswith("; THERMAL ")]


def fields(args):
    examples = [
        ("defaults", {}),
        ("deltas", dict(zip(KEYS, [3.5, 14, 15, 10.5, 300, 1, 1, -25, 45.5, 4, -5.5]))),
        ("limits", dict(preheat_time=120, preheat_steps=10, standby_temperature_delta=1500)),
        ("off", dict(preheat_time=0, preheat_steps=1, standby_temperature_delta=-1500)),
    ]
    for name, cfg in examples:
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            path = Path(tmp).resolve()
            opts = cfg | dict(layer_change_gcode=HOOK)
            a = messages(rust(args, path, opts)[0])
            b = messages(run_orca(args, path, opts)[0])
            yield ("fields", name, a[0], b[0], len(a) == 10 and a == b)


def single(args):
    for name, script in [("none", {}), ("start", dict(machine_start_gcode="T0")),
                         ("repeat", dict(layer_change_gcode="T0")),
                         ("both", dict(machine_start_gcode="T0", layer_change_gcode="T0"))]:
        for load in [5, 100]:
            measurements = []
            for extra in [{}, TIMES | dict(machine_hotend_change_time=80, machine_prepare_compensation_time=455,
                                           machine_load_filament_time=load)]:
                with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
                    path = Path(tmp).resolve()
                    cfg = script | extra
                    measurements.append((rust(args, path, cfg)[1], run_orca(args, path, cfg)[1]))
            a, b = [round(y-x, 4) for x, y in zip(*measurements)]
            yield ("single_seconds", f"{name}-{load}", a, b, abs(a-b) < .01)


def multiple(args):
    # Explicit selections in a layer hook exercise Orca's own GCodeProcessor.
    # Read back filament_map, as the CLI may override its input while slicing.
    for name, settings in [
            ("shared", dict(single_extruder_multi_material=1)),
            ("disabled", dict(ooze_prevention=0)),
            ("zero", dict(preheat_time=0)),
            ("once", {}),
            ("twice", dict(preheat_steps=2, preheat_time=4)),
            ("thrice", dict(preheat_steps=3, preheat_time=6))]:
        for count in (2, 3):
            values = []
            for timing in [{}, TIMES]:
                with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
                    path = Path(tmp).resolve()
                    files = []
                    temps = [200+5*i for i in range(count)]
                    for i, t in enumerate(temps):
                        file = path / f"slot{i}.json"
                        file.write_text(json.dumps({"from": "system", "from_version": "2.5.4.0", "version": "2.5.4.0",
                            "type": "filament", "name": f"PLA{i}", "filament_type": ["PLA"], "nozzle_temperature": [str(t)]}))
                        files.append(str(file))
                    cfg = dict(single_extruder_multi_material=0, ooze_prevention=1, preheat_time=2) | settings | timing
                    sequence = "\n".join(f"T{i % count}" for i in range(1, count+1))
                    code, seconds = run_orca(args, path, cfg | dict(machine_start_gcode="T0", layer_change_gcode=sequence,
                        load_filaments=";".join(files)))
                    mapping = re.search(r"^; filament_map = (.+)$", code, re.M)[1].split(",")
                    if mapping != ["1"]*count:
                        raise ValueError(f"Unexpected reference map {mapping}")
                    report = rust(args, path, cfg | dict(filament_map=mapping, nozzle_temperature=temps), code)
                    values.append((report["transition_s"], seconds))
                    actual = Counter((s["filament"], p["temperature_c"], round(p["lead_s"]))
                                     for s in report["selections"] for p in s["preheat"])
                    ref = Counter((int(slot), int(temp), int(lead)) for temp, slot, lead in
                                  re.findall(r"^M104 S(\d+) T(\d+) ; preheat T\d+ time: (\d+)s", code, re.M))
                    yield ("preheat_timed" if timing else "preheat", f"{name}-{count}", sorted(actual.items()), sorted(ref.items()), actual == ref)
                    if report["filament_changes"] != count*10:
                        raise ValueError(report)
            a, b = [round(y-x, 4) for x, y in zip(*values)]
            yield ("swap_seconds", f"{name}-{count}", a, b, abs(a-b) < .01)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--estimate", type=Path, default=Path("target/release/examples/estimate"))
    parser.add_argument("--csv", type=Path, required=True)
    opts = parser.parse_args()
    check_version(opts.orca.resolve())
    failed = []
    with opts.csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["group", "case", "rust", "orca", "passed"])
        for suite in [fields, single, multiple]:
            for row in suite(opts):
                writer.writerow(row)
                print(*row)
                if not row[-1]:
                    failed.append(row[:2])
    if failed:
        raise SystemExit(f"Differences: {failed}")
