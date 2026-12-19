"""Compare profile resolution and per-change placeholders on both Orca 2.5.4 tower planners."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import tempfile

from thermal_benchmark import CUBE, check_version, run_orca, rust

FIELDS = [
    "retract_length_toolchange[0]", "retract_restart_extra_toolchange[0]",
    "long_retraction_when_cut", "retraction_distance_when_cut",
    "long_retraction_when_ec", "retraction_distance_when_ec",
    "flush_volumetric_speeds[0]", "flush_temperatures[0]", "prime_volume_mode",
    "filament_cooling_before_tower[0]", "filament_change_length[0]", "filament_change_length_nc[0]",
    "filament_pre_cooling_temperature[0]", "filament_pre_cooling_temperature_nc[0]",
    "filament_ramming_travel_time[0]", "filament_ramming_travel_time_nc[0]",
    "filament_ramming_volumetric_speed[0]", "filament_ramming_volumetric_speed_nc[0]",
    "filament_retract_length_nc[0]", "filament_minimal_purge_on_wipe_tower[0]",
    "filament_prime_volume[0]", "filament_prime_volume_nc[0]", "prime_volume",
    "grab_length[0]", "purge_in_prime_tower", "flush_multiplier[0]", "flush_multiplier_fast[0]",
    "wiping_volumes_extruders[0]", "flush_volumes_vector[0]",
]
HOOK = "; VALUES " + " ".join("{" + k + "}" for k in FIELDS)
SWITCH = """; CHANGE {previous_extruder} {next_extruder} {old_retract_length_toolchange} {new_retract_length_toolchange} {filament_retract_length_nc} {flush_length} {first_flush_volume} {second_flush_volume} {flush_length_1} {flush_length_2} {flush_length_3} {flush_length_4} {flush_volumetric_speeds[0]} {flush_temperatures[0]} {flush_volumes_matrix[1]} {flush_volumes_matrix[2]}
T[next_extruder]"""


def settings():
    yield "defaults", {}
    for level in range(3):
        yield f"level-{level}", dict(enable_long_retraction_when_cut=level, long_retractions_when_cut=0,
            retraction_distances_when_cut=14, filament_long_retractions_when_cut=1,
            filament_retraction_distances_when_cut=11, long_retractions_when_ec=1,
            retraction_distances_when_ec=4, retract_restart_extra_toolchange=-.5,
            filament_retract_restart_extra_toolchange=.75, retract_length_toolchange=8,
            filament_retract_length_toolchange=6)
    yield "cut-off", dict(enable_long_retraction_when_cut=2, long_retractions_when_cut=1,
                          filament_long_retractions_when_cut=0, filament_retraction_distances_when_cut=0)
    yield "fallback", dict(filament_max_volumetric_speed=18, nozzle_temperature_range_high=258,
                            filament_flush_temp=0, filament_flush_volumetric_speed=0)
    yield "fast", dict(prime_volume_mode="Fast", filament_flush_temp=210, filament_flush_temp_fast=234,
                       filament_flush_volumetric_speed=13.5, flush_multiplier_fast=2)
    yield "saving", dict(prime_volume_mode="Saving", filament_prime_volume=30,
                         filament_prime_volume_nc=42, prime_volume=52, purge_in_prime_tower=0)
    yield "ramming", dict(filament_change_length=6, filament_change_length_nc=4,
        filament_ramming_travel_time=3, filament_ramming_travel_time_nc=1,
        filament_pre_cooling_temperature=175, filament_pre_cooling_temperature_nc=199,
        filament_ramming_volumetric_speed=1.5, filament_ramming_volumetric_speed_nc=2.5,
        filament_cooling_before_tower=3, filament_retract_length_nc=12, grab_length=4.5)
    yield "custom", dict(filament_flush_temp=215, filament_flush_temp_fast=240, prime_volume=22,
                         flush_multiplier=.85, filament_minimal_purge_on_wipe_tower=3.5)


def profile_cases(args):
    def messages(s):
        return [line[9:].split() for line in s.splitlines() if line.startswith("; VALUES ")]
    for name, cfg in settings():
        with tempfile.TemporaryDirectory(dir="fixtures") as folder:
            path = Path(folder).resolve()
            opts = cfg | dict(layer_change_gcode=HOOK)
            a = messages(rust(args, path, opts)[0])
            b = messages(run_orca(args, path, opts)[0])
            yield ["profile", name, len(a), len(FIELDS), a[0], b[0], len(a) == 10 and a == b]
    for key, values in [
        ("retraction_distances_when_cut", [0, 5, 10, 18, 28, 30]),
        ("retraction_distances_when_ec", [0, 10, 11]), ("filament_flush_volumetric_speed", [0, 200, 201]),
        ("filament_retract_length_nc", [0, 18, 19]), ("prime_volume", [0, 1])]:
        for value in values:
            with tempfile.TemporaryDirectory(dir="fixtures") as folder:
                path = Path(folder).resolve()
                cfg = {key: value}
                profile = path / "profile.json"
                profile.write_text(json.dumps(cfg))
                sim = subprocess.run([args.inspect, CUBE, "--profile", profile], capture_output=True, timeout=30)
                a = sim.returncode == 0
                try:
                    run_orca(args, path, cfg)
                    b = True
                except ValueError as exc:
                    if key not in str(exc) or "not in range" not in str(exc):
                        raise
                    b = False
                yield ["bounds", f"{key}-{value}", 1, 1, a, b, a == b]


def changes(args):
    for tower in ["type1", "type2"]:
        for name, config in [
            ("default", {}), ("saving", dict(prime_volume_mode="Saving")),
            ("fast", dict(prime_volume_mode="Fast", filament_flush_temp_fast=235, flush_multiplier_fast=1.5)),
            ("grab", dict(grab_length=2, filament_flush_volumetric_speed=11, filament_flush_temp=220)),
            ("four", dict(flush_multiplier=2, retract_length_toolchange=8, filament_retract_length_nc=14)),
            ("override", dict(retract_length_toolchange=7, filament_retract_length_toolchange=4)),
            ("zero", dict(flush_multiplier=0, grab_length=5))]:
            with tempfile.TemporaryDirectory(dir="fixtures") as folder:
                path = Path(folder).resolve()
                files = []
                for i in [0, 1]:
                    file = path / f"slot{i}.json"
                    file.write_text(json.dumps({"from": "system", "from_version": "2.5.4.0", "version": "2.5.4.0",
                        "type": "filament", "name": f"PLA{i}", "filament_type": ["PLA"], "nozzle_temperature": ["200"]}))
                    files.append(str(file))
                cfg = dict(enable_prime_tower=1, single_extruder_multi_material=1, wipe_tower_type=tower) | config
                code, _ = run_orca(args, path, cfg | dict(load_filaments=";".join(files), outer_wall_filament_id=2,
                    internal_solid_filament_id=1, top_surface_filament_id=1, bottom_surface_filament_id=1,
                    layer_change_gcode="G92 E0", use_relative_e_distances=1, change_filament_gcode=SWITCH))
                # Use raw profile matrix entries. The config footer in exported G-code is already scaled.
                expected = [list(map(float, s.split()[2:])) for s in code.splitlines() if s.startswith("; CHANGE ")]
                if len(expected) != 11 or any(row[-2:] != expected[0][-2:] for row in expected):
                    raise ValueError(f"{name}: missing change markers or inconsistent matrix")
                profile = cfg | dict(filament_map=[1, 1], filament_colour=["#F2754E", "#FFFFFF"])
                events = rust(args, path, profile, code)["selections"]
                calculated = json.loads(subprocess.check_output([args.estimate, "--flush-matrix", path / "config.json"]))
                if calculated["flush_volumes_matrix"] != [0, *expected[0][-2:], 0]:
                    raise ValueError(f"{name}: unexpected automatic matrix")
                if len(events) != len(expected):
                    raise ValueError((name, len(events)))
                prev = -1
                for i, (row, event) in enumerate(zip(expected, events)):
                    c = event["change"]
                    actual = [prev, event["filament"], c["old_retract_length_toolchange"],
                        c["new_retract_length_toolchange"], c["filament_retract_length_nc"], c["flush_length"],
                        c["first_flush_volume"], c["second_flush_volume"], *c["flush_lengths"],
                        c["flush_speed_mm3_s"], c["flush_temperature_c"]]
                    prev = event["filament"]
                    error = max(abs(a-b) for a, b in zip(actual, row[:-2], strict=True))
                    yield [tower, name, i, len(actual), [round(x, 5) for x in actual], row[:-2], error < .001]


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
        writer.writerow(["suite", "case", "count_or_index", "fields", "rust", "orca", "passed"])
        for suite in [profile_cases, changes]:
            for row in suite(opts):
                writer.writerow(row)
                if not row[-1]:
                    failed.append(row[:3])
                    print(row)
    if failed:
        raise SystemExit(f"Differences: {len(failed)}")
