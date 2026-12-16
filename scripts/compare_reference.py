"""Measure external bead centrelines, including bores, in every layer."""
import argparse
import math
import pathlib
import re
import statistics

FIELDS = re.compile(r"\b([XYZEIJ])([-+]?(?:\d*\.\d+|\d+))")
WALL = {"Outer wall", "Overhang wall", "Parete esterna", "Parete sottile", "Sbalzo"}


def arc(a, b, values, clockwise):
    """Approximate XY centre-offset arcs with chord error below 0.0005 mm."""
    x = a[0] + values.get("I", 0)
    y = a[1] + values.get("J", 0)
    radius = math.hypot(a[0]-x, a[1]-y)
    if radius <= 0:
        raise ValueError("Invalid arc radius or unsupported R arc")
    start = math.atan2(a[1]-y, a[0]-x)
    end = math.atan2(b[1]-y, b[0]-x)
    sign = -1 if clockwise else 1
    sweep = sign * (((end-start)*sign) % math.tau or math.tau)
    n = math.ceil(abs(sweep) / math.sqrt(0.004/radius))
    for j in range(1, n):
        angle = start + sweep*j/n
        yield x+radius*math.cos(angle), y+radius*math.sin(angle)
    yield b


def layers(text):
    """Parse Rust, Orca and Bambu comments. Track E mode and exclude wipes."""
    xy = None
    wall = relative = wiping = False
    paths = []
    e = 0.
    z = None
    for line in text.splitlines():
        if line.startswith((";LAYER:", ";LAYER_CHANGE", "; CHANGE_LAYER")):
            if z is not None:
                yield z, paths
            z, paths = 0., []  # Feature tags remain modal between layers.
        elif line.startswith((";Z:", "; Z_HEIGHT:")):
            z = float(line.split(":")[1])
        elif line.startswith((";TYPE:", "; FEATURE:")):
            wall = line.split(":", 1)[1].strip() in WALL
        elif line.startswith(("; WIPE_START", ";WIPE_START")):
            wiping = True
        elif line.startswith(("; WIPE_END", ";WIPE_END")):
            wiping = False
        elif line.startswith(("M82", "M83")):
            relative = line.startswith("M83")
        elif line.startswith(("G0 ", "G1 ", "G2 ", "G3 ", "G92 ")):
            v = {k:float(n) for k,n in FIELDS.findall(line.split(";")[0])}
            reset = line.startswith("G92 ")
            extruding = "E" in v and v["E"] > (0 if relative else e)
            if "E" in v:
                e = v["E"] if reset or not relative else e+v["E"]
            if z == 0 and "Z" in v:
                z = v["Z"]
            if not ("X" in v or "Y" in v):
                continue
            before = xy
            xy = v.get("X", xy[0] if xy else None), v.get("Y", xy[1] if xy else None)
            if reset or wiping or not (wall and extruding and z and before and None not in before):
                continue
            endpoints = arc(before, xy, v, line.startswith("G2 ")) if line.startswith(("G2 ", "G3 ")) else [xy]
            for pt in endpoints:
                if pt != before:
                    paths.append((before, pt))
                before = pt
    if z is not None:
        yield z, paths


def bounds(paths):
    if not paths:
        raise ValueError("No external extrusion found for layer")
    xs, ys = zip(*(point for line in paths for point in line))
    return min(xs), min(ys), max(xs), max(ys)


def extent(paths):
    x, y, a, b = bounds(paths)
    return round(a-x, 3), round(b-y, 3)


def summary(text, reference):
    count = 0
    size = None
    for _, paths in layers(text):
        count += 1
        if count == 1:
            size = extent(paths)
    if not count:
        raise ValueError("No layers")
    return count, size


def samples(paths, offset):
    import numpy as np
    # Retain short segments and sample long ones every 0.05 mm.
    p = np.asarray(paths) - offset
    n = np.ceil(np.linalg.norm(p[:,1]-p[:,0], axis=1)/0.05).astype(int)
    index = np.repeat(np.arange(len(p)), n)
    t = (np.arange(len(index)) - np.repeat(np.cumsum(n)-n, n))/n[index]
    return p[index,0] + t[:,None]*(p[index,1] - p[index,0]), p, index


def distances(origin, target):
    """Query nearby segments then project onto them (not just vertices)."""
    import numpy as np
    from scipy.spatial import cKDTree
    points = origin[0]
    cloud, lines, index = target
    ids = cKDTree(cloud).query(points, k=min(6, len(cloud)))[1]
    near = lines[index[ids.reshape(len(points), -1)]]
    ab = near[:,:,1] - near[:,:,0]
    ap = points[:,None,:] - near[:,:,0]
    t = np.clip((ap*ab).sum(axis=2)/(ab*ab).sum(axis=2), 0, 1)
    return np.linalg.norm(ap-t[:,:,None]*ab, axis=2).min(axis=1)


def topology(paths):
    # Count continuous closed extrusion runs, irrespective of winding.
    runs = []
    for a,b in paths:
        if not runs or runs[-1][-1] != a:
            runs.append([a])
        runs[-1].append(b)
    loops = [r+[r[0]] for r in runs if math.dist(r[0],r[-1]) <= 0.1 and len(r)>3]
    def inside(p,r):
        x,y = p
        return sum((ay>y) != (by>y) and x < ax+(y-ay)*(bx-ax)/(by-ay)
                   for (ax,ay),(bx,by) in zip(r,r[1:])) % 2
    holes = sum(sum(inside(r[0],s) for s in loops if r is not s)%2 for r in loops)
    return len(runs), len(loops)-holes, holes, len(runs)-len(loops)


def raw(paths):
    x,y,a,b = bounds(paths)
    return a-x,b-y


def overlay(path, i, s, t, centre):
    with path.open('w') as f:
        print('<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="600" viewBox="0 0 1000 600"><rect width="100%" height="100%" fill="white"/>', file=f)
        print(f'<text x="20" y="35" font-size="22">Strato {i}  ·  Rust (blu) / Orca (rosso)  ·  dettaglio 3 × 3 mm</text>',file=f)
        print('<defs><clipPath id="zoom"><rect x="590" y="125" width="390" height="390"/></clipPath></defs>',file=f)
        print(f'<circle cx="{280+8*centre[0]}" cy="{320-8*centre[1]}" r="14" fill="none" stroke="#333"/>',file=f)
        for x,y,z in [(280,320,8),(785,320,130)]:
            if z!=8:
                print('<g clip-path="url(#zoom)">',file=f)
            for lines,color in [(s[1],"#007ab5"),(t[1],"#ec332b")]:
                d = []
                for a,b in lines:
                    u,v = (a,b) if z==8 else (a-centre,b-centre)
                    if z!=8 and any(min(u[k],v[k])>1.5 or max(u[k],v[k])< -1.5 for k in (0,1)):
                        continue
                    d.append(f'M{x+u[0]*z:.3f} {y-u[1]*z:.3f}L{x+v[0]*z:.3f} {y-v[1]*z:.3f}')
                print(f'<path d="{"".join(d)}" stroke="{color}" stroke-width="1.6" opacity=".75" fill="none"/>',file=f)
            if z!=8:
                print('</g>',file=f)
        print('</svg>',file=f)

def compare(a, b, contours=False, report=None):
    import csv
    rows = []
    worst = {}
    contours = contours or report is not None
    omitted = {int(i):int(n) for i,n in re.findall(r";LAYER:(\d+)\s+; WARNING omitted thin regions: (\d+)",a)}

    left, right = list(layers(a)), list(layers(b))
    if not left or len(left) != len(right):
        raise ValueError(f"Different or empty layers: {len(left)} vs {len(right)}")
    errors, deviations = [], []
    print(f"Rust {len(left)} layers {extent(left[0][1])}, Orca {len(right)} layers {extent(right[0][1])}")
    if contours:
        import numpy as np
        def centre(data):
            box = np.array([bounds(p) for _, p in data])
            return (box[:,:2].min(axis=0)+box[:,2:].max(axis=0))/2
        # One translation for the entire model, never realign layers independently.
        offset1, offset2 = centre(left), centre(right)
    for i, ((z1, p), (z2, q)) in enumerate(zip(left, right), 1):
        if abs(z1-z2) > 0.001:
            raise ValueError(f"Z mismatch on layer {i}: {z1} vs {z2}")
        errors.append(max(abs(x-y) for x,y in zip(extent(p),extent(q))))
        if contours:
            s, t = samples(p, offset1), samples(q, offset2)
            d,e = distances(s,t), distances(t,s)
            deviations.extend([d,e])
            if report:
                dx,dy = (round(abs(x-y),3) for x,y in zip(extent(p),extent(q)))
                rows.append([i,z1,z2,*extent(p),*extent(q),*raw(p),*raw(q),dx,dy,
                             *topology(p),*topology(q),omitted.get(i-1,0),d.max(),e.max()])
                for key,val,point in [('xy',errors[-1],s[0][np.argmax(d)]),
                                      ('contours', max(d.max(),e.max()),s[0][np.argmax(d)] if d.max()>=e.max() else t[0][np.argmax(e)])]:
                    if key not in worst or val>worst[key][0]:
                        worst[key]=(val,i,s,t,point)
    if report:
        report.mkdir(parents=True,exist_ok=True)
        with (report/'layers.csv').open('w',newline='') as f:
            writer=csv.writer(f)
            writer.writerow("layer rz oz rx ry ox oy raw_rx raw_ry raw_ox raw_oy dx dy r_runs r_islands r_holes r_open o_runs o_islands o_holes o_open omitted rust_to_orca orca_to_rust".split())
            writer.writerows(rows)
        for key,(_,i,s,t,point) in worst.items():
            overlay(report/(key+'.svg'),i,s,t,point)
    print(f"Max XY extent error {max(errors):.4f} mm, median {statistics.median(errors):.4f} mm. "
          f"{sum(x <= 0.0100001 for x in errors)}/{len(errors)} layers within 0.01 mm.")
    if contours:
        print("Sampled contour distances in mm (median, p95, max)", np.quantile(np.concatenate(deviations), [0.5, 0.95, 1]))
    return errors


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rust", type=pathlib.Path)
    parser.add_argument("orca", type=pathlib.Path)
    parser.add_argument("--contours", action="store_true", help="requires numpy and scipy")
    parser.add_argument("--report", type=pathlib.Path)
    args = parser.parse_args()
    errors = compare(args.rust.read_text(), args.orca.read_text(), args.contours, args.report)
    if max(errors) > 0.0100001:
        raise SystemExit("XY envelope outside 0.01 mm tolerance")
