"""Measure rendering coverage for raw machine hooks without running generated instructions."""
import argparse
from collections import Counter
import csv
import json
from pathlib import Path
import subprocess
import tempfile

from preset_frequency import scan


def audit(args):
    groups = {}
    records = []

    def collect(vendor, kind, preset):
        if "change_filament_gcode" not in preset:
            return
        hook = preset["change_filament_gcode"]
        source = hook[0] if isinstance(hook, list) and len(hook) == 1 else hook
        if not isinstance(source, str):
            raise ValueError(f"{vendor}: expected a single script")
        groups.setdefault(source, len(groups))
        records.append((vendor, kind, preset["name"], groups[source]))

    scan(args.archive, collect)
    if not groups:
        raise ValueError("No machine scripts found")
    results = []
    with tempfile.TemporaryDirectory() as folder:
        profile = Path(folder) / "plan.json"
        for hook in groups:
            if not hook.strip():
                results.append(("empty", 0))
                continue
            cfg = dict(filament_map=[1, 1], enable_prime_tower=True, single_extruder_multi_material=True,
                       filament_colour=["#F2754E", "#FFFFFF"], change_filament_gcode=hook)
            profile.write_text(json.dumps(cfg))
            run = subprocess.run([args.estimate, "--order", profile], input="[[1,0],[0,1],[0,1]]",
                                 text=True, capture_output=True, timeout=15)
            if run.returncode:
                if run.returncode != 1 or "change_filament_gcode" not in run.stderr:
                    raise RuntimeError(run.stderr)
                results.append(("unsupported", 0))
            else:
                scripts = json.loads(run.stdout)["change_scripts"]
                if len(scripts) != 4:
                    raise ValueError("Expected four tool selections")
                results.append(("rendered", sum(s["selects_tool"] for s in scripts)))
    with args.csv.open("w", newline="") as file:
        writer = csv.writer(file)
        writer.writerow(["vendor", "kind", "name", "script_index", "status", "matching_T"])
        for *info, idx in records:
            writer.writerow([*info, idx, *results[idx]])
    print("Scripts", Counter(status for status, _ in results))
    print("Presets", Counter(results[idx][0] for *_, idx in records))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--csv", type=Path, required=True)
    parser.add_argument("--estimate", type=Path, default=Path("target/release/examples/estimate"))
    audit(parser.parse_args())
