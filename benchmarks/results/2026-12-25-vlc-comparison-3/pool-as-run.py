"""args: options|media. Start, 5 s, three jumps, 3 s; memory before and after, pool size and complaints from the engine's log."""
import sys,os,re; mine=sys.argv[1:]; sys.path.insert(0,'.build/compare'); import awake
src=open('.build/compare/floor.py',encoding='utf-8').read().split("m={'1080'")[0]; sys.argv=['x','x']; exec(src.split('import awake')[1])
APPS['velour']=[str(R/'target/release/velour.exe'),'--runtime-dir',str(R/'runtime/mpv')]
def key(h,v):
    for msg,l in((0x100,1),(0x101,0xC0000001)): u.PostMessageW(w.HWND(h),msg,v,l)
for i,z in enumerate(mine):
    opt,med=z.split('|'); m={'1080':F,'4k':K}.get(med) or R/med; log=out/f'e{i}.log'
    if opt!='vlc': os.environ['VELOUR_TRY']=f"log-file={log.relative_to(R).as_posix()};msg-level=all=v;{opt}"
    p,_=start('vlc' if opt=='vlc' else 'velour',m,f'p{i}'); h=wait(lambda:window(p.pid)); place(h); time.sleep(5); s=b.Sampler(p.pid); g=lambda:s.sample()['working_set']>>20; r=[g()]
    for _ in range(3): key(h,0x27); time.sleep(.5)
    time.sleep(3); r.append(g()); s.close(); close(p); t=log.read_text(errors='replace') if log.exists() else ''
    print(f'{opt[:58]:58} {med[-14:]:14}',r,re.findall(r'fixed pool of (\d+)',t),'errors',len(re.findall(r'\]\[(?:e|f|w)\]\[(?:vd|ffmpeg|vo|libmpv|cplayer)',t)),flush=True)
