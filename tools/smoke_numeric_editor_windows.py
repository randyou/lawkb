"""Native numeric editor smoke, on a non-active Windows QA desktop."""
from pathlib import Path
import ctypes as C,hashlib,json,math,os,sys,tempfile
from smoke_resize_focus_windows import Driver,U,K,desktop_name,name_of_desktop,own_window,client,inside
from smoke_desktop_navigation import stage
from ctypes import wintypes as W
def run(binaries,out):
    qa=desktop_name(K.GetCurrentThreadId()); assert qa==os.environ["LAWKB_QA_DESKTOP"]
    active=U.OpenInputDesktop(0,False,1);assert active
    try:assert name_of_desktop(active)!=qa
    finally:U.CloseDesktop(active)
    rows=[];error=None
    try:
        with tempfile.TemporaryDirectory(prefix="lawkb-numeric-") as name:
            root=Path(name);prefs=root/"preferences";prefs.mkdir();exe=stage(binaries,root/"desktop","desktop")
            env={k:v for k,v in os.environ.items() if not k.upper().startswith(("LAWKB_","GPUI_KIT_DRIVER","ORT_"))}
            env.update(PATH=os.path.join(os.environ["SystemRoot"],"System32"),
                       LAWKB_DRIVER_CONFIG_DIR=str(prefs),LAWKB_DESKTOP_INSTANCE_LOCK=str(root/"lock"),
                       LAWKB_DESKTOP_STARTUP_LOG=str(root/"start.log"),GPUI_KIT_DRIVER="stdin",
                       GPUI_KIT_DRIVER_SIZE="1440x920",HF_HUB_OFFLINE="1",TRANSFORMERS_OFFLINE="1")
            tuning=prefs/"tuning.user.json"
            with Driver(exe,env,root) as d:
                d.cmd("wait 600");hwnd=own_window(d.p.pid);pid=W.DWORD();tid=U.GetWindowThreadProcessId(hwnd,C.byref(pid))
                assert pid.value==d.p.pid and desktop_name(tid)==qa
                def cmd(s):return d.cmd(s)
                def get(sel):
                    a=cmd("find "+json.dumps(sel,ensure_ascii=False))["elements"]
                    assert len(a)==1,(sel,a)
                    return a[0]
                def check(n,ok,obs):
                    rows.append(dict(step=n,ok=bool(ok),observed=obs))
                def choose(s):
                    cmd("key ctrl-f");cmd("type "+s);cmd("wait 240")
                ident="id:tuning-search-result_limit"
                def edit(s):
                    cmd("click "+ident);cmd("key ctrl-a")
                    if s:cmd("type "+json.dumps(s,ensure_ascii=False))
                    else:cmd("key backspace")
                    cmd("wait 180")
                def state():
                    e=get(ident)
                    sliders=[x for x in cmd("find role:slider")["elements"] if x["label"]==e["label"]]
                    assert len(sliders)==1,(e,sliders)
                    return {"input":e,"slider":sliders[0]}
                def equal(n,a):return math.isclose(float(a),n,rel_tol=0,abs_tol=2e-6)
                def assert_both(label,n):
                    a=state();check(label,equal(n,a["input"]["value"]),a)
                cmd("click "+json.dumps("label:\u8bbe\u7f6e",ensure_ascii=False));cmd("wait 220")
                choose("result_limit")
                edit("17");assert_both("typed integer draft",17)
                cmd("key shift-tab");a=state();check("keyboard reaches integer slider",a["slider"]["focused"] and inside(a["slider"],*client(hwnd)),a)
                cmd("key right");assert_both("integer right step from typed value",18)
                cmd("key left");assert_both("integer left step",17)
                cmd("key end");assert_both("integer keyboard max",100)
                cmd("key right");assert_both("integer max clamps",100)
                cmd("key home");assert_both("integer keyboard min",1)
                cmd("key left");assert_both("integer min clamps",1)
                slider=state()["slider"];bounds=slider["bounds"]
                cmd(f"click {int(bounds['x']+bounds['width']/2)} {int(bounds['y']+bounds['height']/2)}")
                cmd("wait 180");a=state()
                check("slider pointer updates integer draft",50<=int(a["input"]["value"])<=51,a)
                edit("12");assert_both("integer exact restore",12)
                cmd("key ctrl-s");cmd("wait 250")
                saved=json.loads(tuning.read_bytes())
                check("integer save",saved["overrides"]=={"/search/result_limit":12},saved)
                for invalid in ["6.5","101","0","", "nan","1e1"]:
                    # Re-establish last valid slider independently, then simulate the complete draft.
                    edit("12");edit(invalid)
                    a=state();check("invalid integer draft "+repr(invalid),a["input"]["value"]==invalid,a)
                    cmd("key ctrl-s");cmd("wait 250");a=state()
                    check("invalid integer save "+repr(invalid),json.loads(tuning.read_bytes())==saved and a["input"]["value"]==invalid and a["input"]["focused"] and inside(a["input"],*client(hwnd)),a)
                    cmd("key shift-tab");a=state()
                    check("invalid integer slider focus "+repr(invalid),a["slider"]["focused"],a)
                    cmd("key right");assert_both("invalid integer retained previous thumb "+repr(invalid),13)
                edit("12");cmd("key ctrl-s");cmd("wait 200")
                choose("semantic_only_margin")
                ident="id:tuning-evidence-dense-semantic_only_margin"
                edit("0.031234");a=state();check("decimal precise text remains exact",a["input"]["value"]=="0.031234",a)
                cmd("key ctrl-s");cmd("wait 250")
                decsaved=json.loads(tuning.read_bytes())
                check("decimal exact save",decsaved["overrides"].get("/evidence/dense/semantic_only_margin")==0.031234,decsaved)
                cmd("key shift-tab");a=state();check("keyboard reaches decimal slider",a["slider"]["focused"],a)
                # Stepping rounds to the nearest configured 0.001 interval.
                cmd("key right");assert_both("decimal step snaps from precise value",.032)
                cmd("key end");assert_both("decimal keyboard max",.5)
                cmd("key home");assert_both("decimal keyboard min",0.)
                edit("0.031234");edit("0.50000001");a=state()
                check("decimal out of range draft retained",a["input"]["value"]=="0.50000001",a)
                cmd("key ctrl-s");cmd("wait 250");a=state()
                check("decimal invalid saved draft remains",json.loads(tuning.read_bytes())==decsaved and a["input"]["value"]=="0.50000001" and a["input"]["focused"] and inside(a["input"],*client(hwnd)),a)
                cmd("key shift-tab");a=state();check("invalid decimal slider focus",a["slider"]["focused"],a)
                cmd("key left");assert_both("out-of-range decimal retained previous thumb",.030)
                edit("0.031234");cmd("key ctrl-s");cmd("wait 200")
            with Driver(exe,env,root) as d:
                d.cmd("wait 600");hwnd=own_window(d.p.pid);pid=W.DWORD();tid=U.GetWindowThreadProcessId(hwnd,C.byref(pid))
                assert pid.value==d.p.pid and desktop_name(tid)==qa
                cmd("click "+json.dumps("label:\u8bbe\u7f6e",ensure_ascii=False));cmd("wait 220")
                choose("result_limit");ident="id:tuning-search-result_limit";assert_both("integer persists after restart",12)
                choose("semantic_only_margin");ident="id:tuning-evidence-dense-semantic_only_margin";a=state()
                check("decimal precision persists after restart",a["input"]["value"]=="0.031234",a)
                cmd("click "+ident);cmd("key shift-tab")
                cmd("key right");assert_both("restored decimal thumb steps from exact saved value",.032)
        assert all(x["ok"] for x in rows),[x["step"] for x in rows if not x["ok"]]
    except Exception:
        import traceback
        error=traceback.format_exc();raise
    finally:
        out.write_text(json.dumps(dict(binary=hashlib.sha256((binaries/"lawkb-desktop.exe").read_bytes()).hexdigest(),rows=rows,exception=error),indent=2,ensure_ascii=False),encoding="utf8")
if __name__=="__main__":run(Path(sys.argv[1]),Path(sys.argv[2]))
