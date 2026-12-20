"""Check the full length of every tree base extrusion against the supporting pillars."""
import argparse
import math
from pathlib import Path
import tempfile

from compare_reference import crosses, parse
from fixtures import arch, save
from support_benchmark import BASE
from threemf_benchmark import run
from tree_root_benchmark import clearance_cases


def distance(a, b, rect):
    if crosses(a, b, rect):
        return 0.
    x, y, u, v = rect
    # A closest pair includes a segment endpoint or a rectangle vertex.
    best = min(math.hypot(max(x-p, p-u, 0), max(y-q, q-v, 0)) for p, q in (a, b))
    dx, dy = b[0]-a[0], b[1]-a[1]
    length2 = dx*dx+dy*dy
    for p, q in ((x, y), (x, v), (u, y), (u, v)):
        cx, cy = p-a[0], q-a[1]
        t = min(1., max(0., (cx*dx + cy*dy)/length2))
        best = min(best, math.hypot(cx-dx*t, cy-dy*t))
    return best


def test(inspect, model, angle, style, walls, width, gap=.35, ledge=False):
    raw, _ = run([inspect, model, '--profile', 'examples/trees.json',
                  '--support-style', style, '--tree-support-wall-count', str(walls),
                  '--support-line-width', str(width), '--initial-layer-line-width', '0.4',
                  '--support-object-xy-distance', str(gap), '--high-precision-gcode', '1'])
    layers = parse(raw, False)
    c, s = math.cos(math.radians(angle)), math.sin(math.radians(angle))
    x, y, u, v = layers[0].bounds()

    def local(point):
        px, py = point[0]-(x+u)/2, point[1]-(y+v)/2
        return px*c+py*s, -px*s+py*c

    # Until the roof starts, the outer-wall bounds center is the
    # midpoint of the two pillars or the center of the only pillar.
    boxes = [(-2, -4, 2, 4)] if ledge else [(-10, -4, -6, 4), (6, -4, 10, 4)]
    count, worst = 0, 0.
    for layer in layers[1:]:
        for (start, end), (role, w, *_) in zip(layer.segments, layer.beads):
            if role != BASE:
                continue
            count += 1
            a, b = local(start), local(end)
            required = gap+w/2
            # A segment separated by the required distance on either
            # axis already clears the entire rectangle.
            for box in boxes:
                if (max(a[0], b[0]) < box[0]-required or min(a[0], b[0]) > box[2]+required or
                        max(a[1], b[1]) < box[1]-required or min(a[1], b[1]) > box[3]+required):
                    continue
                worst = max(worst, required-distance(a, b, box))
    if not count or worst > .002:
        raise ValueError(f'{angle}° {style} {walls} walls {width} mm, gap {gap} mm, ledge {ledge}, {count} paths, clearance loss {worst:.5f} mm')
    return count, worst


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument('--gaps', action='store_true', help='Use the tree root clearance benchmark cases')
    modes.add_argument('--tall', action='store_true', help='Use 16 mm pillars and include a 30 degree rotation')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
        path = Path(tmp)/'arch.stl'
        results = []
        if args.gaps:
            for style, ledge, height, angle, _, options in clearance_cases():
                save(path, arch(angle, cantilever=ledge, height=height))
                gap = options['support_object_xy_distance']
                results.append(test(args.inspect, path, angle, style, 0, .4, gap, ledge))
        else:
            for angle in ((0, 17, 30, 45, 73) if args.tall else (0, 17, 45, 73)):
                save(path, arch(angle, height=16 if args.tall else 2))
                for style in ('organic', 'tree_slim', 'tree_strong', 'tree_hybrid'):
                    for walls in (0, 1, 2):
                        for width in (.4, .5):
                            results.append(test(args.inspect, path, angle, style, walls, width))
        print(f'{len(results)} jobs, {sum(n for n, _ in results)} segments, '
              f'max clearance loss {max(e for _, e in results):.6f} mm')
