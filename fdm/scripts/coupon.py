"""Generate a closed, support-free dimensional coupon, millimetres."""
import math
import pathlib
import sys
from fixtures import save


def coupon():
    corners = [(-20, -12), (20, -12), (20, 12), (-20, 12)]
    n = 32
    outer = []
    for i, (x, y) in enumerate(corners):
        a, b = corners[(i + 1) % 4]
        for j in range(n):
            outer.append((x + (a - x)*j/n, y + (b - y)*j/n))
    bore = [(5*x/math.hypot(x, y), 5*y/math.hypot(x, y)) for x, y in outer]
    faces = []

    def quad(a, b, c, d):
        faces.extend([(a, b, c), (a, c, d)])

    for i in range(len(outer)):
        j = (i + 1) % len(outer)
        a, b, e, f = [(*p, 0) for p in (outer[i], outer[j], bore[i], bore[j])]
        d, c, h, g = [(*p, 4) for p in (outer[i], outer[j], bore[i], bore[j])]
        quad(a, b, c, d)
        quad(f, e, h, g)
        quad(d, c, g, h)
        quad(b, a, e, f)
    return faces


if __name__ == "__main__":
    save(pathlib.Path(sys.argv[1]), coupon())
