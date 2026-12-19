"""Pack OrcaSlicer v2.5.4 resources/flush into ordered lookup tables."""
import argparse
from pathlib import Path


def table(path):
    lines = path.read_text().splitlines()
    colors = lines[1].split()
    values = {}
    for line in lines[3:]:
        src, dst, volume = line.split()
        values.setdefault((src, dst), str(int(volume)))
    for src in colors:
        yield "\t".join([src] + [values.get((src, dst), "-") for dst in colors])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("resources", type=Path)
    args = parser.parse_args()
    for name in ["standard", "dual_standard", "dual_highflow"]:
        for row in table(args.resources / "flush" / f"flush_data_{name}.txt"):
            print(row)
        if name != "dual_highflow":
            print()
