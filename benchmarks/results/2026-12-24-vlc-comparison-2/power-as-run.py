"""Chip power, taking turns, with the load of everything else on the PC. args: media rounds label:OPTS ..."""
import os,sys,random; sys.path.insert(0,'.build/compare'); import awake
src=open('.build/compare/compare.py').read().split('rows_all=[]; n=0')[0].replace("Path(__file__)","Path('.build/compare/compare.py')")
args=sys.argv[1:]; sys.argv=['x']; exec(src)
if meeting(): sys.exit('meeting open')
m={'1080':F,'4k':K}[args[0]]; res={}; n=0
def power():
    q="(Get-Counter '\\Energy Meter(*)\\Power' -SampleInterval 6).CounterSamples | %{ \"$($_.InstanceName)|$($_.CookedValue)\" }"
    r={}
    for l in subprocess.run(['powershell','-NoProfile','-Command',q],capture_output=True,text=True,creationflags=0x08000000).stdout.splitlines():
        if '|' in l: k,v=l.rsplit('|',1); r[k.split('_')[-1]]=round(float(v)/1000,2)
    return r['pkg'],r['pp0'],r['pp1']
ks=[a.split(':',1) for a in args[2:]]
for i in range(int(args[1])):
    for label,opts in (ks if i%2 else ks[::-1]):
        n+=1
        if label=='vlc': p,t=start('vlc',m,n)
        else:
            d=out/f'd-{label}'
            if not d.exists(): d.mkdir(); (d/'settings.toml').write_text('schema_version = 1\n\n[playback]\nvolume = 0.0\n\n[history]\nresume_video = false\n')
            exe=str(R/('.build/compare/now/velour.exe' if label in('now','gl') else '.build/compare/try/velour.exe'))
            p=subprocess.Popen([exe,'--data-dir',str(d),*(['--opengl'] if label=='gl' else []),str(m)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,env={**os.environ,'TRY_OPTS':opts})
        h=wait(lambda:window(p.pid)); place(h); b0=time.perf_counter(); time.sleep(10); place(window(p.pid)); s=b.Sampler(p.pid); c0=s.sample()['cpu_seconds']; a=cpu_times(); t0=time.perf_counter()
        e=power(); c1=s.sample(); dt=time.perf_counter()-t0; own=(c1['cpu_seconds']-c0)/dt/os.cpu_count()*100; rest=load(a)-own; s.close(); touched=untouched()<time.perf_counter()-b0; close(p)
        res.setdefault(label,[]).append((*e,round(own,2),round(rest,1),c1['working_set']>>20,touched))
for k,v in res.items():
    ok=[x for x in v if not x[6]]; print(f'{k:12} chip {statistics.median(x[0] for x in ok):.2f} cores {statistics.median(x[1] for x in ok):.2f} gfx {statistics.median(x[2] for x in ok):.2f} own cpu {statistics.median(x[3] for x in ok):.2f} MiB {statistics.median(x[5] for x in ok):.0f} | (chip W, rest of PC %)',[(x[0],x[4]) for x in v])
