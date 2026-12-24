"""Measure Velour and VLC from outside with the same method. Neither uses the person's settings or history."""
import sys as _s; _s.path.insert(0,".build/compare"); import awake
import ctypes, json, statistics, subprocess, sys, time
from ctypes import wintypes as w
from pathlib import Path
from PIL import ImageGrab
R=Path(__file__).resolve().parents[2]; sys.path.insert(0,str(R/'scripts'))
import benchmark_m5 as b
quick='--quick' in sys.argv
u=ctypes.WinDLL('user32'); u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
out=R/'.build/compare'/time.strftime('run-%H%M%S'); out.mkdir()
F=sorted(R.glob('.build/fin/bench-rerun-*/fixtures/baseline 1080p.mp4'))[-1]; K=R/'.build/compare/4k.mp4'
APPS={'velour':[str(R/'.build/package/0.1.0-alpha.2/Velour/velour.exe')],
 'vlc':[r'C:\Program Files (x86)\VideoLAN\VLC\vlc.exe','--ignore-config','--no-one-instance','--no-qt-privacy-ask','--no-qt-updates-notif','--no-qt-recentplay','--qt-continue=0','--no-media-library','--no-video-title-show','--no-qt-video-autoresize','--mmdevice-volume=0']}
CB=ctypes.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
def window(pid):
    best=[None,0]
    def f(h,_):
        p=w.DWORD(); u.GetWindowThreadProcessId(w.HWND(h),ctypes.byref(p))
        if p.value==pid and u.IsWindowVisible(w.HWND(h)):
            r=w.RECT(); u.GetWindowRect(w.HWND(h),ctypes.byref(r)); a=(r.right-r.left)*(r.bottom-r.top)
            if a>best[1] and r.right-r.left>250 and r.bottom-r.top>150: best[:]=[h,a]
        return True
    u.EnumWindows(CB(f),0); return best[0]
u.WindowFromPoint.restype=w.HWND; u.WindowFromPoint.argtypes=[w.POINT]
def owner(x,y):
    p=w.DWORD(); u.GetWindowThreadProcessId(w.HWND(u.WindowFromPoint(w.POINT(x,y))),ctypes.byref(p)); return p.value
def picture(h):
    # Reads the screen only where this player is on top, never another window.
    if not h: return 0
    r=w.RECT(); u.GetWindowRect(w.HWND(h),ctypes.byref(r)); cx,cy=(r.left+r.right)//2,(r.top+r.bottom)//2
    me=w.DWORD(); u.GetWindowThreadProcessId(w.HWND(h),ctypes.byref(me))
    if any(owner(x,y)!=me.value for x in (cx-150,cx,cx+149) for y in (cy-90,cy,cy+89)): return 0
    im=ImageGrab.grab((cx-150,cy-90,cx+150,cy+90)).convert('RGB').resize((30,18),0).get_flattened_data()
    return sum(max(p)-min(p)>120 for p in im)/540   # test video is strongly colored; both interfaces are not
def place(h): u.SetWindowPos(w.HWND(h),w.HWND(-1),60,60,1375,875,0x0010)
KEEP=False
def start(app,media,n):
    d=out/('data-kept' if KEEP else f'data-{n}'); a=list(APPS[app])+(['--data-dir',str(d)] if app=='velour' else [])
    if app=='velour':
        d.mkdir(exist_ok=True); (d/'settings.toml').write_text('schema_version = 1\n\n[playback]\nvolume = 0.0\n')
    t=time.perf_counter(); p=subprocess.Popen(a+([str(media)] if media else []),stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL); return p,t
def close(p):
    t=time.perf_counter(); h=window(p.pid)
    if h: u.PostMessageW(w.HWND(h),0x10,0,0)
    try: p.wait(10); return round(time.perf_counter()-t,2)
    except subprocess.TimeoutExpired: p.kill(); return None
def wait(f,limit=12):
    t=time.perf_counter()
    while time.perf_counter()-t<limit:
        r=f()
        if r: return r
        time.sleep(.01)
def engines(pid):
    q=f"(Get-Counter '\\GPU Engine(pid_{pid}_*)\\Utilization Percentage' -SampleInterval 4 -ErrorAction SilentlyContinue).CounterSamples | %{{ \"$($_.InstanceName)|$($_.CookedValue)\" }}"
    r={}
    for l in subprocess.run(['powershell','-NoProfile','-Command',q],capture_output=True,text=True,creationflags=0x08000000).stdout.splitlines():
        if '|' in l: k,v=l.rsplit('|',1); k=k.split('engtype_')[-1]; r[k]=round(r.get(k,0)+float(v.replace(',','.')),1)
    return {k:v for k,v in r.items() if v>=.1}
import re
def cpu_times():
    a=[ctypes.c_ulonglong() for _ in range(3)]; ctypes.windll.kernel32.GetSystemTimes(*map(ctypes.byref,a)); return [x.value for x in a]
def load(a):
    d=[y-x for x,y in zip(a,cpu_times())]; return 100*(1-d[0]/(d[1]+d[2]))
class LI(ctypes.Structure): _fields_=[('s',w.UINT),('t',w.DWORD)]
def untouched():
    l=LI(8,0); u.GetLastInputInfo(ctypes.byref(l)); return ((ctypes.windll.kernel32.GetTickCount()-l.t)&0xffffffff)/1000
def meeting():
    hit=[]
    def f(h,_):
        if u.IsWindowVisible(w.HWND(h)):
            t=ctypes.create_unicode_buffer(300); u.GetWindowTextW(w.HWND(h),t,300)
            if re.search(r'\bMeet\b|Zoom Meeting|Zoom Workplace|Microsoft Teams|is sharing|sharing your screen|Picture.in.picture',t.value,re.I): hit.append(1)
        return True
    u.EnumWindows(CB(f),0); return bool(hit)
def ready(need=60):
    told=0
    while True:
        a=cpu_times(); time.sleep(5); l=load(a)
        if l<15 and untouched()>need and not meeting():
            a=cpu_times(); time.sleep(10)
            if load(a)<15: return
        if time.time()-told>600: print(time.strftime('%H:%M:%S'),'waiting: load',round(l),'untouched',round(untouched()),'meeting',meeting(),flush=True); told=time.time()
def measure(app,media,n,warm,span,limit=12):
    begin=time.perf_counter(); sys0=cpu_times(); p,t=start(app,media,n); h=wait(lambda:window(p.pid)); shown=time.perf_counter()-t; place(h)
    seen=None
    if media: seen=wait(lambda:(place(window(p.pid) or h),picture(window(p.pid) or h)>.25)[1],limit) and time.perf_counter()-t
    r={'app':app,'media':media.name if media else None,'window_s':round(shown,3),'picture_s':seen and round(seen,3)}
    if span:
        time.sleep(warm); h=window(p.pid); place(h); s=b.Sampler(p.pid); rows=[(time.perf_counter(),s.sample())]
        for _ in range(span): time.sleep(1); rows.append((time.perf_counter(),s.sample()))
        x=[q for _,q in rows]; r.update(working_set_mib=round(statistics.median(q['working_set'] for q in x)/b.MIB),private_mib=round(statistics.median(q['private'] for q in x)/b.MIB),
          cpu_pct_total=round(100*(x[-1]['cpu_seconds']-x[0]['cpu_seconds'])/(rows[-1][0]-rows[0][0])/20,3)); s.close()
        if media: r['gpu_engines_pct']=engines(p.pid); g=b.gpu_memory(p.pid); r['gpu_mem_mib']={k:round(v/b.MIB) for k,v in g.items()} if g else None; r['picture_at_end']=round(picture(window(p.pid)),2)
    r['others_cpu_pct']=round(load(sys0),1); r['close_s']=close(p); r['valid']=untouched()>time.perf_counter()-begin and not meeting() and r['others_cpu_pct']<20 and r['close_s'] is not None and (not media or (seen is not None and r.get('picture_at_end',1)>.25)); print(json.dumps(r),flush=True); rows_all.append(r); time.sleep(1)
rows_all=[]; n=0
def go(*a):
    global n
    for _ in range(4):
        n+=1; measure(a[0],a[1],n,*a[2:])
        if rows_all[-1]['valid'] or quick: return
        print('repeat',flush=True); ready()
P=('velour','vlc')
if not quick: ready(); print(time.strftime('%H:%M:%S'),'start',flush=True)
if quick:
    for a in P+P: go(a,F,1,3)
else:
    for i in range(5): go('velour',F,0,0)     # very first start: new data folder each time
    KEEP=True
    for i in range(11):
        for a in (P if i%2 else P[::-1]): go(a,F,0,0)     # first pair is a warm-up, dropped from the summary
    KEEP=False
    for i in range(3):
        for a in (P if i%2 else P[::-1]): go(a,None,20,30); go(a,F,20,45)
    for i in range(3):
        for a in (P if i%2 else P[::-1]): go(a,K,12,25)
(out/'rows.json').write_text(json.dumps(rows_all,indent=1)); print('DONE',out)
