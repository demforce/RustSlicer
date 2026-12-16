"""Xvfb 1440x960, scale 1, no WM, Python Xlib. Only use on an isolated test display."""
from Xlib import X, display, protocol
from Xlib.ext import xtest
import time,subprocess,sys
d=display.Display()
root=d.screen().root


def wait(condition):
    end=time.monotonic()+15
    while time.monotonic()<end:
        if condition():
            return
        time.sleep(0.02)
    raise RuntimeError('No matching frame')


def run(binary,model):
    start=time.monotonic()
    p=subprocess.Popen([binary,model])
    windows=[]
    def find():
        for w in root.query_tree().children:
            if w.get_wm_name()=='Orca in Rust | laboratorio':
                windows.append(w)
                return True
    wait(find)
    w=windows[0]
    def pixel(x,y):
        return list(root.get_image(x,y,1,1,X.ZPixmap,0xffffffff).data[:3])
    try:
        # Saturated mint slice button only when the file has been loaded.
        wait(lambda:pixel(1080,99)[1]>210 and pixel(1080,99)[2]<110)
        loaded=time.monotonic()
        xtest.fake_input(d,X.MotionNotify,x=955,y=100)
        xtest.fake_input(d,X.ButtonPress,1)
        xtest.fake_input(d,X.ButtonRelease,1)
        d.sync()
        wait(lambda:pixel(228,18)[1]>70 and pixel(228,18)[2]<50)
        print(model,'open_s',loaded-start,'click_to_preview_s',time.monotonic()-loaded,flush=True)
    finally:
        w.send_event(protocol.event.ClientMessage(window=w,client_type=d.intern_atom('WM_PROTOCOLS'),
                     data=(32,[d.intern_atom('WM_DELETE_WINDOW'),X.CurrentTime,0,0,0])))
        d.flush()
        if p.wait(timeout=10)!=0:
            raise RuntimeError('Abnormal application exit')


for path in sys.argv[2:]:
    for repeat in range(3):
        run(sys.argv[1],path)
