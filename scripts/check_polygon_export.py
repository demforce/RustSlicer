"""Check the actual G-code export for the concave-L and diamond-hole fixtures."""
from pathlib import Path
import re
import sys

XY_MOVE = re.compile(r"G1 X(-?[0-9.]+) Y(-?[0-9.]+)( E[0-9.]+)? F[0-9.]+")
EPS = 2e-6

def cases_along(a, b, x, y):
    ts = [0.0, 1.0]
    for i, cut in enumerate((x, y)):
        if a[i] != b[i]:
            t = (cut - a[i]) / (b[i] - a[i])
            if 0 < t < 1:
                ts.append(t)
    ts.sort()
    for t in ts + [(lo + hi) / 2 for lo, hi in zip(ts, ts[1:])]:
        yield tuple(lo + (hi - lo) * t for lo, hi in zip(a, b))

def check(path, kind):
    lines = path.read_text().splitlines()
    assert lines[0].startswith("; SIMULATION ONLY")
    forbidden = {"G28", "M104", "M109", "M140", "M190"}
    assert not any(line.split(" ", 1)[0] in forbidden for line in lines)
    assert sum(line.startswith(";LAYER:") for line in lines) == 10
    previous = None
    extrusions = 0
    for line in lines:
        match = XY_MOVE.fullmatch(line)
        if not match:
            continue
        endpoint = tuple(float(n) for n in match.groups()[:2])
        if match[3] is not None:
            assert previous is not None
            cut = 13 if kind == "concave-l" else 14
            for x, y in cases_along(previous, endpoint, cut, cut):
                assert 10 - EPS <= x <= 18 + EPS and 10 - EPS <= y <= 18 + EPS
                if kind == "concave-l":
                    assert x <= 13 + EPS or y <= 13 + EPS, (previous, endpoint, x, y)
                else:
                    assert abs(x - 14) + abs(y - 14) > 2.01, (previous, endpoint, x, y)
            extrusions += 1
        previous = endpoint
    assert extrusions > 100
    print(f"{kind}: 10 layers, {extrusions} extrusion segments checked")

if __name__ == "__main__":
    root = Path(sys.argv[1])
    for name in ("concave-l", "diamond-hole"):
        check(root / f"{name}.simulation.gcode", name)
