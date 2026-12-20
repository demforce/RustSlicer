"""Check the profile fields in the Orca CLI. Rendering is tested separately in bed_audit."""
import argparse
import csv
from pathlib import Path
import re
import tempfile

from thermal_benchmark import check_version, run_orca, rust


def compare(args):
    with tempfile.TemporaryDirectory(dir="fixtures") as folder:
        path = Path(folder).resolve()
        for case, model, texture in [
            ("png", "local/bed.stl", "texture.png"),
            ("svg", "model/test.stl", "abc.svg"),
            ("unavailable", "bad.ext", "bad.jpg"),
            ("windows", r"C:\User\Test File.stl", r"C:\Desk\Logo.svg"),
            ("unicode", "basi/Piatto 2.stl", "Grafica/Città.PNG"),
        ]:
            opts = dict(bed_custom_model=model, bed_custom_texture=texture,
                        layer_change_gcode="; CUSTOM {bed_custom_model}|{bed_custom_texture}")
            a, b = [fn(args, path, opts)[0] for fn in (rust, run_orca)]
            va, vb = (re.findall(r"^; CUSTOM (.*)$", code, re.M) for code in (a, b))
            yield [case, "layers", va, vb, va == vb == [model + "|" + texture] * 10]
            pa, pb = (dict(re.findall(r"^; (\w+) = (.*)$", code, re.M)) for code in (a, b))
            for k in ["bed_custom_model", "bed_custom_texture"]:
                yield [case, k, pa.get(k), pb.get(k), k in pb and pa.get(k) == pb[k]]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--csv", type=Path, required=True)
    opts = parser.parse_args()
    check_version(opts.orca.resolve())
    results = list(compare(opts))
    with opts.csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["case", "field", "rust", "orca", "passed"])
        writer.writerows(results)
    print(len(results), "checks", sum(r[-1] for r in results), "passed")
    if not all(row[-1] for row in results):
        raise SystemExit(1)
