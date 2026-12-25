"""args: media rounds seconds. Alternating order; closing time and memory after some seconds of playback."""
import os,sys; sys.path.insert(0,'.build/compare'); import awake
src=open('.build/compare/compare.py',encoding='utf-8').read().split('rows_all=[]; n=0')[0].replace("Path(__file__)","Path('.build/compare/compare.py')")
args=sys.argv[1:]; sys.argv=['x']; exec(src)
if meeting(): sys.exit('meeting open')
KEEP=True; m={'1080':F,'4k':K}[args[0]]; res={'velour':[],'vlc':[]}
for i in range(int(args[1])):
    for a in (('velour','vlc') if i%2 else ('vlc','velour')):
        b0=time.perf_counter(); p,t=start(a,m,i); h=wait(lambda:window(p.pid)); place(h); time.sleep(float(args[2])-2); s=b.Sampler(p.pid); x=[]
        for _ in range(4): x.append(s.sample()['working_set']/b.MIB); time.sleep(.5)
        s.close(); H=window(p.pid); t=time.perf_counter(); u.PostMessageW(w.HWND(H),0x10,0,0); p.wait(10); c=time.perf_counter()-t
        res[a].append((round(c,3),round(statistics.median(x)),untouched()>time.perf_counter()-b0)); time.sleep(.5)
for a,v in res.items():
    ok=[x for x in v if x[2]]; print(args[0],a,len(ok),'of',len(v),'close',round(statistics.median(x[0] for x in ok),3),sorted(x[0] for x in ok),'MiB',statistics.median(x[1] for x in ok),sorted(x[1] for x in ok))
