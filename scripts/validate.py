"""Audit Rust simulation or experimental Cartesian Marlin offline. Never transmit."""
import math
import argparse
from pathlib import Path
import re
from compare_reference import arc


def audit(text, volume=(220.,220.,250.), limit=12., strict=True):
    lines=text.splitlines()
    sim=text.startswith('; SIMULATION ONLY')
    hardware=text.startswith('; EXPERIMENTAL Marlin')
    xyz=[0.,0.,0.]
    relative=erel=False
    scale=1.
    e=feed=total=peak=debt=0.
    zlast=-1.
    layers=moves=0
    preview=None
    sequence=[]
    deposits=0
    layer_start=0
    for i,line in enumerate(lines,1):
        if line.startswith('; PREVIEW '):
            _,_,n,fil,flow=line.split()
            preview=int(n),float(fil)
            if not (0<float(flow)<=40 and math.isfinite(float(fil))):
                raise ValueError('Invalid preview')
            limit=min(limit,float(flow))
        if line.startswith(';LAYER:'):
            if int(line[7:])!=layers or (layers and deposits==layer_start):
                raise ValueError('Missing or empty layer')
            layers+=1
            layer_start=deposits
        words=line.split(';')[0].upper().split()
        if not words:
            continue
        op=words.pop(0)
        sequence.append(op)
        fields={}
        allowed={'G0':'XYZEF','G1':'XYZEF','G2':'XYZEIJF','G3':'XYZEIJF',
                 'G92':'E','M204':'PT',**{k:'S' for k in ('M104','M109','M140','M190','M106')}}
        for word in words:
            if not re.fullmatch(r'[A-Z][+-]?(?:\d+(?:\.\d*)?|\.\d+)',word) or word[0] in fields or word[0] not in allowed.get(op,''):
                raise ValueError(f'{i}: unsupported parameter {word}')
            value=float(word[1:])
            if not math.isfinite(value):
                raise ValueError('Non-finite value')
            fields[word[0]]=value
        if op in ('G20','G21'):
            scale=25.4 if op=='G20' else 1.
        elif op in ('G90','G91'):
            relative=erel=op=='G91'
        elif op in ('M82','M83'):
            erel=op=='M83'
        elif op=='G92':
            if 'E' not in fields:
                raise ValueError('Only E reset supported')
            e=fields['E']*scale
        elif op in ('G0','G1','G2','G3'):
            if 'F' in fields:
                feed=fields['F']*scale/60
                if not 0<feed<=300:
                    raise ValueError('Invalid feed rate')
            dest=[(xyz[k] if relative else 0)+fields[a]*scale if a in fields else xyz[k] for k,a in enumerate('XYZ')]
            if any(not 0<=v<=vmax for v,vmax in zip(dest,volume)):
                raise ValueError(f'{i}: out of bounds')
            delta=0.
            if 'E' in fields:
                delta=fields['E']*scale-(0 if erel else e)
                e+=delta
            length=math.dist(dest,xyz)
            if op in ('G2','G3'):
                ij={a:fields.get(a,0)*scale for a in 'IJ'}
                cx,cy=xyz[0]+ij['I'],xyz[1]+ij['J']
                r=math.hypot(*ij.values())
                if not 0<r<=10000 or abs(math.hypot(dest[0]-cx,dest[1]-cy)-r)>0.002 or dest[2]!=xyz[2]:
                    raise ValueError('Invalid arc')
                prev=xyz[:2]
                length=0.
                for point in arc(prev,dest[:2],ij,op=='G2'):
                    if any(not 0<=v<=m for v,m in zip(point,volume)):
                        raise ValueError('Arc outside volume')
                    length+=math.dist(prev,point)
                    prev=point
            if 'X' in fields or 'Y' in fields or op in ('G2','G3'):
                moves+=1
            if delta<0:
                debt-=delta
            elif delta>0 and length==0:
                debt-=delta
                if debt< -1e-6:
                    raise ValueError('Unexpected stationary extrusion')
            elif delta>0:
                if debt>1e-6 or feed<=0 or dest[2]<=0 or dest[2]<zlast or (strict and not layers):
                    raise ValueError('Invalid extrusion state')
                if strict and ((deposits==layer_start and dest[2]<=zlast) or (deposits>layer_start and dest[2]!=zlast)):
                    raise ValueError('Layer Z inconsistent')
                zlast=dest[2]
                total+=delta
                deposits+=1
                flow=delta*math.pi*(1.75/2)**2*feed/length
                peak=max(flow,peak)
                if flow>limit+0.02:
                    raise ValueError(f'{i}: flow {flow:.3f} exceeds limit')
            xyz=dest
        elif op in ('G28','M104','M109','M140','M190','M106','M107','M204','M400','M84'):
            if not hardware:
                raise ValueError('Machine command in simulation')
            if op in ('M104','M109','M140','M190','M106'):
                v=fields.get('S',-1)
                lo,hi={'M109':(180,245),'M104':(0,245),'M140':(0,90),'M190':(0,90),'M106':(0,255)}[op]
                if not lo<=v<=hi:
                    raise ValueError('Invalid setpoint')
            if op=='M204' and any(not 50<=fields.get(a,0)<=1500 for a in 'PT'):
                raise ValueError('Acceleration')
        else:
            raise ValueError(f'{i}: unsupported {op}')
    if abs(debt)>1e-6:
        raise ValueError('Unbalanced retraction')
    if strict:
        if not preview or not layers or deposits==layer_start or preview[0]!=moves or abs(preview[1]-total)>0.000001+deposits*5.1e-8:
            raise ValueError('Incomplete or inconsistent preview')
        if sim:
            if sequence[:3]!=['G21','G90','M83'] or not lines[-1]=='; END SIMULATION':
                raise ValueError('Simulation incomplete')
        elif hardware:
            if sequence[:12]!='G21 G90 M83 M107 M140 M190 G28 G1 M104 M109 M204 G92'.split() or sequence[-7:]!='M400 M104 M140 M107 G1 M400 M84'.split() or lines[-6:-3]!=['M104 S0','M140 S0','M107'] or any(op not in ('G1','M106') for op in sequence[12:-7]):
                raise ValueError('Unexpected startup or shutdown')
        else:
            raise ValueError('Unknown format')
    return dict(layers=layers,moves=moves,filament_mm=total,peak_mm3_s=peak,end=xyz)


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('file',type=Path)
    parser.add_argument('--a1',action='store_true')
    args=parser.parse_args()
    data=args.file.read_text()
    if args.a1 and not data.startswith('; SIMULATION ONLY'):
        parser.error('A1 simulation only')
    print(audit(data,(256.,)*3 if args.a1 else (220.,220.,250.)))
