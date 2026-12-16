"""Offline geometry comparison, never sends G-code to hardware.

Use OrcaSlicer's unmodified BBL JSON tree from the specified release.
The three flattened comparison profiles and generated files are temporary.
"""
import argparse
import json
import pathlib
import subprocess
import tempfile

from compare_reference import compare, layers, extent

ROOT = pathlib.Path(__file__).resolve().parents[1]
MODEL = ROOT / "calibration/A1-40x24x4.stl"
NAMES = {
    "machine": "Bambu Lab A1 0.4 nozzle",
    "process": "0.20mm Standard @BBL A1",
    "filament": "Generic PLA @BBL A1",
}


def flatten(folder, kind):
    index = json.loads((folder/"BBL.json").read_text())
    paths = {v["name"]: v["sub_path"] for v in index[kind+"_list"]}
    seen = set()

    def resolve(name):
        if name in seen:
            raise ValueError(f"Circular inheritance in {name}")
        seen.add(name)
        path = (folder/"BBL"/paths[name]).resolve()
        if not path.is_relative_to((folder/"BBL").resolve()):
            raise ValueError("Invalid preset path")
        values = json.loads(path.read_text())
        parent = values.pop("inherits", None)
        return (resolve(parent) if parent else {}) | values

    return resolve(NAMES[kind])


def verify(rust, orca, report, contours, output=None):
    if not report["strict_mode"] or report["return_code"] or report["warnings"]:
        raise ValueError(f"OrcaSlicer reported warnings or errors: {report}")
    for key, name in zip(("printer_settings_id", "print_settings_id", "filament_settings_id"), NAMES.values()):
        if not any(line.removeprefix("; "+key+" = ").strip('"') == name
                   for line in orca.splitlines() if line.startswith("; "+key+" = ")):
            raise ValueError(f"Missing profile {name}")
    if not rust.startswith("; SIMULATION ONLY") or "WARNING" in rust:
        raise ValueError("Expected complete simulated paths")
    data = list(layers(rust))
    if len(data) != 20:
        raise ValueError("Incorrect layer count")
    for i, (z, paths) in enumerate(data):
        expected = (39.35, 23.35) if i == 0 else (39.58, 23.58)
        if abs(z - (i+1)*0.2) > 1e-5 or extent(paths) != expected:
            raise ValueError(f"Incorrect coupon geometry on layer {i+1}")
    if max(compare(rust, orca, contours, output)) > 0.0100001:
        raise ValueError("Layer envelope exceeds 0.01 mm")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--orca", required=True, type=pathlib.Path)
    parser.add_argument("--profiles", required=True, type=pathlib.Path, help="resources/profiles from OrcaSlicer v2.5.4 source")
    parser.add_argument("--contours", action="store_true")
    parser.add_argument("--report",type=pathlib.Path)
    args = parser.parse_args()
    subprocess.run(["cargo", "build", "--release", "--locked", "--example", "inspect"], cwd=ROOT, check=True)
    with tempfile.TemporaryDirectory() as tmp:
        folder = pathlib.Path(tmp)
        for kind in NAMES:
            (folder/(kind+".json")).write_text(json.dumps(flatten(args.profiles, kind)))
        rust = subprocess.check_output([ROOT/"target/release/examples/inspect", MODEL, "a1"], text=True, cwd=folder)
        subprocess.run([args.orca.resolve(), "--strict", "--align-to-y-axis=0", "--slice", "0",
                        "--export-statistics", "--outputdir", folder,
                        "--load-settings", "machine.json;process.json",
                        "--load-filaments", "filament.json", MODEL], cwd=folder, check=True)
        verify(rust, (folder/"plate_1.gcode").read_text(), json.loads((folder/"result.json").read_text()), args.contours, args.report)


if __name__ == "__main__":
    main()
