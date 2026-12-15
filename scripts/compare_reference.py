"""Compare dimensions of the first external extrusion envelope and layer count."""
import pathlib
import re
import sys

def summary(text, reference):
    label = ";LAYER_CHANGE" if reference else ";LAYER:"
    count = sum(l.startswith(label) for l in text.splitlines())
    if not count:
        raise ValueError("no layers")
    first = text.split(label, 2)[1]
    wall = not reference
    points = []
    pos = {}
    for line in first.splitlines():
        if line.startswith(";TYPE:") and reference:
            wall = line == ";TYPE:Outer wall"
        if not line.startswith("G1 "):
            continue
        fields = {k: float(v) for k,v in re.findall(r"\b([XYE])(-?(?:\d*\.\d+|\d+))",line)}
        before = pos.copy()
        pos.update({k:v for k,v in fields.items() if k != "E"})
        if wall and "E" in fields and ({"X","Y"} & fields.keys()) and len(pos)==2:
            points.append((pos["X"],pos["Y"]))
            if len(before)==2:
                points.append((before["X"],before["Y"]))
    xs,ys=zip(*points)
    return count, (round(max(xs)-min(xs),3),round(max(ys)-min(ys),3))

if __name__ == "__main__":
    a,b = (pathlib.Path(p).read_text() for p in sys.argv[1:])
    got,want=summary(a,False),summary(b,True)
    print(f"Rust: {got}; OrcaSlicer v2.5.4: {want}")
    assert got[0]==want[0]
    assert all(abs(x-y)<=0.01 for x,y in zip(got[1],want[1]))
