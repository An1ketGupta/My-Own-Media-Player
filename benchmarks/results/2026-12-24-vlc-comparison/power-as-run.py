"""Short 3D-engine tries. args: media(1080|4k) then label:MODE:OPTS ..."""
import os,sys
src=open('.build/compare/compare.py').read().split('rows_all=[]; n=0')[0].replace("Path(__file__)","Path('.build/compare/compare.py')")
args=sys.argv[1:]; sys.argv=['x']; exec(src)
if meeting(): sys.exit('meeting open, not started')
def power():
    q="(Get-Counter '\\Energy Meter(*)\\Power' -SampleInterval 9).CounterSamples | %{ \"$($_.InstanceName)|$($_.CookedValue)\" }"
    r={}
    for l in subprocess.run(['powershell','-NoProfile','-Command',q],capture_output=True,text=True,creationflags=0x08000000).stdout.splitlines():
        if '|' in l: k,v=l.rsplit('|',1); r[k.split('_')[-1]]=round(float(v)/1000,2)
    return {'chip W':r.get('pkg'),'cores W':r.get('pp0'),'graphics W':r.get('pp1')}
m={'1080':F,'4k':K}[args[0]]
for i,a in enumerate(args[1:]):
    label,mode,opts=a.split(':',2)
    if label=='vlc': p,t=start('vlc',m,i)
    else:
        d=out/f'data-{i}'; d.mkdir(); (d/'settings.toml').write_text('schema_version = 1\n\n[playback]\nvolume = 0.0\n')
        log=open(out/f'{i}.log','w+'); p=subprocess.Popen([str(R/('.build/package/0.1.0-alpha.2/Velour/velour.exe' if label=='release' else '.build/compare/try/velour.exe')),'--data-dir',str(d)]+(['--software'] if 'software' in mode else [])+[str(m)],stdout=log,stderr=log,env={**os.environ,'TRY_MODE':mode,'TRY_OPTS':opts,'TRY_HWDEC':next((x[3:] for x in mode.split(',') if x.startswith('hw=')),'auto')})
    h=wait(lambda:window(p.pid)); place(h); begin=time.perf_counter(); time.sleep(6); place(window(p.pid)); s=b.Sampler(p.pid); c0=s.sample()['cpu_seconds']; t0=time.perf_counter()
    e=power(); c1=s.sample(); cpu=(c1['cpu_seconds']-c0)/(time.perf_counter()-t0)*5; s.close(); touched=untouched()<time.perf_counter()-begin; ic=[(u.IsIconic(w.HWND(x)),u.IsWindowVisible(w.HWND(x))) for x in [h]]; alive=p.poll(); c=close(p)
    note=''
    if label!='vlc': log.seek(0); L=[l.strip() for l in log if 'PAINTS' in l or '-> -' in l]; note=' | '.join(L[-1:]+[l for l in L if '->' in l])
    print(f'{label:14} {e} cpu {cpu:.2f}% ws {c1["working_set"]//2**20} close {c} touched {touched} iconic/visible {ic} exit {alive} {note}',flush=True)
