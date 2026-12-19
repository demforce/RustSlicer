"""Internal checks for SLA support placement, accounting and rasterization."""
import csv
import io
import json
import subprocess
import sys
from PIL import Image


def run(cmd, *extra):
    result = subprocess.run([*cmd, *extra], capture_output=True, timeout=60)
    if result.returncode:
        raise RuntimeError([cmd, result.stderr.decode()])
    return result.stdout


out = csv.writer(sys.stdout)
out.writerow(['part', 'mode', 'layers', 'contacts', 'links', 'rejected', 'support_mm3',
              'pad_mm3', 'model_mm3', 'mask_layer', 'mask_area', 'section_area'])
for name in 'arch-0 arch-45 bracket bushing cantilever cylinder fin hole islands slot taper cube'.split():
    for mode in ('zigzag', 'cross', 'dynamic'):
        cmd = ['target/release/examples/inspect', f'fixtures/{name}.stl',
               '--profile', 'examples/planning/resin-support.json', '--support-pillar-connection-mode', mode]
        plan = json.loads(run(cmd, '--sla-plan'))
        layers = plan['layers']
        info = plan['supports']
        assert plan['support_mm3'] > 0 and info['grounded'] > 0 and not plan['ignored']
        for k in ('support', 'pad', 'model'):
            volume = sum(r[k+'_mm2'] * r['height_mm'] for r in layers)
            assert abs(volume-plan[k+'_mm3']) < 1e-6
        assert abs(sum(r['area_mm2']*r['height_mm'] for r in layers)-plan['resin_ml']*1000) < 1e-6
        layer = next(r for r in layers if r['top_mm'] >= 6 and r['support_mm2'] > 0)
        mask = Image.open(io.BytesIO(run(cmd, '--sla-mask-layer', str(layer['layer']))))
        w, h = plan['display']['pixel_mm']
        area = sum(mask.tobytes())/255*w*h
        expected = layer['area_mm2']
        assert abs(area/expected-1) < 0.005, (name, mode, area, expected)
        out.writerow([name, mode, len(layers), info['contacts'], info['links'], info['rejected'],
                      plan['support_mm3'], plan['pad_mm3'], plan['model_mm3'], layer['layer'], area, expected])
