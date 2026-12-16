"""Generate thin paths and support fixtures, measure layer one with Shapely >= 2.1."""
from pathlib import Path
import math
import csv
import subprocess
import sys
import shapely as sh
from shapely import Polygon, Point, LineString, box, affinity
from fixtures import save
from compare_reference import compare, FIELDS
from validate import audit

ROOT=Path(__file__).resolve().parents[1]
BIN=ROOT/'target/release/examples/inspect'


def solid(poly, height, upright=False):
    poly=sh.orient_polygons(poly)
    def pt(x,y,z):
        return (x,-z,y) if upright else (x,y,z)
    for tri in sh.constrained_delaunay_triangles(poly).geoms:
        ring=list(sh.orient_polygons(tri).exterior.coords)[:3]
        yield [pt(x,y,height) for x,y in ring]
        yield [pt(x,y,0) for x,y in reversed(ring)]
    for loop in [poly.exterior,*poly.interiors]:
        for a,b in zip(loop.coords,loop.coords[1:]):
            p,q,r,s=pt(*a,0),pt(*b,0),pt(*b,height),pt(*a,height)
            yield p,q,r
            yield p,r,s


def variants():
    for w in [0.12,0.25,0.26,0.30,0.54,0.56,0.61,0.79,1.19]:
        yield f'line-{w}',box(0,0,10,w)
    yield 'taper',Polygon([(0,0),(12,0),(12,1.16),(0,0.3)])
    yield 'eccentric',Point(0,0).buffer(6,24)-Point(0.1,0).buffer(5.58,24)
    yield 'S',LineString([(k/5,math.sin(k/9)) for k in range(61)]).buffer(0.16,cap_style='flat')
    yield 'T',box(0,0,6,0.3)|box(2.85,0,3.15,5)
    yield 'Y',LineString([(3,0),(3,4),(0,7)]).buffer(0.16)|LineString([(3,4),(6,7)]).buffer(0.16)


def footprint(code,poly):
    # Reconstruct rectangular extrusion widths from E. Flat segment caps
    # avoid counting a fresh circular cap at every subdivision.
    parts=[]
    volume=0.
    pos=(0.,0.)
    for line in code.split(';LAYER:1\n')[0].splitlines():
        if not line.startswith('G1 X'):
            continue
        v={k:float(n) for k,n in FIELDS.findall(line)}
        end=v['X'],v['Y']
        if 'E' in v and pos!=end:
            vol=v['E']*math.pi*0.875**2
            volume+=vol
            parts.append(LineString([pos,end]).buffer(vol/0.4/math.dist(pos,end),cap_style='flat'))
        pos=end
    a,b,c,d=poly.bounds
    target=affinity.translate(poly,110-(a+c)/2,110-(b+d)/2)
    ink=sh.union_all(parts)
    return [round(x,5) for x in (target.area,(target-ink).area,(ink-target).area,
                                sum(p.area for p in parts)-ink.area,volume)]


def main(folder,orca=None):
    folder.mkdir(parents=True,exist_ok=False)
    with (folder/'coverage.csv').open('w',newline='') as f:
        writer=csv.writer(f)
        writer.writerow(['case','status','area','gap','excess','overlap','volume','orca_max_xy'])
        for name,poly in variants():
            src=folder/(name+'.stl')
            save(src,list(solid(poly,1)))
            run=subprocess.run([BIN,src],capture_output=True,text=True)
            if run.returncode:
                writer.writerow([name,run.stderr.strip()])
                continue
            audit(run.stdout)
            err=''
            if orca:
                dest=(folder/name).resolve()
                dest.mkdir()
                cmd=[orca,'--slice','0','--align-to-y-axis=0','--export-statistics','--outputdir',dest,
                     '--layer-height=0.2','--initial-layer-print-height=0.2','--outer-wall-line-width=0.4',
                     '--use-relative-e-distances=0',src.resolve()]
                try:
                    subprocess.run(cmd,check=True)
                    err=round(max(compare(run.stdout,(dest/'plate_1.gcode').read_text())),4)
                except (ValueError,subprocess.CalledProcessError) as e:
                    err=type(e).__name__
            writer.writerow([name,'sim',*footprint(run.stdout,poly),err])
    with (folder/'supports.csv').open('w',newline='') as f:
        writer=csv.writer(f)
        writer.writerow(['case','mode','layers','moves','filament_mm','peak_mm3_s','warnings','body_runs'])
        for name,poly in [('shelf',box(0,0,4,10)|box(0,8,16,10)),
                          ('bridge',box(0,0,12,10)-box(4,-1,8,8)),
                          ('arch',box(0,0,20,12)-Point(10,0).buffer(8,24)),
                          ('cavity',box(0,0,22,12)-box(2,2,20,9)),
                          ('slope',Polygon([(0,0),(4,0),(10,10),(0,10)])),
                          ('post',box(0,0,4,10))]:
            src=folder/(name+'.stl')
            save(src,list(solid(poly,8,True)))
            for mode in ('support','tree'):
                run=subprocess.run([BIN,src,mode],capture_output=True,text=True)
                if run.returncode:
                    writer.writerow([name,mode,run.stderr.strip()])
                    continue
                stats=audit(run.stdout)
                writer.writerow([name,mode,*[stats[k] for k in ('layers','moves','filament_mm','peak_mm3_s')],
                                 run.stdout.count('WARNING support'),run.stdout.count('TYPE:Supporto')])


if __name__=='__main__':
    main(Path(sys.argv[1]),*sys.argv[2:])
