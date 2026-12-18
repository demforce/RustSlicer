"""Generate original, deterministic STL examples for offline validation."""
import math
import pathlib
import struct
import sys

ORDER_LAYOUTS = {
    "islands": [(0, 0), (10, 10)],
    "order-grid": [(x, y) for x in (0, 12, 24) for y in (0, 16)],
    "order-scatter": [(0, 0), (12, 3), (30, 0), (14, 18), (30, 22), (1, 29), (20, 33)],
    "order-large": [(x, y) for x in (0, 12, 24, 36) for y in (0, 16, 32)],
}


def ring(lo, hi, z):
    return [(lo, lo, z), (hi, lo, z), (hi, hi, z), (lo, hi, z)]

def inclined_roof(rise=.8, run=12, depth=8, ledge=0, height=1.):
    """Prismatic section with an inclined roof and optional high landing."""
    outline = [(0, 0), (run+ledge, 0), (run+ledge, height+rise)]
    if ledge:
        outline.append((run, height+rise))
    outline.append((0, height))
    left, right = [[(10+x, y, z) for x, z in outline] for y in (10, 10+depth)]
    faces = []
    for i in range(len(outline)):
        faces.extend([(left[i-1], right[i-1], right[i]), (left[i-1], right[i], left[i])])
    for i in range(2, len(outline)):
        faces.extend([(left[0], left[i-1], left[i]), (right[0], right[i], right[i-1])])
    return faces


def curl_wall(a=2, delta=.28, count=4):
    """Twelve layers expanding radially and nine vertical layers."""
    def loop(r, z):
        if count == 4:
            return ring(50-r, 50+r, z)
        return [(50+r*math.cos(2*math.pi*i/count), 50+r*math.sin(2*math.pi*i/count), z)
                for i in range(count)]
    top = a+12*delta
    return loft([loop(a, 0), loop(top, 2.4), loop(top, 4.2)], (50, 50))


def square_faces(lo, hi, hole=None, height=2.0):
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
    return faces

def write(path, lo, hi, hole=None, height=2.0):
    save(path, square_faces(lo, hi, hole, height))

def save(path, faces):
    with path.open("wb") as stream:
        stream.write(b"Offline reference STL".ljust(80, b"\0"))
        stream.write(struct.pack("<I", len(faces)))
        for face in faces:
            stream.write(struct.pack("<12fH", 0, 0, 0, *(n for p in face for n in p), 0))


def loft(rings, center):
    """Oriented sides and fan caps for star-shaped sections."""
    faces = []
    for low, high in zip(rings, rings[1:]):
        for i in range(len(low)):
            faces.extend([(low[i-1], low[i], high[i]),
                          (low[i-1], high[i], high[i-1])])
    for ring, reverse in [(rings[0], True), (rings[-1], False)]:
        for i in range(len(ring)):
            face = ((*center, ring[0][2]), ring[i-1], ring[i])
            faces.append(face[::-1] if reverse else face)
    return faces

def sloping_wall(step=.28):
    """8 mm post with one side advancing by step per 0.2 mm layer."""
    def loop(width, z):
        x = 30 + width
        return [(30, 30, z), (x, 30, z), (x, 38, z), (30, 38, z)]
    end = 8 + 20*step
    return loft([loop(8, 0), loop(8, 1), loop(end, 5), loop(end, 6)], (34, 34))


def arch(angle, cantilever=False, floor=False, height=2):
    """Two 4 mm pillars and a 12 mm span, 8 mm deep. Rotate about Z."""
    faces = []
    x = [0, 4, 16, 20]
    z = [0, height, height+2]
    cells = {(0, 0), (0, 1), (1, 1)}
    if not cantilever:
        cells.update([(2, 0), (2, 1)])
    if floor:
        cells = {(i, j+1) for i, j in cells} | {(i, 0) for i in range(3)}
        z = [0, 0.4, 2.4, 4]
    c, s = math.cos(math.radians(angle)), math.sin(math.radians(angle))

    def point(i, j, side):
        return 30+c*x[i]-s*8*side, 30+s*x[i]+c*8*side, z[j]

    def quad(a, b, d, e):
        faces.extend([(a, b, d), (a, d, e)])

    for i, j in sorted(cells):
        corners = [(i, j), (i+1, j), (i+1, j+1), (i, j+1)]
        front = [point(*v, 0) for v in corners]
        back = [point(*v, 1) for v in corners]
        quad(*front)
        quad(*reversed(back))
        for k, shift in enumerate([(0, -1), (1, 0), (0, 1), (-1, 0)]):
            if (i+shift[0], j+shift[1]) not in cells:
                n = (k+1) % 4
                quad(front[n], front[k], back[k], back[n])
    return faces

def tube(radius, ry=None, sides=48, bottom=0., height=2.):
    """Cylinder with an axial bore and optional solid base."""
    vertices = [math.tau*i/sides for i in range(sides)]

    def circle(rx, ry, z):
        return [(20+rx*math.cos(a), 20+ry*math.sin(a), z) for a in vertices]

    outside = [circle(8, 8, z) for z in [0., height]]
    inside = [circle(radius, ry or radius, z) for z in [bottom, height]]
    faces = []

    def strip(a, b):
        for i in range(sides):
            faces.extend([(a[i-1], a[i], b[i]), (a[i-1], b[i], b[i-1])])

    strip(*outside)
    strip(outside[1], inside[1])
    strip(inside[1], inside[0])
    if bottom == 0:
        strip(inside[0], outside[0])
    else:
        for i in range(sides):
            faces.extend([((20.,20.,0.), outside[0][i], outside[0][i-1]),
                          ((20.,20.,bottom), inside[0][i-1], inside[0][i])])
    return faces

def counterbore(radius=4., bore=1.5, sides=48, offset=0., aspect=1., rotation=0.):
    """Stepped through-hole. Underside pocket ends at Z=1.2 mm."""
    def section(r, z, dx=0.):
        if sides == 4:
            return [(x+dx, y, z) for x, y, z in ring(20-r, 20+r, z)]
        return [(20+dx+r*math.cos(math.tau*i/sides), 20+r*math.sin(math.tau*i/sides), z)
                for i in range(sides)]

    contour = [section(8, 0), section(8, 2), section(bore, 2, offset),
               section(bore, 1.2, offset), section(radius, 1.2), section(radius, 0)]
    faces = []
    for a, b in zip(contour, contour[1:]+contour[:1]):
        for i in range(sides):
            faces.extend([(a[i-1], a[i], b[i]), (a[i-1], b[i], b[i-1])])
    if aspect != 1. or rotation:
        sin, cos = math.sin(math.radians(rotation)), math.cos(math.radians(rotation))

        def transform(x, y, z):
            x, y = x-20, (y-20)*aspect
            return 20+x*cos-y*sin, 20+x*sin+y*cos, z

        return [tuple(transform(*v) for v in face) for face in faces]
    return faces

def recess():
    """Square 4 mm recess opening on the underside of an 8 mm block."""
    base, top = ring(10, 18, 0), ring(10, 18, 2)
    inner, roof = ring(12, 16, 0), ring(12, 16, 1.2)
    faces = []

    def quad(a, b, c, d):
        faces.extend([(a, b, c), (a, c, d)])

    for i in range(4):
        j = (i+1) % 4
        quad(base[i], base[j], top[j], top[i])
        quad(inner[j], inner[i], roof[i], roof[j])
        quad(base[j], base[i], inner[i], inner[j])
    quad(*reversed(roof))
    quad(*top)
    return faces


def cylinder(n, bands, height):
    angles = [math.tau*i/n for i in range(n)]
    return loft([[(20+8*math.cos(a), 20+8*math.sin(a), height*j/bands)
                  for a in angles] for j in range(bands+1)], (20, 20))

if __name__ == "__main__":
    root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "fixtures")
    root.mkdir(exist_ok=True, parents=True)
    write(root / "cube.stl", 10, 18)
    for count in (1, 2, 3, 6):
        write(root / f"thermal-{count}.stl", 10, 18, height=count * .2)
    # Probe internal bridge thresholds independently of the shell height.
    for side in [2.1, 2.2, 2.4, 2.45, 3.34, 3.36, 3.6, 3.85, 3.88, 4, 4.2, 4.4, 5]:
        write(root / f"roof-{side}.stl", 10, 10 + side)
    for width in [3.32, 3.36]:
        save(root / f"roof-{width}x12.stl", loft([
            [(10, 10, z), (10+width, 10, z), (10+width, 22, z), (10, 22, z)]
            for z in [0, 2]], (10+width/2, 16)))
    write(root / "post.stl", 10, 13, height=16)
    write(root / "process.stl", 10, 40, height=4)
    # Interior cells far enough from any shell to exercise octree refinement.
    write(root / "core.stl", 10, 34, height=20)
    write(root / "large.stl", 10, 130, height=240)
    write(root / "hole.stl", 10, 18, (12, 16))
    write(root / "thin-wall.stl", 10, 18, (10.3, 17.7))

    for angle in range(0, 91, 5):
        save(root / f"arch-{angle}.stl", arch(angle))
    save(root / "cantilever.stl", arch(0, cantilever=True))
    save(root / "cantilever-30.stl", arch(30, cantilever=True))
    # Free corners just below and above the 3 mm cantilever threshold,
    # measured from the outside of a 0.5 mm supported strip.
    for name, reach in [("short-ledge", 3.49), ("long-ledge", 3.51),
                        ("ledge-6", 6), ("ledge-9", 9)]:
        save(root / f"{name}.stl", [tuple((34+reach if x == 46 else x, y, z)
             for x, y, z in face) for face in arch(0, cantilever=True)])
    save(root / "floating-tip.stl",
         loft([ring(10, 18, z) for z in (0, 4)], (14, 14))
         + loft([ring(20, 24, z) for z in (2, 4)], (22, 22)))
    save(root / "window.stl", arch(0, floor=True))
    save(root / "tall-arch.stl", arch(0, height=16))
    save(root / "tall-ledge.stl", arch(0, cantilever=True, height=16))

    save(root / "counterbore.stl", counterbore())
    save(root / "square-counterbore.stl", counterbore(sides=4))
    save(root / "recess.stl", recess())
    save(root / "round-recess.stl", [tuple((x, y, 2-z) for x, y, z in reversed(face))
                                     for face in tube(2, bottom=0.8)])
    save(root / "tube.stl", tube(2))
    save(root / "long-tube.stl", tube(2, height=40))
    save(root / "oval.stl", tube(2, ry=2.05))
    save(root / "blind.stl", tube(2, bottom=0.8))
    save(root / "shallow.stl", tube(2, bottom=1.8))
    save(root / "octagon.stl", tube(2, sides=8))
    save(root / "bushing.stl", tube(3))
    save(root / "cylinder.stl", cylinder(64, 1, 2))
    save(root / "detailed.stl", cylinder(96, 500, 60))
    save(root / "dense.stl", cylinder(128, 600, 80))
    # Horizontal ledge on layer ten for wall order and reversal.
    for name, inset in [("shelf", 4), ("lip", 0.6)]:
        save(root / (name+".stl"), loft([ring(14, 22, 0), ring(14, 22, 1.8),
              ring(14-inset, 22+inset, 1.8), ring(14-inset, 22+inset, 4)], (18, 18)))
    # Horizontal tops on layer ten, with a central boss or a raised edge.
    for name, inset in [("terrace", 4), ("rim", 1), ("step", 1.5), ("ridge", 0.6)]:
        save(root / (name+".stl"), loft([ring(10, 26, 0), ring(10, 26, 2),
              ring(10+inset, 26-inset, 2), ring(10+inset, 26-inset, 4)], (18, 18)))
    save(root / "stair.stl", [tuple((x, y, 4-z) for x, y, z in reversed(face))
                              for face in arch(0, cantilever=True)])
    save(root / "incline.stl", inclined_roof())
    save(root / "sloping-wall.stl", sloping_wall())
    save(root / "curl.stl", curl_wall())
    save(root / "slope.stl", loft([ring(10, 22, 0), ring(12, 20, 4)], (16,16)))
    # A single inclined wall. Each tenth of a millimetre of lateral
    # displacement per 0.2 mm layer adds 2 mm to the wider end.
    for tenths in range(1, 11):
        narrow, wide = 20, 20 + 2*tenths
        for direction, edges in [("top", (wide, narrow)), ("bottom", (narrow, wide))]:
            rings = [[(10,10,z), (edge,10,z), (edge,20,z), (10,20,z)]
                     for z, edge in zip([0,4], edges)]
            save(root / f"shell-{direction}-{tenths}.stl", loft(rings, (15,15)))
    bracket = [(10,10),(24,10),(24,15),(15,15),(15,24),(10,24)]
    save(root / "bracket.stl", loft([[(x,y,z) for x,y in bracket]
                                      for z in [0,2]], (12,12)))
    def box(a, b):
        return loft([ring(a,b,z) for z in [0,2]], ((a+b)/2,)*2)
    # A printable block keeps all layers present when the smallest ribs
    # are filtered. The open centerline length is the span minus 0.30 mm.
    ribs = box(10,18)
    for i, length in enumerate([.10,.18,.25,.36,.39,.7,.8,1.4,2.4]):
        x, y = 21, 10 + i*2
        span = length + .30
        outline = [(x,y),(x+span,y),(x+span,y+.30),(x,y+.30)]
        ribs.extend(loft([[(a,b,z) for a,b in outline] for z in [0,2]], (x+span/2,y+.15)))
    save(root / "short-ribs.stl", ribs)
    save(root / "nested-solid.stl", box(10,22)+box(13,19))
    save(root / "overlap.stl", box(10,18)+box(13,21))
    save(root / "crack.stl", box(10,18)+[
        tuple((x+8.08,y,z) for x,y,z in face) for face in box(10,18)])
    for label, offsets in ORDER_LAYOUTS.items():
        save(root / (label + ".stl"), [
            tuple((x+dx, y+dy, z) for x, y, z in face)
            for dx, dy in offsets for face in box(10,18)])
    save(root / "nested.stl", box(10,30)+[t[::-1] for t in box(13,27)]+box(17,23))

    # The roof joins the two legs above a third, off-center part. The
    # latter overlaps the arch in projection but has 2 mm of free air.
    save(root / "body-arch.stl", arch(0, height=4)+[
        tuple((x+25, y+20, z) for x,y,z in face) for face in box(10,18)])
    # Two distinct centers despite nested bounding boxes.
    save(root / "body-nested.stl", box(10,30)+[t[::-1] for t in box(13,27)]+box(15,21))

    # Uniform and tapering ribs plus a broad island with an attached thin fin.
    for name, a, b in [("rib", .30, .30), ("taper", .20, .58),
                       ("medium", .50, .50), ("split", .70, .70),
                       ("slot", 1.10, 1.10), ("transition", .28, 1.30)]:
        outline = [(10, 15-a/2), (25, 15-b/2), (25, 15+b/2), (10, 15+a/2)]
        save(root / (name+".stl"), loft([[(x,y,z) for x,y in outline]
                                         for z in [0,2]], (17,15)))
    fin = [(10,10),(18,10),(18,13.85),(26,13.85),
           (26,14.15),(18,14.15),(18,18),(10,18)]
    save(root / "fin.stl", loft([[(x,y,z) for x,y in fin] for z in [0,2]], (17,14)))

    # The long leg moves the assembly centre away from the hidden
    # corner of the short post. Both walls shade it from the front.
    cove = [(7,7), (29,7), (29,9.3), (9.3,9.3), (9.3,15), (7,15)]
    for label, h in [("cove", 9), ("low-cove", 1.2)]:
        save(root / (label+".stl"),
             loft([[(x,y,z) for x,y in cove] for z in [0,h]], (8,8)) +
             loft([ring(10,18,z) for z in (0,6)], (14,14)))

    # Rotate the facets while keeping the axis vertical. Following a
    # particular vertex winds around the part instead of lining up in Z.
    # The second copy also matches the default CLI placement of
    # OrcaSlicer. The initial travel distance affects nearest seams.
    for name, c in [("fluted", 15), ("fluted-centered", 100)]:
        save(root / (name+".stl"), loft([
            [(c+6*math.cos(i*math.pi/24+k*.045), c+6*math.sin(i*math.pi/24+k*.045), k*.5)
             for i in range(48)] for k in range(17)], (c, c)))
