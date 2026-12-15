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
    write(root / "cube.stl", 10, 18)
    write(root / "hole.stl", 10, 18, (12, 16))
    write(root / "thin-wall.stl", 10, 18, (10.3, 17.7))
