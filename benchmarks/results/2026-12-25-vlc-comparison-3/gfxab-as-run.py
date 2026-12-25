"""Graphics engine use in alternating turns. args: media rounds labels... (label = folder in .build/compare with velour.exe, or vlc)"""
import os,sys; sys.path.insert(0,'.build/compare'); import awake
src=open('.build/compare/compare.py').read().split('rows_all=[]; n=0')[0].replace("Path(__file__)","Path('.build/compare/compare.py')")
args=sys.argv[1:]; sys.argv=['x']; exec(src)
if meeting(): sys.exit('meeting open')
m={'1080':F,'4k':K}[args[0]]; res={}; n=0; ks=args[2:]
for i in range(int(args[1])):
    for label in (ks if i%2 else ks[::-1]):
        n+=1
        if label=='vlc': p,_=start('vlc',m,n)
        else:
            d=out/f'g-{label}'
            if not d.exists(): d.mkdir(); (d/'settings.toml').write_text('schema_version = 1\n\n[playback]\nvolume = 0.0\n\n[history]\nresume_video = false\n')
            p=subprocess.Popen([str(R/f'.build/compare/{label}/velour.exe'),'--runtime-dir',str(R/'runtime/mpv'),'--data-dir',str(d),str(m)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        h=wait(lambda:window(p.pid)); place(h); time.sleep(8); place(window(p.pid)); a=cpu_times(); e=[engines(p.pid) for _ in range(2)]; rest=load(a); close(p)
        res.setdefault(label,[]).extend((x.get('3d'),x.get('videodecode'),round(rest,1)) for x in e)
for k,v in res.items(): print(f'{args[0]:5}{k:8} 3d {statistics.median(x[0] for x in v):.2f} {sorted(x[0] for x in v)} decode {statistics.median(x[1] for x in v):.1f} pc {max(x[2] for x in v)}',flush=True)
