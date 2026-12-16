"""Generate original, deterministic STL examples for offline validation."""
import math
import pathlib
import struct
import sys

def ring(lo, hi, z):
    return [(lo, lo, z), (hi, lo, z), (hi, hi, z), (lo, hi, z)]

def write(path, lo, hi, hole=None, height=2.0):
    faces = []
    def quad(a, b, c, d):
        faces.extend([(a, b, c), (a, c, d)])
    base, top = ring(lo, hi, 0), ring(lo, hi, height)
    if hole:
        inner_base, inner_top = ring(*hole, 0), ring(*hole, height)
    for i in range(4):
        j = (i + 1) % 4
        quad(base[i], base[j], top[j], top[i])
        if hole:
            quad(inner_base[j], inner_base[i], inner_top[i], inner_top[j])
            quad(top[i], top[j], inner_top[j], inner_top[i])
            quad(base[j], base[i], inner_base[i], inner_base[j])
    if not hole:
        quad(*top)
        quad(*reversed(base))
    save(path, faces)

def save(path, faces):
    with path.open("wb") as stream:
        stream.write(b"Offline reference STL".ljust(80, b"\0"))
        stream.write(struct.pack("<I", len(faces)))
        for face in faces:
            stream.write(struct.pack("<12fH", 0, 0, 0, *(n for p in face for n in p), 0))

def radial(x, y, gear=False, bore=0, n=96):
    def point(i, z, inside=False):
        a = i * 2 * math.pi / n
        r = bore if inside else (8 if gear and i % 4 in [0, 3] else 10)
        return x+r*math.cos(a), y+r*math.sin(a), z
    faces = []
    for i in range(n):
        j = (i+1) % n
        a, b, c, d = point(i,0), point(j,0), point(j,4), point(i,4)
        faces.extend([(a,b,c),(a,c,d)])
        if bore:
            e, f, g, h = point(i,0,True), point(j,0,True), point(j,4,True), point(i,4,True)
            faces.extend([(f,e,h),(f,h,g),(d,c,g),(d,g,h),(b,a,e),(b,e,f)])
        else:
            faces.extend([(b,a,(x,y,0)),(d,c,(x,y,4))])
    return faces

if __name__ == "__main__":
    root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "fixtures")
    root.mkdir(exist_ok=True, parents=True)
    write(root / "cube.stl", 10, 18)
    write(root / "hole.stl", 10, 18, (12, 16))
    write(root / "thin-wall.stl", 10, 18, (10.3, 17.7))

    save(root / "cylinder.stl", radial(20,20))
    save(root / "gear.stl", radial(20,20,True,3,64))
    save(root / "islands.stl", radial(20,20,bore=3)+radial(45,20,bore=4))
