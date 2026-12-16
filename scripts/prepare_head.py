"""Build the local A1 asset from the registered, audited 24-solid STEP (CadQuery 2.7)."""
import hashlib
from pathlib import Path
import struct
import cadquery as cq
import numpy as np
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRep import BRep_Tool
from OCP.TopLoc import TopLoc_Location
from OCP.TopAbs import TopAbs_REVERSED

ROOT = Path(__file__).resolve().parents[1] / "local-a1"
STEP = ROOT / "A1-toolhead.step"


def triangles(solid):
    BRepMesh_IncrementalMesh(solid.wrapped, 0.008, False, 0.07, True)
    for face in solid.Faces():
        loc = TopLoc_Location()
        mesh = BRep_Tool.Triangulation_s(face.wrapped, loc)
        transform = loc.Transformation()
        points = np.array([mesh.Node(i+1).Transformed(transform).Coord()
                           for i in range(mesh.NbNodes())])
        indices = np.array([mesh.Triangle(i+1).Get() for i in range(mesh.NbTriangles())]) - 1
        if face.wrapped.Orientation() == TopAbs_REVERSED:
            indices = indices[:, ::-1]
        yield points[indices]


def main():
    # Component IDs, nozzle exclusion and calibration apply only to this assembly.
    if hashlib.sha256(STEP.read_bytes()).hexdigest() != '73f91ae6d0fb27e06001f3d74be68e78ba862db1e59ecb417495ff6cba514c19':
        raise ValueError('Expected the aligned A1-toolhead.step from the local analysis')
    solids = cq.importers.importStep(str(STEP)).val().Solids()
    if len(solids) != 24 or not all(s.isValid() for s in solids):
        raise ValueError('Invalid A1 assembly')
    tmp = ROOT / 'head.tmp'
    with tmp.open('wb') as out:
        out.write(b'A1CAD01\0')
        for index, solid in enumerate(solids, 1):
            t = np.concatenate(list(triangles(solid)))
            if not np.isfinite(t).all() or len(t) == 0:
                raise ValueError(index)
            if index in (19, 22, 23):
                expected = {19: 0., 22: 2.7, 23: 5.4}[index]
                if abs(t[:, :, 2].min()-expected) > 0.001:
                    raise ValueError('Incorrect registration or solid order')
            out.write(struct.pack('<I', len(t)))
            out.write(t.astype('<f4').tobytes())
    tmp.replace(ROOT / 'head.bin')


if __name__ == '__main__':
    main()
