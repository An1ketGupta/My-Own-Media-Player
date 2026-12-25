"""args: exe-or-vlc media [jumps]. Paused video, arrow key jumps of 5 s; time until the picture on the screen changes. Reads only its own window while it is on top."""
import sys,os; exe,med=sys.argv[1:3]; N=int((sys.argv[3:]+['14'])[0]); sys.path.insert(0,'.build/compare'); import awake
src=open('.build/compare/compare.py',encoding='utf-8').read().split('rows_all=[]; n=0')[0].replace("Path(__file__)","Path('.build/compare/compare.py')"); sys.argv=['x']; exec(src)
if exe!='vlc': APPS['velour']=[exe,'--runtime-dir',str(R/'runtime/mpv')]
app='vlc' if exe=='vlc' else 'velour'; p,_=start(app,{'1080':F,'4k':K}[med],'e'); h=wait(lambda:window(p.pid)); place(h); time.sleep(3)
me=w.DWORD(); u.GetWindowThreadProcessId(w.HWND(h),ctypes.byref(me))
def key(v,ext=0):
    for m,l in((0x100,1),(0x101,0xC0000001)): u.PostMessageW(w.HWND(u.GetFocus() or h),m,v,l|(ext<<24))
box=(60+850,60+330,60+1330,60+560)
def look():
    if any(owner(x,y)!=me.value for x in(box[0],box[2]-1) for y in(box[1],box[3]-1)): return None
    return ImageGrab.grab(box).convert('L').resize((105,58),0).tobytes()
def far(a,b): return sum(abs(x-y)>40 for x,y in zip(a,b))
key(0x20); time.sleep(1); t=[]; miss=0
for i in range(N):
    a=look(); 
    if a is None: miss+=1; continue
    t0=time.perf_counter(); key(0x27,1); d=None
    while time.perf_counter()-t0<2:
        c=look()
        if c and far(a,c)>12: d=time.perf_counter()-t0; break
    t.append(d) if d else None; miss+=d is None; time.sleep(.45)
s=b.Sampler(p.pid); time.sleep(4); mem=s.sample()['working_set']>>20; s.close(); print('memory',mem,'untouched',round(untouched()),app,med,len(t),'jumps, missed',miss,'median %.3f max %.3f'%(statistics.median(t),max(t)) if t else ''); close(p)
