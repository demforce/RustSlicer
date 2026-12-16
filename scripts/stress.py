"""Generate large local benchmarks without redistributing any STL. Requires numpy."""
import numpy as np
from pathlib import Path
import struct
import sys
from fixtures import write

def repeat(src,out,offsets):
    data=np.fromfile(src,dtype=[('n','3f'),('v','(3,3)f'),('a','u2')],offset=84)
    with out.open('wb') as f:
        f.write(bytes(80)+struct.pack('<I',len(data)*len(offsets)))
        for x,y in offsets:
            d=data.copy()
            d['v']+=[x,y,0]
            f.write(d.tobytes())

if __name__=='__main__':
    folder=Path(sys.argv[2])
    folder.mkdir(parents=True)
    write(folder/'cube.stl',10,18)
    repeat(sys.argv[1],folder/'double.stl',[(0,0),(80,0)])
    repeat(folder/'cube.stl',folder/'many.stl',[(x*12,y*12)for x in range(10)for y in range(10)])
