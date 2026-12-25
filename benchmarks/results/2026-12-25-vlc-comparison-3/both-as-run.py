"""settings...: jumps on the screen and memory after them, in one session each."""
import subprocess,sys,os
T='C:/My_Folder/Projects/MediaPlayer/target/release/velour.exe'
src=open('.build/compare/eye.py',encoding='utf-8').read().replace("print(app,med","s=b.Sampler(p.pid); time.sleep(4); mem=s.sample()['working_set']>>20; s.close(); print('memory',mem,'untouched',round(untouched()),app,med").replace("time.sleep(3)\nme","time.sleep(3)\nme",1)
open('.build/compare/eye2.py','w',encoding='utf-8').write(src)
med=sys.argv[1]
for z in sys.argv[2:]:
    e=dict(os.environ); e.pop('VTHROTTLE',None)
    if z not in('off','vlc'): e['VTHROTTLE']=z
    print(f'{z:7}',subprocess.run([sys.executable,'.build/compare/eye2.py','vlc' if z=='vlc' else T,med,'10'],env=e,capture_output=True,text=True).stdout.strip(),flush=True)
