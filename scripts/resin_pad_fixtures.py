"""RustSlicer regression on existing solids with a raised and an embedded base."""
import csv
import json
import subprocess
import sys
import io
from PIL import Image

out=csv.writer(sys.stdout)
out.writerow(['part','around','layers','model_mm3','pad_mm3','pad_islands','tabs','first_mask_area','first_section_area'])
for name in 'arch-0 arch-45 bracket bushing cantilever cylinder fin hole islands slot taper cube'.split():
    for around in [0,1]:
        cmd=['target/release/examples/inspect',f'fixtures/{name}.stl','--profile','examples/planning/resin-pad.json',
             '--pad-around-object',str(around),'--pad-around-object-everywhere',str(around)]
        def run(*extra):
            result=subprocess.run([*cmd,*extra],capture_output=True,timeout=60)
            if result.returncode:
                raise RuntimeError([name,around,result.stderr.decode()])
            return result.stdout
        plan=json.loads(run('--sla-plan'))
        assert plan['pad_mm3']>0 and plan['model_mm3']>0 and not plan['ignored']
        layers=plan['layers']
        assert abs(sum(r['area_mm2']*r['height_mm'] for r in layers)-plan['resin_ml']*1000)<1e-6
        mask=Image.open(io.BytesIO(run('--sla-mask-layer','1')))
        w,h=plan['display']['pixel_mm']
        area=sum(mask.tobytes())/255*w*h
        expected=layers[0]['area_mm2']
        assert abs(area/expected-1)<0.002,(name,around,area,expected)
        out.writerow([name,around,len(layers),plan['model_mm3'],plan['pad_mm3'],plan['pad']['islands'],plan['pad']['connectors'],area,expected])
