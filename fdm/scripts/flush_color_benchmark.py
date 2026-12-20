"""Read raw colour matrices from OrcaSlicer v2.5.4 layer hooks and compare all cells."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import tempfile

from thermal_benchmark import check_version, run_orca


def cases():
    yield "palette", "000000 545454 00AE42 5E43B7 C12E1F F4EE2A 8E9089 FFFFFF", {}
    yield "dual", "0086D6 F7E6DE 482960 0056B8 FEC600 EC008C F5547C 6F5034 FF9016 00B1B7 BECF00", {}
    yield "near", "010101 505252 00AE40 5E42B6 C22E1F F2EE29 8F908A FFFFF9", {}
    yield "fallback", "F2754E 6FC383 AA01D3 010203 F0F0F0 442244 765832 000000 FFFFFF", {}
    yield "alpha", "00000000 000000FF 000000 88775500 FFFFFF FFFFFF80", {}
    yield "support", "000000 545454 F2754E FFFFFF", dict(filament_is_support=[0, 1, 0, 0])
    yield "nozzle", "000000 545454 F2754E FFFFFF", dict(nozzle_volume=60)
    for level in [1, 2]:
        for flag in [None, "0", "nil", "1"]:
            extra = dict(nozzle_volume=60, enable_long_retraction_when_cut=level,
                         long_retractions_when_cut=1, retraction_distances_when_cut=14)
            if flag is not None:
                extra.update(filament_long_retractions_when_cut=flag, filament_retraction_distances_when_cut=11)
            yield f"cut-{level}-{flag}", "000000 545454 F2754E FFFFFF", extra


def sample(args, path, dataset, colors, extra):
    n = len(colors)
    base = {"from": "system", "from_version": "2.5.4.0", "version": "2.5.4.0"}
    materials = {k: v for k, v in extra.items() if k.startswith("filament_")}
    files = []
    for i in range(n):
        material = {k: [str(v[i] if isinstance(v, list) else v)] for k, v in materials.items()}
        file = path / f"slot{i}.json"
        file.write_text(json.dumps(dict(base, type="filament", name=f"PLA{i}", filament_type=["PLA"],
                                        nozzle_temperature=["200"], **material)))
        files.append(str(file))
    config = dict(nozzle_flush_dataset=dataset, **extra)
    settings = {k: str(v) if k == "enable_long_retraction_when_cut" else [str(v)] for k, v in config.items() if k not in materials}
    machine = path / "test.json"
    machine.write_text(json.dumps(dict(base, type="machine", name="Test", nozzle_diameter=["0.4"], **settings)))
    hook = "\n".join("; ROW " + " ".join(f"{{flush_volumes_matrix[{i*n+j}]}}" for j in range(n)) for i in range(n))
    code, _ = run_orca(args, path, dict(load_filaments=";".join(files), load_settings=machine,
                                       filament_colour=";".join(colors), layer_change_gcode=hook))
    rows = [line.split()[2:] for line in code.splitlines() if line.startswith("; ROW ")]
    if len(rows) != n * 10 or rows != rows[:n] * 10 or any(len(row) != n for row in rows):
        raise ValueError("Missing or inconsistent hook rows")
    profile = path / "profile.json"
    profile.write_text(json.dumps(dict(config, filament_map=[1]*n, filament_colour=colors)))
    actual = json.loads(subprocess.check_output([args.estimate, "--flush-matrix", profile]))["flush_volumes_matrix"]
    if len(actual) != n*n:
        raise ValueError("Wrong matrix size")
    for i in range(n):
        for j in range(n):
            a, b = actual[i*n+j], float(rows[i][j])
            yield [dataset, i, j, colors[i], colors[j], a, b, a == b]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--estimate", type=Path, default=Path("target/release/examples/estimate"))
    parser.add_argument("--csv", type=Path, required=True)
    opts = parser.parse_args()
    check_version(opts.orca.resolve())
    failed = 0
    with opts.csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["case", "dataset", "from", "to", "src", "dst", "rust_mm3", "orca_mm3", "passed"])
        for name, palette, settings in cases():
            for dataset in range(3):
                with tempfile.TemporaryDirectory(dir="fixtures") as folder:
                    colors = ["#" + c for c in palette.split()]
                    for row in sample(opts, Path(folder).resolve(), dataset, colors, settings):
                        writer.writerow([name, *row])
                        if not row[-1]:
                            print(name, row)
                            failed += 1
    if failed:
        raise SystemExit(f"Differences: {failed}")
