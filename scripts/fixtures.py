"""Generate original, deterministic STL examples for offline validation."""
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

    write_faces(path, faces)

def triangle(path):
    base = [(10, 10, 0), (18, 10, 0), (10, 18, 0)]
    top = [(x, y, 2) for x, y, _ in base]
    faces = [tuple(reversed(base)), tuple(top)]
    for i in range(3):
        j = (i + 1) % 3
        faces.extend([(base[i], base[j], top[j]), (base[i], top[j], top[i])])
    write_faces(path, faces)

def concave(path):
    xy = [(10, 10), (18, 10), (18, 13), (13, 13), (13, 18), (10, 18)]
    points = [[(*p, z) for p in xy] for z in [0, 2]]
    base, top = points
    faces = []
    for i, a in enumerate(base):
        j = (i + 1) % len(xy)
        faces.extend([(a, base[j], top[j]), (a, top[j], top[i])])
    for i in range(1, len(xy) - 1):
        faces.extend([(base[0], base[i + 1], base[i]), (top[0], top[i], top[i + 1])])
    write_faces(path, faces)

def diamond_hole(path):
    outer = [(10, 10), (18, 10), (18, 18), (10, 18)]
    inner = [(14, 12), (16, 14), (14, 16), (12, 14)]
    faces = []
    def quad(vertices, zs):
        a, b, c, d = [(*xy, z) for xy, z in zip(vertices, zs)]
        faces.extend([(a, b, c), (a, c, d)])
    for i in range(4):
        j = (i + 1) % 4
        a, b, c, d = outer[i], outer[j], inner[i], inner[j]
        quad([a, b, b, a], [0, 0, 2, 2])
        quad([d, c, c, d], [0, 0, 2, 2])
        quad([a, b, d, c], [2, 2, 2, 2])
        quad([b, a, c, d], [0, 0, 0, 0])
    write_faces(path, faces)

def write_faces(path, faces):
    with path.open("wb") as stream:
        stream.write(b"Offline reference STL".ljust(80, b"\0"))
        stream.write(struct.pack("<I", len(faces)))
        for face in faces:
            stream.write(struct.pack("<12fH", 0, 0, 0, *(n for p in face for n in p), 0))

if __name__ == "__main__":
    root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "fixtures")
    root.mkdir(exist_ok=True, parents=True)
    triangle(root / "triangle.stl")
    concave(root / "concave-l.stl")
    diamond_hole(root / "diamond-hole.stl")
    write(root / "cube.stl", 10, 18)
    write(root / "hole.stl", 10, 18, (12, 16))
    write(root / "thin-wall.stl", 10, 18, (10.3, 17.7))
