"""Offline contour check for the Workshop and the pinned Orca G-code artifacts."""
from pathlib import Path
from math import hypot, cos, sin, tau, ceil
from collections import defaultdict
import re
import sys

workshop, orca = map(Path, sys.argv[1:])
def parse(path):
    layer=0; role=''; pos=[0.,0.,0.]; e=0.; erel=False
    out=defaultdict(list)
    for line in path.read_text().splitlines():
        if line.startswith((';LAYER_CHANGE','; LAYER ')):
            layer+=1; role=''
        if line.startswith(';TYPE:'): role=line[6:]
        if line.startswith('; TYPE '): role=line[7:]
        if not re.match(r'^([GM]\d+)(?:\s|$)',line):continue
        command=line.split()[0]; f={k:float(v) for k,v in re.findall(r'([XYZE])(-?(?:\d*\.\d+|\d+))',line.split(';')[0])}
        if command in ('M82','M83'): erel=command=='M83'
        if command=='G92':
            if 'E' in f:e=f['E']
            continue
        if command not in ('G0','G1'):continue
        prev=pos.copy()
        for i,k in enumerate('XYZ'):
            if k in f:pos[i]=f[k]
        de=0.
        if 'E' in f:
            de=f['E'] if erel else f['E']-e
            e=e+de
        if command=='G1' and de>0 and prev[:2]!=pos[:2] and layer and role:
            out[layer].append((role,tuple(prev[:2]),tuple(pos[:2]),pos[2]))
    return out
def reg(n,r,x):
    return [(x+r*cos(tau*i/n),16+r*sin(tau*i/n)) for i in range(n)]
models={'elbow':([[(10,10),(22,10),(22,14),(14,14),(14,22),(10,22)]],[]),'ring':([reg(8,6,16)],[reg(8,3,16)]),'islands':([reg(3,4,10),reg(6,4,22)],[])}
def inside(p,poly):
    # Winding-independent polygon interior for these simple fixtures.
    x,y=p
    return sum((a[1]>y)!=(b[1]>y) and x<(b[0]-a[0])*(y-a[1])/(b[1]-a[1])+a[0] for a,b in zip(poly,poly[1:]+poly[:1]))%2
def bbox(points):
    return tuple((min(d),max(d)) for d in zip(*points))
for name,(solids,holes) in models.items():
    mb=bbox([p for poly in solids for p in poly])
    spans = []
    for src,path in [('workshop',workshop/f'{name}.workshop.gcode'),('orca',orca/name/'plate_1.gcode')]:
        data=parse(path)
        assert sorted(data)==list(range(1,11)), (name,src,sorted(data))
        for li, lines in data.items():
            assert all(abs(z - li * 0.2) <= 0.001 for _, _, _, z in lines)
        walls=[p for role,a,b,z in data[5] if role in ('Wall(0)','Outer wall') for p in (a,b)]
        wb=bbox(walls)
        spans.append(tuple(b-a for a,b in wb))
        shift=[sum(b)/2-sum(m)/2 for b,m in zip(wb,mb)]
        bad=[]; covered=set(); total=0
        for li,lines in data.items():
            for role,a,b,z in lines:
                total+=1
                n=max(1,ceil(hypot(a[0]-b[0],a[1]-b[1])/.025))
                for i in range(n+1):
                    q=tuple(x+(y-x)*i/n-d for x,y,d in zip(a,b,shift))
                    regions=[j for j,s in enumerate(solids) if inside(q,s)]
                    if not regions or any(inside(q,h) for h in holes):
                        if len(bad)<4:bad.append((li,role,q))
                        break
                    covered.update(regions)
        print(name,src,'layers',len(data),'outer span',tuple(round(b-a,4) for a,b in wb),'paths',total,'regions',sorted(covered),'violations',bad)
        assert len(covered)==len(solids)
        assert not bad
    assert all(abs(a-b) <= 0.002 for a,b in zip(*spans)), (name, spans)
