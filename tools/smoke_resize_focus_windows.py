"""Live Windows resize regression. Run only under non-active QA desktop harness.
Uses only synthetic workspace, app driver and known test HWND. No screenshots or OS input.
Usage: private-dock-desktop.py tools/smoke_resize_focus_windows.py BIN_DIR REPORT_JSON
"""
from pathlib import Path
import ctypes as C
import hashlib,json,os,queue,subprocess,sys,tempfile,threading
from ctypes import wintypes as W
from smoke_reader_zoom import prepare_reader
U=C.WinDLL("user32",use_last_error=True)
K=C.WinDLL("kernel32")
U.GetThreadDesktop.argtypes=[W.DWORD]; U.GetThreadDesktop.restype=W.HANDLE
U.GetUserObjectInformationW.argtypes=[W.HANDLE,C.c_int,W.LPVOID,W.DWORD,C.POINTER(W.DWORD)]
CB=C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
U.EnumWindows.argtypes=[CB,W.LPARAM]
U.GetWindowThreadProcessId.argtypes=[W.HWND,C.POINTER(W.DWORD)]
U.GetClientRect.argtypes=[W.HWND,C.POINTER(W.RECT)]
U.IsWindowVisible.argtypes=[W.HWND]
U.OpenInputDesktop.argtypes=[W.DWORD,W.BOOL,W.DWORD]; U.OpenInputDesktop.restype=W.HANDLE
U.CloseDesktop.argtypes=[W.HANDLE]
try: U.SetProcessDpiAwarenessContext(C.c_void_p(-4))
except AttributeError:pass
def name_of_desktop(h):
    buf=C.create_unicode_buffer(256);n=W.DWORD()
    assert U.GetUserObjectInformationW(h,2,buf,C.sizeof(buf),C.byref(n))
    return buf.value
def desktop_name(tid):
    return name_of_desktop(U.GetThreadDesktop(tid))
def client(hwnd):
    rect=W.RECT();assert U.GetClientRect(hwnd,C.byref(rect))
    return rect.right-rect.left,rect.bottom-rect.top
def own_window(pid):
    windows=[]
    @CB
    def visit(hwnd,_):
        owner=W.DWORD();U.GetWindowThreadProcessId(hwnd,C.byref(owner))
        if owner.value==pid and U.IsWindowVisible(hwnd):
            w,h=client(hwnd)
            if w>200 and h>200:windows.append((w*h,hwnd))
        return True
    U.EnumWindows(visit,0)
    assert windows,"No own application window"
    return max(windows)[1]
class Driver:
    def __init__(self,exe,env,root):
        self.exe,self.env,self.root=exe,env,root
        self.out=queue.Queue()
    def __enter__(self):
        self.err=(self.root/"stderr.log").open("wb")
        self.p=subprocess.Popen([str(self.exe)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,
                                stderr=self.err,cwd=self.exe.parent,env=self.env)
        def reader():
            for line in self.p.stdout:
                if line.startswith(b'{'):
                    try:self.out.put(json.loads(line))
                    except (UnicodeError,ValueError):pass
            self.out.put(None)
        threading.Thread(target=reader,daemon=True).start()
        self.deadline=threading.Timer(150,lambda:self.p.kill() if self.p.poll() is None else None)
        self.deadline.daemon=True;self.deadline.start()
        return self
    def cmd(self,line):
        self.p.stdin.write((line+"\n").encode("utf8"));self.p.stdin.flush()
        r=self.out.get(timeout=18)
        assert r and r.get("ok"),f"{line}: {r}"
        return r
    def __exit__(self,*_):
        try:
            if self.p.poll() is None:
                try:self.cmd("quit")
                except (AssertionError,TimeoutError,queue.Empty,OSError):pass
                try:self.p.wait(timeout=5)
                except subprocess.TimeoutExpired:self.p.kill();self.p.wait()
        finally:
            self.deadline.cancel();self.err.close();self.p.stdin.close();self.p.stdout.close()

def inside(x,w,h):
    b=x["bounds"]
    return x["visible"] and b["x"]>=0 and b["y"]>=0 and b["x"]+b["width"]<=w+1 and b["y"]+b["height"]<=h+1
def run(binaries,out):
    qa=desktop_name(K.GetCurrentThreadId())
    assert qa==os.environ["LAWKB_QA_DESKTOP"]
    active=U.OpenInputDesktop(0,False,1)
    assert active,"Cannot check the active desktop"
    try:assert name_of_desktop(active)!=qa,"Test must not run on active desktop"
    finally:U.CloseDesktop(active)
    rows=[];fail=[];step="";error=None
    try:
        with tempfile.TemporaryDirectory(prefix="lawkb-resize-") as name:
            root=Path(name);exe,env,mod,query,setup=prepare_reader(binaries,root)
            env["GPUI_KIT_DRIVER_SIZE"]="1440x920"
            with Driver(exe,env,root) as d:
                d.cmd("wait 600")
                hwnd=own_window(d.p.pid); pid=W.DWORD(); tid=U.GetWindowThreadProcessId(hwnd,C.byref(pid))
                assert pid.value==d.p.pid and desktop_name(tid)==os.environ["LAWKB_QA_DESKTOP"]
                def cmd(s):return d.cmd(s)
                def find(sel):return cmd("find "+json.dumps(sel,ensure_ascii=False))["elements"]
                def get(sel):
                    x=find(sel);assert len(x)==1,(sel,x);return x[0]
                def check(name,ok,obs):
                    nonlocal step
                    step=name
                    rows.append(dict(step=name,ok=bool(ok),observed=obs))
                    if not ok: fail.append(name)
                def check_query(label,expect,focus=True):
                    e=get("label:\u8f93\u5165\u6cd5\u5f8b\u95ee\u9898");s=get("id:search");w,h=client(hwnd)
                    check(label,e["value"]==expect and (not focus or e["focused"]) and inside(e,w,h) and inside(s,w,h),dict(input=e,send=s))
                def resize(w,h):
                    cmd(f"resize {w} {h}");cmd("wait 450")
                    now=client(hwnd); check(f"native-size-{w}x{h}",now==(w,h),now)
                def form(s):cmd("type "+json.dumps(s,ensure_ascii=False))
                for s in setup.strip().splitlines():cmd(s)
                cmd("click "+json.dumps("label:\u8fd4\u56de\u5bf9\u8bdd",ensure_ascii=False))
                cmd("wait 200")
                cmd("click "+json.dumps("label:\u8f93\u5165\u6cd5\u5f8b\u95ee\u9898",ensure_ascii=False))
                draft="\u4fdd\u7559\u8349\u7a3f\u548c\u9009\u533a\u3002"*140
                form(draft);cmd(f"key {mod}-a")
                check_query("wide draft selected",draft)
                resize(780,860);check_query("narrow retains composer",draft)
                resize(760,520);check_query("short narrow retains composer",draft)
                resize(1440,920);check_query("wide again retains composer",draft)
                form("selection-probe");check_query("selection replacement after resize","selection-probe")
                # Focus the docked sidebar search and cross into its hidden narrow mode.
                cmd(f"key {mod}-a");form(query)
                cmd("key enter");cmd("wait 2200")
                # Inspect a rail search field from the real sidebar.

                rail=find("id:find-chat")
                assert len(rail)==1, rail
                target="id:find-chat"
                cmd("click "+json.dumps(target,ensure_ascii=False));form("resize-probe")
                a=get(target);check("rail search focused",a["focused"] and a["value"]=="resize-probe",a)
                resize(780,860)
                qv=get("label:\u8f93\u5165\u6cd5\u5f8b\u95ee\u9898")
                railrow=find(target)
                check("dock hidden focus fallback",qv["focused"] or any(z["visible"] and z["focused"] for z in railrow),dict(composer=qv,rail=railrow))
                # Recover to known layout; ensure query untouched and rail query retained.
                resize(1440,920);a=get(target);check("dock search survives resize",a["value"]=="resize-probe",a)
                cmd("click "+json.dumps(target,ensure_ascii=False));cmd(f"key {mod}-a");cmd("key backspace")
                # Explicitly collapsed wide preference must survive a temporary narrow overlay.
                cmd("click id:rail-toggle");cmd("wait 250")
                resize(780,860)
                cmd("click id:show-chat-rail");cmd("wait 250")
                form("narrow-sidebar-draft")
                a=get(target);check("narrow drawer search",a["focused"] and a["value"]=="narrow-sidebar-draft",a)
                resize(1440,920)
                qv=get("label:\u8f93\u5165\u6cd5\u5f8b\u95ee\u9898")
                check("wide collapsed preference and fallback",not find(target) and qv["focused"],qv)
                cmd("click id:show-chat-rail");cmd("wait 300")
                a=get(target);check("reopened rail preserves filter",a["value"]=="narrow-sidebar-draft" and a["focused"],a)
                cmd(f"key {mod}-a");cmd("key backspace")
                cmd("click "+json.dumps("label:\u539f\u6587 1",ensure_ascii=False));cmd("wait 650")
                cmd("click "+json.dumps("label:\u8f93\u5165\u6cd5\u5f8b\u95ee\u9898",ensure_ascii=False))
                resize(780,860)
                qv=get("label:\u8f93\u5165\u6cd5\u5f8b\u95ee\u9898")
                check("reader drawer excludes background focus",not qv["focused"],qv)
                # Reader scroll group need not appear as a selectable driver entry.
                # Escape without an intervening focus command proves reader-scope focus.
                # Escape closes the drawer, then reopen at wide size.
                cmd("key escape");cmd("wait 400")
                citer=get("label:\u539f\u6587 1")
                check("narrow reader keyboard escape",citer["focused"],citer)
                resize(1440,920);cmd("click "+json.dumps("label:\u539f\u6587 1",ensure_ascii=False));cmd("wait 650")
                readbtn=get("id:open-note-editor")
                if not inside(readbtn,*client(hwnd)):
                    for _ in range(3):cmd("scroll 1240 430 0 -1300");cmd("wait 100")
                cmd("click id:open-note-editor");cmd("wait 200");note="note-resize-probe"
                cmd("click id:note-input");form(note)
                dnote=get("id:note-input");check("wide note focused",dnote["focused"] and dnote["value"]==note,dnote)
                cmd(f"key {mod}-a")
                resize(780,860)
                n=get("id:note-input")
                check("overlay note retains focus and editor",n["value"]==note and n["focused"] and inside(n,*client(hwnd)),n)
                resize(1440,920);n=get("id:note-input")
                check("docked note retains focus",n["value"]==note and n["focused"] and inside(n,*client(hwnd)),n)
                form("note-selection");n=get("id:note-input")
                check("note selection replacement",n["value"]=="note-selection",n)
                cmd("key tab");save=get("id:create-note")
                check("docked note save remains keyboard reachable",save["focused"],save)
                cmd("key tab");outside=[]
                for selector in ("id:rail-toggle","id:show-chat-rail","id:find-chat","id:search","label:新建会话","label:设置","label:输入法律问题","label:法条原文"):
                    outside.extend(find(selector))
                check("docked reader releases modal trap",any(x["focused"] for x in outside),outside)
                cmd("click id:note-input");cmd("key escape");cmd("wait 400")
                citer=get("label:\u539f\u6587 1")
                check("reader close restores citation focus",citer["focused"],citer)
                # Settings resize while search holds a selection.
                cmd(f"key {mod}-,");cmd("wait 300")
                cmd(f"key {mod}-f");form("\u4e2d\u6587\u5339\u914d");cmd(f"key {mod}-a")
                resize(780,860)
                s=get("id:settings-search");check("settings compact search focus",s["focused"] and s["value"]=="\u4e2d\u6587\u5339\u914d" and inside(s,*client(hwnd)),s)
                resize(760,520)
                s=get("id:settings-search");check("short settings search focus",s["focused"] and s["value"]=="\u4e2d\u6587\u5339\u914d" and inside(s,*client(hwnd)),s)
                resize(1440,920)
                form("\u5de5\u4f5c\u533a")
                s=get("id:settings-search");check("settings restored selection",s["focused"] and s["value"]=="\u5de5\u4f5c\u533a",s)
                cmd(f"key {mod}-a");cmd("key backspace")
                cmd("click "+json.dumps("label:\u754c\u9762\u4e0e\u65e0\u969c\u788d",ensure_ascii=False))
                cmd("wait 200")
                cmd("click id:zoom-select");cmd("click label:200%");cmd("wait 300")
                cmd(f"key {mod}-s");cmd("wait 300")
                cmd("click "+json.dumps("label:\u8fd4\u56de\u5bf9\u8bdd",ensure_ascii=False));cmd("wait 250")
                cmd("click "+json.dumps("label:\u8f93\u5165\u6cd5\u5f8b\u95ee\u9898",ensure_ascii=False))
                cmd(f"key {mod}-a");form("zoom-resize-draft");cmd(f"key {mod}-a")
                check_query("200% initial draft","zoom-resize-draft")
                resize(780,860);check_query("200% narrow composer","zoom-resize-draft")
                resize(760,520);check_query("200% shortest composer","zoom-resize-draft")
                cmd("key tab");send=get("id:search");check("200% keyboard reaches send",send["focused"] and inside(send,*client(hwnd)),send)
                cmd("key shift-tab");check_query("200% keyboard returns to input","zoom-resize-draft")
                resize(1440,920);check_query("200% wide composer","zoom-resize-draft")
                form("zoom-selection-probe")
                check_query("200% selected draft survives resize","zoom-selection-probe")
    except Exception:
        import traceback
        error=traceback.format_exc();raise
    finally:
        out.write_text(json.dumps({"binary":hashlib.sha256((binaries/"lawkb-desktop.exe").read_bytes()).hexdigest(),"rows":rows,"failures":fail,"last_step":step,"exception":error},indent=2,ensure_ascii=False),encoding="utf8")
    print("FAILED",fail,flush=True)
    assert not fail, fail
if __name__=="__main__":
    run(Path(sys.argv[1]),Path(sys.argv[2]))
