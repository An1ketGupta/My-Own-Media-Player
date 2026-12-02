"""Native M2 UI captures/input-path checks. Uses only stdlib; outputs app-owned pixels.

Raw egui events are injected only by --verify-interface. This does not certify OS focus,
physical keyboard layouts, screen readers, or cross-monitor DPI transitions.
"""
import argparse
import ctypes
from ctypes import wintypes
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import threading
import time
import uuid
import zlib

ROOT = Path(__file__).resolve().parent.parent

def sha256(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()

def png(path, width, height, rgba):
    assert len(rgba) == width * height * 4
    def chunk(tag, data):
        return struct.pack('!I',len(data))+tag+data+struct.pack('!I',zlib.crc32(tag+data)&0xffffffff)
    rows=b''.join(b'\0'+rgba[y*width*4:(y+1)*width*4] for y in range(height))
    path.write_bytes(b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('!2I5B',width,height,8,6,0,0,0))+chunk(b'IDAT',zlib.compress(rows))+chunk(b'IEND',b''))

def picker_driver(pid, path, results):
    """Interact only with native dialogs owned by this test process; no shell/clipboard."""
    user=ctypes.WinDLL('user32',use_last_error=True)
    callback=ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HWND,wintypes.LPARAM)
    user.GetDlgItem.argtypes=[wintypes.HWND,ctypes.c_int]; user.GetDlgItem.restype=wintypes.HWND
    user.SetDlgItemTextW.argtypes=[wintypes.HWND,ctypes.c_int,wintypes.LPCWSTR]
    user.SetWindowTextW.argtypes=[wintypes.HWND,wintypes.LPCWSTR]
    user.SendMessageW.argtypes=[wintypes.HWND,wintypes.UINT,wintypes.WPARAM,wintypes.LPARAM]; user.SendMessageW.restype=wintypes.LPARAM
    user.PostMessageW.argtypes=[wintypes.HWND,wintypes.UINT,wintypes.WPARAM,wintypes.LPARAM]
    user.GetWindowThreadProcessId.argtypes=[wintypes.HWND,ctypes.POINTER(wintypes.DWORD)]
    user.GetClassNameW.argtypes=[wintypes.HWND,wintypes.LPWSTR,ctypes.c_int]
    def find():
        found=[]
        @callback
        def visit(hwnd, _):
            process=wintypes.DWORD(); user.GetWindowThreadProcessId(hwnd,ctypes.byref(process))
            name=ctypes.create_unicode_buffer(128); user.GetClassNameW(hwnd,name,128)
            if process.value==pid and name.value=='#32770' and user.GetDlgItem(hwnd,1148): found.append(hwnd)
            return True
        user.EnumWindows(visit,0)
        return found[0] if found else None
    for action in ('select','cancel'):
        deadline=time.monotonic()+22
        hwnd=None
        while time.monotonic()<deadline:
            hwnd=find()
            if hwnd: break
            time.sleep(.05)
        if not hwnd: results.append({'action':action,'status':'dialog_not_found'}); return
        # Restricted desktop sessions can expose an inaccessible Shell location before the
        # file picker. Acknowledge only this test process's explicit location-error dialog.
        time.sleep(.5)
        notices=[]
        @callback
        def acknowledge(window, _):
            process=wintypes.DWORD(); user.GetWindowThreadProcessId(window,ctypes.byref(process))
            title=ctypes.create_unicode_buffer(128); user.GetWindowTextW(window,title,128)
            if process.value==pid and title.value=='Location is not available':
                notices.append(title.value)
                @callback
                def close_notice(child, _):
                    label=ctypes.create_unicode_buffer(32); user.GetClassNameW(child,label,32)
                    if label.value=='Button': user.SendMessageW(child,0xf5,0,0)
                    return True
                user.EnumChildWindows(window,close_notice,0)
            return True
        user.EnumWindows(acknowledge,0)
        if notices: time.sleep(.3)
        if action=='select':
            combo=user.GetDlgItem(hwnd,1148)
            assert combo, 'Filename control missing'
            edits=[]
            @callback
            def visit_edit(child, _):
                name=ctypes.create_unicode_buffer(128); user.GetClassNameW(child,name,128)
                if name.value=='Edit': edits.append(child)
                return True
            user.EnumChildWindows(combo,visit_edit,0)
            assert edits, 'Filename edit missing'
            assert user.SetWindowTextW(edits[0],''), 'Could not clear filename'
            units=str(path).encode('utf-16-le')
            for offset in range(0,len(units),2): user.SendMessageW(edits[0],0x102,int.from_bytes(units[offset:offset+2],'little'),0)
            user.SendMessageW(hwnd,0x111,(5<<16)|1148,combo)
            time.sleep(.2)
            user.SendMessageW(user.GetDlgItem(hwnd,1),0xf5,0,0)  # BM_CLICK / Open
        else: user.PostMessageW(hwnd,0x111,2,0)  # IDCANCEL
        deadline=time.monotonic()+5
        while find() and time.monotonic()<deadline: time.sleep(.05)
        results.append({'action':action,'status':'closed' if not find() else 'still_open','environment_notices':notices})
        if find(): return


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--fixtures',type=Path,required=True)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/media-player.exe')
    parser.add_argument('--output-dir',type=Path)
    args=parser.parse_args()
    assert os.name=='nt','Windows native verification required'
    output=(args.output_dir or ROOT/'.build'/('m2-'+uuid.uuid4().hex)).resolve()
    assert output.is_relative_to(ROOT/'.build'),'Outputs must be inside .build'
    output.mkdir(parents=True,exist_ok=False)
    binary=args.binary.resolve(); fixtures=args.fixtures.resolve()
    video=fixtures/'video test.mp4'; audio=fixtures/'audio test.wav'; bad=fixtures/'invalid media.bin'
    assert all(p.is_file() for p in (binary,video,audio,bad)),'Build/fixtures missing'
    summary={'binary_sha256':sha256(binary),'fixtures':{p.name:sha256(p) for p in (video,audio,bad)},'sessions':{},'status':'incomplete',
             'limits':'Raw egui key events, app framebuffer captures and egui zoom factors. Actual Windows input/focus, screen reader and monitor DPI checks remain manual.'}
    def run(name, steps, picker=False):
        session=output/name
        script=output/(name+'-script.json')
        script.write_text(json.dumps({'output':str(session),'steps':[dict(at=t,action=action,**values) for t,action,values in steps]},indent=2),encoding='utf-8')
        stderr=(output/(name+'.stderr')).open('w',encoding='utf-8')
        process=subprocess.Popen([str(binary),'--runtime-dir',str(ROOT/'runtime/mpv'),'--verify-interface',str(script)],stdout=subprocess.DEVNULL,stderr=stderr,creationflags=subprocess.CREATE_NO_WINDOW)
        result=[]; driver=None
        if picker:
            driver=threading.Thread(target=picker_driver,args=(process.pid,video,result),daemon=True); driver.start()
        try:
            assert process.wait(timeout=steps[-1][0]+20)==0,'App process failed'
        finally:
            if process.poll() is None:
                # Verification timeout remains a failure; close this process's own main window.
                process.terminate()
            stderr.close()
        if driver: driver.join(timeout=2)
        report=json.loads((session/'report.json').read_text(encoding='utf-8'))
        assert report['completed_steps']==report['expected_steps'],'Probe did not finish'
        for c in report['captures']:
            png(session/(c['name']+'.png'),c['width'],c['height'],(session/(c['name']+'.rgba')).read_bytes())
        assert len(report['captures'])==sum(a=='capture' for _,a,_ in steps),'Capture missing'
        records={r['name']:r for r in report['records']}
        summary['sessions'][name]={'records':report['records'],'captures':report['captures'],'picker':result}
        if picker: assert [(r['action'],r['status']) for r in result]==[('select','closed'),('cancel','closed')], result
        return records
    def s(t,action,**values): return (t,action,values)
    def key(t,value,**modifiers): return s(t,'key',key=value,**modifiers)
    try:
        r=run('interface',[
            s(4,'capture',name='empty'),s(5,'record',name='idle-start'),s(8,'record',name='idle-end'),s(8.2,'open',path=str(video)),
            s(13,'record',name='playing'),s(13.1,'capture',name='playing'),key(13.3,'Space'),s(14,'record',name='paused'),s(14.1,'capture',name='paused'),
            key(14.3,'Right'),s(15,'record',name='seek'),key(15.3,'Left',shift=True),s(16,'record',name='shift-seek'),
            key(16.2,'Up'),key(16.6,'M'),s(17,'speed',value=1.5),s(17.5,'record',name='transport'),
            key(18,'F'),s(19,'capture',name='fullscreen'),s(19.2,'record',name='fullscreen'),key(20,'Escape'),s(20.5,'record',name='windowed'),
            key(21,'Comma',ctrl=True),s(22,'capture',name='settings'),key(22.2,'M'),key(22.4,'F'),key(22.6,'Space'),s(23,'record',name='panel-shortcuts'),key(23.2,'Escape'),s(23.5,'record',name='panel-closed'),
            s(24,'open',path=str(audio)),s(27,'record',name='audio'),s(27.2,'capture',name='audio'),s(28,'open',path=str(bad)),s(30,'record',name='failed'),s(30.1,'capture',name='failed'),s(30.4,'open',path=str(video)),s(33,'record',name='recovered'),s(34,'stop'),s(35,'record',name='stopped'),s(36,'close')])
        assert r['idle-end']['ui_frames']-r['idle-start']['ui_frames']<=3, 'Idle repaint loop'
        assert r['playing']['phase']=='Ready' and r['playing']['position']>.3 and not r['playing']['paused']
        assert r['paused']['paused'] and r['seek']['paused'] and abs(r['seek']['position']-r['paused']['position']-5)<.4
        assert r['shift-seek']['paused'] and r['shift-seek']['position']<.2
        assert r['transport']['volume']==75 and r['transport']['muted'] and r['transport']['speed']==1.5
        assert r['fullscreen']['fullscreen'] and not r['windowed']['fullscreen']
        assert r['panel-shortcuts']['settings_open'] and r['panel-shortcuts']['muted'] and r['panel-shortcuts']['paused'] and not r['panel-shortcuts']['fullscreen']
        assert not r['panel-closed']['settings_open']
        assert r['audio']['phase']=='Ready' and not r['audio']['video'] and r['audio']['speed']==1.5 and r['audio']['muted']
        assert r['failed']['phase']=='Failed' and r['recovered']['phase']=='Ready' and r['stopped']['phase']=='Empty'
        run('layout',[
            s(4,'open',path=str(video)),key(8,'Space'),s(8.5,'size',width=640,height=400),s(9.5,'capture',name='minimum'),
            s(10,'size',width=1280,height=800),s(11,'scale',value=1),s(12,'capture',name='scale-100'),s(13,'scale',value=1.5),s(14,'capture',name='scale-150'),s(15,'scale',value=2),s(16,'capture',name='scale-200'),s(17,'settings'),s(18,'capture',name='settings-200'),s(19,'close')])
        r=run('picker',[key(5,'O',ctrl=True),s(10,'record',name='picked'),key(11,'O',ctrl=True),s(14,'record',name='cancelled'),s(15,'close')],picker=True)
        assert r['picked']['phase']=='Ready' and r['cancelled']['phase']=='Ready'
        run('close-picker',[key(5,'O',ctrl=True),s(6,'close')])
        summary['status']='passed'
    finally:
        (output/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf-8')
        print('Evidence: '+str(output/'summary.json'),flush=True)

if __name__=='__main__': main()
