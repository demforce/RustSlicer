"""Parameterized offline regression cases. Each generated method is one case."""
import io
import pathlib
import tempfile
import zipfile
import subprocess
import unittest
import sys
import math
from compare_reference import summary
from validate import audit

ROOT=pathlib.Path(__file__).resolve().parents[1]
BIN=ROOT/('target/release/examples/inspect.exe' if sys.platform=='win32' else 'target/release/examples/inspect')
REL='<Relationships><Relationship Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel" Target="/3D/item.model"/></Relationships>'


def model(unit='millimeter',factor=1.,angle=0,scale=1.):
    # Independent rectangular solid, 8 x 5 x 2 mm. Nested transform plus
    # a distinct build instance. First translation rotates with the component.
    vertices=[(x/factor,y/factor,z/factor) for z in [0,2] for x,y in [(0,0),(8,0),(8,5),(0,5)]]
    v=''.join(f'<vertex x="{x}" y="{y}" z="{z}"/>' for x,y,z in vertices)
    faces=[(0,3,2,1),(4,5,6,7)]+[(k,(k+1)%4,(k+1)%4+4,k+4) for k in range(4)]
    t=''.join(f'<triangle v1="{a}" v2="{u}" v3="{w}"/>' for a,b,c,d in faces for u,w in [(b,c),(c,d)])
    c=round(math.cos(math.radians(angle)))*scale
    s=round(math.sin(math.radians(angle)))*scale
    return f"""<model xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" unit="{unit}"><resources>
    <object id="1"><mesh><vertices>{v}</vertices><triangles>{t}</triangles></mesh></object>
    <object id="2"><components><component objectid="1" transform="1 0 0 0 1 0 0 0 1 {2/factor} 0 0"/></components></object>
    </resources><build><item objectid="2" transform="{c} {s} 0 {-s} {c} 0 0 0 1 0 0 0"/>
    <item objectid="1" transform="1 0 0 0 1 0 0 0 1 {40/factor} 0 0"/></build></model>"""


def archive(xml,rel=REL,extra=None):
    data=io.BytesIO()
    with zipfile.ZipFile(data,'w',zipfile.ZIP_DEFLATED) as z:
        z.writestr('_rels/.rels',rel)
        z.writestr('[Content_Types].xml','<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>')
        z.writestr('3D/item.model',xml)
        if extra:
            z.writestr(extra,b'M104 S999')
    return data.getvalue()


class Core(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        subprocess.run(['cargo','build','--release','--locked','--example','inspect'],cwd=ROOT,check=True)
        cls.temp=tempfile.TemporaryDirectory()
        cls.file=pathlib.Path(cls.temp.name)/'Città prova.3mf'

    @classmethod
    def tearDownClass(cls):
        cls.temp.cleanup()

    def invoke(self,data):
        self.file.write_bytes(data)
        return subprocess.run([BIN,self.file],capture_output=True,timeout=15)

    def geometry(self,unit,factor,angle,scale):
        result=self.invoke(archive(model(unit,factor,angle,scale),extra='Metadata/plate.gcode'))
        self.assertEqual(result.returncode,0,result.stderr)
        self.assertNotIn(b'M104',result.stdout)
        n,(x,y)=summary(result.stdout.decode(),False)
        xmin,ymin,ymax={0:(2*scale,0,max(5,5*scale)),90:(-5*scale,0,max(5,10*scale)),
                       180:(-10*scale,-5*scale,5),270:(0,-10*scale,5)}[angle]
        self.assertEqual((n,x,y),(10,round(48-xmin-0.4,3),round(ymax-ymin-0.4,3)))

    def reject(self,data):
        p=self.invoke(data)
        self.assertEqual(p.returncode,1,p.stderr)
        self.assertFalse(p.stdout)

    def test_no_cli_stl_or_3mf(self):
        self.reject(b'PK')

    def test_box_retriangulated(self):
        a=model()
        start=a.index('<triangle ')
        end=a.index('<triangle ',a.index('<triangle ',start+1)+1)
        b=a[:start]+'<triangle v1="1" v2="0" v3="3"/><triangle v1="1" v2="3" v3="2"/>'+a[end:]
        codes=[self.invoke(archive(v)).stdout.decode() for v in (a,b)]
        self.assertEqual(*[summary(code,False) for code in codes])


class Modal(unittest.TestCase):
    def motion(self,unit,relative,erel,axis):
        f=25.4 if unit=='G20' else 1.
        cmd=[unit,'G91' if relative else 'G90','M83' if erel else 'M82','G92 E1',
             f'G1 X1 Y1 Z0.01 F{600/f}',f'G1 {axis}{1 if relative else 2} E{0.001 if erel else 1.001}']
        result=audit('\n'.join(cmd),strict=False)
        self.assertAlmostEqual(result['filament_mm'],0.001*f)
        self.assertAlmostEqual(result['end']['XYZ'.index(axis)],(1.01 if axis=='Z' and relative else 2)*f)

    def bad(self,line):
        with self.assertRaises(ValueError):
            audit('G21\nG90\nM83\nG1 X5 Y5 Z1 F600\n'+line,strict=False)

    def test_retraction(self):
        self.assertEqual(audit('M83\nG1 E-1 F1200\nG1 E1',strict=False)['filament_mm'],0.)

    def test_arc_flow(self):
        for op in ('G2','G3'):
            r=audit(f'G1 X5 Y5 Z1 F60\n{op} I2 E1',strict=False)
            self.assertAlmostEqual(r['peak_mm3_s'],0.875**2/4,places=3)

    def test_truncated_simulation(self):
        with self.assertRaises(ValueError):
            audit('; SIMULATION ONLY\nG21\nG90\nM83\n;LAYER:0\nG1 Z1 F60')


def case(cls,name,method,*args):
    setattr(cls,'test_'+name,lambda self:method(self,*args))


for unit,factor in [('millimeter',1.),('micron',0.001),('meter',1000.),('inch',25.4),('foot',304.8),('centimeter',10.)]:
    for angle in (0,90,180,270):
        for scale in (0.5,1.,1.5):
            case(Core,f'{unit}_{angle}_{int(scale*100)}',Core.geometry,unit,factor,angle,scale)

for name,old,new in [('wrong_namespace','2015/02','2020/00'),('singular','transform="1','transform="0'),('collapsed','v1="0"','v1="3"'),('cycle','component objectid="1"','component objectid="2"'),('unknown','item objectid="2"','item objectid="7"'),
                     ('unit','millimeter','parsec'),('bad_z','z="0.0"','z="nan"'),('vertex','v1="0"','v1="88"'),
                     ('duplicate','id="2"','id="1"'),('truncated','</model>',''),('zero','id="1"','id="0"'),
                     ('transform','transform="1','transform="oops'),('short','transform="1 0','transform="0'),
                     ('extension','<model ','<model requiredextensions="p" '),('dtd','<model ','<!DOCTYPE model><model '),
                     ('open','<triangle v1="0"','<triangle v1="1"'),('nesting','<resources>','<resources>'+'<a>'*34+'</a>'*34)]:
    case(Core,'reject_'+name,Core.reject,archive(model().replace(old,new,1)))
for name,path in [('parent','../a'),('absolute','/etc/test'),('drive','C:/test'),('backslash','a\\b')]:
    case(Core,'path_'+name,Core.reject,archive(model(),extra=path))
for name,rel in [('external',REL.replace('Target=', 'TargetMode="External" Target=')),('missing',REL.replace('item','none')),('alias',REL.replace('3D/','../'))]:
    case(Core,'rel_'+name,Core.reject,archive(model(),rel))
for unit in ('G20','G21'):
    for relative in (True,False):
        for erel in (True,False):
            for axis in 'XYZ':
                case(Modal,f'{unit}_{relative}_{erel}_{axis}',Modal.motion,unit,relative,erel,axis)
for i,line in enumerate(('G1 X-1','G1 Y-1','G1 Z-0.1','G1 X221','G1 Y221','G1 Z251','G91\nG1 X216',
                        'G20\nG1 Y9','G1 Xnan','G1 Yinf','G1 F0','G1 F18001','G1 F-1','G1 X5 X6',
                        'G1 X6 E2','G92 X2','G1 E-2','G1 E1','M104 S1','G28','M600','G2 X7 R1',
                        'G3 X10 I1','G2 I-4','G3 J-4','G3 I1 Z2','G1 X8 A3','G1 X6 E0.01\nG1 Y8 Z0.5 E0.01')):
    case(Modal,f'block_{i}',Modal.bad,line)
