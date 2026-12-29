"""Native term-list and jurisdiction validation smoke (isolated Windows QA desktop)."""
from pathlib import Path
import hashlib,json,os,sys,tempfile
import ctypes as C
from smoke_resize_focus_windows import Driver,U,K,desktop_name,name_of_desktop,own_window,client,inside
from smoke_desktop_navigation import stage
from ctypes import wintypes as W
def run(binaries,out):
    qa=desktop_name(K.GetCurrentThreadId()); assert qa==os.environ["LAWKB_QA_DESKTOP"]
    active=U.OpenInputDesktop(0,False,1); assert active
    try: assert name_of_desktop(active)!=qa
    finally: U.CloseDesktop(active)
    rows=[];error=None
    key="/evidence/title_parsing/weak_suffixes"
    codes="/evidence/lexicons/foreign_jurisdiction_groups"
    try:
        with tempfile.TemporaryDirectory(prefix="lawkb-terms-") as name:
            root=Path(name);prefs=root/"preferences";prefs.mkdir();exe=stage(binaries,root/"desktop","desktop")
            env={k:v for k,v in os.environ.items() if not k.upper().startswith(("LAWKB_","GPUI_KIT_DRIVER","ORT_"))}
            env.update(PATH=os.path.join(os.environ["SystemRoot"],"System32"),LAWKB_DRIVER_CONFIG_DIR=str(prefs),
                       LAWKB_DESKTOP_INSTANCE_LOCK=str(root/"lock"),LAWKB_DESKTOP_STARTUP_LOG=str(root/"log.txt"),
                       GPUI_KIT_DRIVER="stdin",GPUI_KIT_DRIVER_SIZE="1440x920",HF_HUB_OFFLINE="1",TRANSFORMERS_OFFLINE="1")
            tuning=prefs/"tuning.user.json"
            with Driver(exe,env,root) as d:
                d.cmd("wait 600"); hwnd=own_window(d.p.pid); pid=W.DWORD();tid=U.GetWindowThreadProcessId(hwnd,C.byref(pid))
                assert pid.value==d.p.pid and desktop_name(tid)==qa
                def cmd(s):return d.cmd(s)
                def find(s):return cmd("find "+json.dumps(s,ensure_ascii=False))["elements"]
                def get(s):
                    x=find(s);assert len(x)==1,(s,x);return x[0]
                def check(n,ok,obs):
                    rows.append(dict(step=n,ok=bool(ok),observed=obs))
                    assert ok,n
                def click(sel):
                    # Scroll the outer settings page only when the queried control is outside viewport.
                    for _ in range(24):
                        x=get(sel); b=x["bounds"]
                        width, height = client(hwnd)
                        middle = b["y"] + b["height"] / 2
                        if inside(x,width,height) and (sel=="label:设置" or 75 < middle < height-92):
                            cmd("click "+json.dumps(sel,ensure_ascii=False));return
                        dy=round(max(-400, min(400, height / 2 - middle)))
                        cmd(f"scroll {round(width*.65)} {height//2} 0 {dy}");cmd("wait 150")
                    raise AssertionError((sel,get(sel)))
                def type_value(value): cmd("type "+json.dumps(value,ensure_ascii=False))
                def edit_raw(label,data):
                    selector = "label:" + label + " 高级 JSON"
                    click(selector)
                    cmd("wait 160")
                    editor = get(selector)
                    assert editor["focused"], (selector, editor["bounds"])
                    cmd("key ctrl-a");type_value(data);cmd("wait 200")
                    assert get(selector)["value"] == data
                def choose(s):
                    cmd("key ctrl-f");cmd("key ctrl-a");type_value(s);cmd("wait 250")
                    summaries = [x for x in find("role:label")
                                 if x["path"][-1].startswith("list-summary-")
                                 and x["value"].startswith((key if s == "weak_suffixes" else codes) + " ·")]
                    assert len(summaries) == 1, (s, summaries)
                    index = summaries[0]["path"][-1].split("-")[-1]
                    toggle = "id:toggle-json-" + index
                    raw_selector = "label:" + ("法名解析 · 弱后缀" if s == "weak_suffixes"
                                               else "词表 · 其他法域及别名") + " 高级 JSON"
                    expanded = bool(find(raw_selector))
                    assert get(toggle).get("expanded") is expanded, (s, "before", expanded)
                    if not expanded:
                        click(toggle)
                        cmd("wait 200")
                    get(raw_selector)
                    assert get(toggle).get("expanded") is True, (s, "after")
                    return index
                click("label:设置");cmd("wait 250")
                index = choose("weak_suffixes")
                label="法名解析 · 弱后缀"
                edit_raw(label,json.dumps(["合成项甲","合成项乙","合成项丙"],ensure_ascii=False))
                raw="label:"+label+" 高级 JSON"
                check("raw JSON edits",json.loads(get(raw)["value"])==["合成项甲","合成项乙","合成项丙"],get(raw))
                click("label:新增 "+label);type_value("合成项丁");cmd("key tab")
                add=get("id:add-term-"+index);check("keyboard reaches add",add["focused"] and inside(add,*client(hwnd)),add)
                cmd("key enter");cmd("wait 200")
                check("ordered addition",json.loads(get(raw)["value"])==["合成项甲","合成项乙","合成项丙","合成项丁"],get(raw))
                # Driver paths carry the indexed button identity. Disabled endpoints are asserted.
                def controls(action):
                    return [x for x in find("role:button")
                            if x["path"][-1].startswith(f"term-{index}-")
                            and x["path"][-1].endswith("-" + action)]
                ups=controls("up");downs=controls("down")
                check("four ordered rows",len(ups)==len(downs)==4,{"up":ups,"down":downs})
                def idof(row):
                    ident=row["path"][-1];assert ident.startswith("term-"),row;return "id:"+ident
                check("boundary controls disabled",bool(ups[0]["disabled"]) and bool(downs[-1]["disabled"]),{"first":ups[0],"last":downs[-1]})
                # Move second row up, then down, then remove third row. Keyboard invoke on focused button.
                click(idof(ups[1]));cmd("wait 200")
                check("move up",json.loads(get(raw)["value"])==["合成项乙","合成项甲","合成项丙","合成项丁"],get(raw))
                downs=controls("down");click(idof(downs[0]));cmd("wait 200")
                check("move down",json.loads(get(raw)["value"])==["合成项甲","合成项乙","合成项丙","合成项丁"],get(raw))
                rem=controls("remove");click(idof(rem[2]));cmd("wait 200")
                expected=["合成项甲","合成项乙","合成项丁"]
                check("remove selected term",json.loads(get(raw)["value"])==expected,get(raw))
                cmd("key ctrl-s");cmd("wait 250")
                saved=json.loads(tuning.read_bytes())
                check("persist exact order",saved["overrides"]=={key:expected},saved["overrides"])
                edit_raw(label,json.dumps(["合成项甲","合成项甲"],ensure_ascii=False))
                cmd("key ctrl-s");cmd("wait 250")
                invalid=get(raw)
                check("duplicate terms rejected atomically",json.loads(tuning.read_bytes())==saved and json.loads(invalid["value"])==["合成项甲","合成项甲"],invalid)
                check("invalid term editor visible and focused",invalid["focused"] and inside(invalid,*client(hwnd)),invalid)
                edit_raw(label,json.dumps(expected,ensure_ascii=False));cmd("key ctrl-s");cmd("wait 200")
                choose("foreign_jurisdiction_groups")
                label="词表 · 其他法域及别名"; raw="label:"+label+" 高级 JSON"
                # Duplicate JSON key must be rejected and the editor must preserve the rejected bytes.
                broken='[{"code":"aa","code":"bb","aliases":["test"]}]'
                edit_raw(label,broken);cmd("key ctrl-s");cmd("wait 250")
                invalid=get(raw)
                check("duplicate jurisdiction object key rejected",json.loads(tuning.read_bytes())==saved and invalid["value"]==broken,invalid)
                check("invalid jurisdiction editor visible and focused",invalid["focused"] and inside(invalid,*client(hwnd)),invalid)
                valid='[{"code":"aa","aliases":["test"]},{"code":"aa","aliases":["other"]}]'
                edit_raw(label,valid);cmd("key ctrl-s");cmd("wait 250")
                check("duplicate jurisdiction codes rejected",json.loads(tuning.read_bytes())==saved and get(raw)["value"]==valid,get(raw))
                valid_groups=[{"code":"aa","aliases":["alpha","alpha-alt"]},{"code":"bb","aliases":["beta"]}]
                edit_raw(label,json.dumps(valid_groups,ensure_ascii=False));cmd("key ctrl-s");cmd("wait 250")
                final={"overrides":{key:expected,codes:valid_groups}}
                persisted=json.loads(tuning.read_bytes())
                check("valid jurisdiction order saved",persisted["overrides"]==final["overrides"] and not (prefs/"desktop.model.json").exists() and not (prefs/"desktop.ui.json").exists(),persisted["overrides"])
            with Driver(exe,env,root) as d:
                d.cmd("wait 600"); hwnd=own_window(d.p.pid);pid=W.DWORD();tid=U.GetWindowThreadProcessId(hwnd,C.byref(pid))
                assert pid.value==d.p.pid and desktop_name(tid)==qa
                click("label:设置");cmd("wait 250")
                choose("foreign_jurisdiction_groups")
                e=get("label:词表 · 其他法域及别名 高级 JSON")
                check("jurisdiction data survives restart",json.loads(e["value"])==valid_groups,e)
                choose("weak_suffixes")
                e=get("label:法名解析 · 弱后缀 高级 JSON")
                check("term order survives restart",json.loads(e["value"])==expected,e)
    except Exception:
        import traceback
        error=traceback.format_exc();raise
    finally:
        out.write_text(json.dumps(dict(binary=hashlib.sha256((binaries/"lawkb-desktop.exe").read_bytes()).hexdigest(),rows=rows,exception=error),indent=2,ensure_ascii=False),encoding="utf8")
if __name__=="__main__":run(Path(sys.argv[1]),Path(sys.argv[2]))
