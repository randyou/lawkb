"""Native Windows backup/restore failure and recovery; synthetic isolated workspace only."""
from pathlib import Path
import contextlib,ctypes as C,hashlib,json,os,shutil,sqlite3,sys,tempfile,time
from ctypes import wintypes as W
from smoke_resize_focus_windows import Driver,U,K,desktop_name,name_of_desktop,own_window,client,inside
from smoke_reader_zoom import prepare_reader
def run(binaries,out):
    qa=desktop_name(K.GetCurrentThreadId());assert qa==os.environ["LAWKB_QA_DESKTOP"]
    active=U.OpenInputDesktop(0,False,1);assert active
    try:assert name_of_desktop(active)!=qa
    finally:U.CloseDesktop(active)
    rows=[];error=None
    def sha(p):
        with p.open("rb") as f:return hashlib.file_digest(f,"sha256").hexdigest()
    def tree(root):
        return {str(p.relative_to(root)):sha(p) for p in root.rglob("*") if p.is_file()}
    def db_content(root):
        p=root/"library.sqlite3";assert p.is_file()
        with contextlib.closing(sqlite3.connect(p.resolve().as_uri()+"?mode=ro",uri=True)) as con:
            tables={r[0] for r in con.execute("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'")}
            # Authoritative content tables only: derived index state and cache need not be identical.
            selected=[x for x in sorted(tables) if any(k in x for k in ("object","representation","document","legal_unit","source","note","revision"))]
            assert "objects" in selected and "representations" in selected,selected
            result={}
            for t in selected:
                cols=[x[1] for x in con.execute('PRAGMA table_info("'+t+'")')]
                assert cols
                raw=list(con.execute('SELECT * FROM "'+t+'"'))
                parts=sorted(repr(x) for x in raw)
                result[t]={"count":len(raw),"sha256":hashlib.sha256("\n".join(parts).encode("utf8")).hexdigest()}
            return result
    try:
        with tempfile.TemporaryDirectory(prefix="lawkb-native-backup-") as name:
            root=Path(name);exe,env,mod,query,setup=prepare_reader(binaries,root)
            workspace=root/"workspace";env["GPUI_KIT_DRIVER_SIZE"]="1440x920"
            backup_parent=root/"backups";backup_parent.mkdir()
            restore_parent=root/"restore-parent";restore_parent.mkdir()
            existing=restore_parent/"untouched.txt";existing.write_bytes(b"synthetic sentinel only")
            sentinel_hash=sha(existing)
            failed_parent=root/"failed-restore";failed_parent.mkdir()
            with Driver(exe,env,root) as d:
                d.cmd("wait 600");hwnd=own_window(d.p.pid);pid=W.DWORD();tid=U.GetWindowThreadProcessId(hwnd,C.byref(pid))
                assert pid.value==d.p.pid and desktop_name(tid)==qa
                def cmd(s):return d.cmd(s)
                def find(sel):return cmd("find "+json.dumps(sel,ensure_ascii=False))["elements"]
                def get(sel):
                    x=find(sel);assert len(x)==1,(sel,x);return x[0]
                def check(n,ok,obs):
                    rows.append(dict(step=n,ok=bool(ok),observed=obs));assert ok,n
                def click(sel):
                    for _ in range(20):
                        x=get(sel);b=x["bounds"]
                        if inside(x,*client(hwnd)):
                            cmd("click "+json.dumps(sel,ensure_ascii=False));return
                        w,h=client(hwnd);dy=-460 if b["y"]>500 else 460
                        cmd(f"scroll {w-80} {h-180} 0 {dy}");cmd("wait 130")
                    raise AssertionError((sel,get(sel)))
                def edit(sel,path):
                    assert Path(path).resolve().is_relative_to(root.resolve())
                    click(sel);cmd("key ctrl-a");cmd("type "+json.dumps(str(path),ensure_ascii=False));cmd("wait 90")
                startup=Path(env["LAWKB_DESKTOP_STARTUP_LOG"])
                marks={"offset":0}
                def action(sel):
                    marks["offset"]=startup.stat().st_size
                    click(sel)
                def fresh_lines():
                    return startup.read_bytes()[marks["offset"]:].decode("utf8","replace").splitlines()
                def wait_notice(fragment):
                    for _ in range(30):
                        cmd("wait 180")
                        matches=[x for x in fresh_lines() if "desktop error:" in x and fragment.lower() in x.lower()]
                        if matches:return matches[-1]
                    raise AssertionError(("Expected worker error",fragment,fresh_lines()[-5:]))
                def wait_child(parent,prefix,result):
                    # Directory publication alone isn't enough: wait for the worker's UI status.
                    status="Backup created" if result=="backup-result" else "Backup restored"
                    for _ in range(60):
                        cmd("wait 220")
                        ps=[p for p in parent.glob(prefix+"-*") if p.is_dir()]
                        lines=[x for x in fresh_lines() if "desktop status:" in x and ("Backup created" in x if result=="backup-result" else "restore" in x.lower())]
                        if len(ps)==1 and lines:return ps[0],lines[-1]
                    raise AssertionError((prefix,ps,fresh_lines()[-5:]))
                def index_page():
                    cmd("key ctrl-,");cmd("wait 200")
                    click("label:\u7d22\u5f15\u4e0e\u5907\u4efd");cmd("wait 200")
                def search_from_settings():
                    click("label:\u8fd4\u56de\u5bf9\u8bdd");cmd("wait 170")
                    cmd("key ctrl-n");cmd("wait 170")
                    click("label:\u8f93\u5165\u6cd5\u5f8b\u95ee\u9898");cmd("type "+json.dumps(query,ensure_ascii=False))
                    cmd("key enter")
                    for _ in range(30):
                        cmd("wait 220");result=find("label:\u539f\u6587 1")
                        if len(result)==1:return result[0]
                    raise AssertionError("Synthetic citation did not appear")
                for x in setup.strip().splitlines():cmd(x)
                check("source workspace created",workspace.joinpath("library.sqlite3").is_file(),str(workspace.name))
                expected=db_content(workspace);original_objects=tree(workspace/"objects")
                check("synthetic authority objects present",bool(original_objects) and expected["representations"]["count"]>0,expected)
                citation=search_from_settings()
                check("source searchable before backup",citation["visible"],citation)
                index_page()
                # Reject destinations inside the active nonempty source workspace.
                edit("id:backup-parent-input",workspace);action("id:backup-create")
                n=wait_notice("outside the active workspace")
                check("reject backup into active nonempty workspace",not list(workspace.glob("lawkb-backup-*")),n)
                edit("id:backup-parent-input",backup_parent/".."/"workspace");action("id:backup-create")
                n=wait_notice("outside the active workspace")
                check("reject aliased active workspace backup",not list(workspace.glob("lawkb-backup-*")),n)
                edit("id:backup-parent-input",backup_parent);action("id:backup-create")
                backup,lab=wait_child(backup_parent,"lawkb-backup","backup-result")
                manifest=json.loads((backup/"manifest.json").read_text(encoding="utf8"))
                objects={str(Path("objects")/"sha256"/o["hash"][:2]/o["hash"][2:]):o["hash"] for o in manifest["objects"]}
                obj_files=tree(backup/"objects")
                # tree relative to objects (rather than root)
                obj_norm={str(Path("objects")/n):h for n,h in obj_files.items()}
                check("backup self verification",sha(backup/"library.sqlite3")==manifest["database_sha256"]
                    and (backup/"library.sqlite3").stat().st_size==manifest["database_size"]
                    and obj_norm==objects and bool(objects)
                    and db_content(backup)==expected,
                    {"object_count":len(objects),"database_sha256":manifest["database_sha256"],"manifest_excludes":manifest["excluded"],"ui":lab})
                check("backup excludes index, cache and model material",all(not (backup/n).exists() for n in ("index","cache","models","credentials")),sorted(p.name for p in backup.iterdir()))
                intact=tree(backup)
                # Restore into original active nonempty dir must fail, source remains queryable.
                edit("id:restore-source-input",backup);edit("id:restore-parent-input",workspace);action("id:restore-run")
                n=wait_notice("outside the currently active workspace")
                check("reject restore into active nonempty workspace",not list(workspace.glob("lawkb-restored-*")) and db_content(workspace)==expected and tree(workspace/"objects")==original_objects,n)
                citation=search_from_settings();check("source still queryable after rejected target",citation["visible"],citation);index_page()
                edit("id:restore-source-input",backup);edit("id:restore-parent-input",backup_parent/".."/"backups"/backup.name)
                action("id:restore-run")
                n=wait_notice("outside the backup directory")
                check("reject restoration inside source backup",tree(backup)==intact,n)
                # Make a separate CORRUPTED synthetic copy; never alter the real backup.
                corrupt=root/"tampered-copy";shutil.copytree(backup,corrupt)
                corrupt_db=corrupt/"library.sqlite3"
                with corrupt_db.open("r+b") as f:
                    original=f.read(1);f.seek(0);f.write(bytes([original[0]^1]))
                edit("id:restore-source-input",corrupt);edit("id:restore-parent-input",failed_parent);action("id:restore-run")
                n=wait_notice("backup database")
                check("corrupted backup rejected",not list(failed_parent.iterdir()) and tree(backup)==intact,n)
                citation=search_from_settings();check("source query recovery after corruption",citation["visible"],citation);index_page()
                # Restore into an existing parent with preexisting data; the app must allocate a new child.
                edit("id:restore-source-input",backup);edit("id:restore-parent-input",restore_parent);action("id:restore-run")
                restored,lab=wait_child(restore_parent,"lawkb-restored","restore-result")
                check("new isolated workspace created in nonempty parent",restored!=workspace and restored!=backup and existing.is_file() and sha(existing)==sentinel_hash,lab)
                check("backup unchanged after restore",tree(backup)==intact,{"files":len(intact)})
                check("original authority unchanged after restore",db_content(workspace)==expected and tree(workspace/"objects")==original_objects,{"objects":len(original_objects),"tables":expected})
                check("restored authority exact content",db_content(restored)==expected and tree(restored/"objects")==original_objects,{"objects":len(original_objects),"tables":db_content(restored)})
                check("derived index rebuilt",any(p.is_file() for p in (restored/"index").rglob("*")),{"files":sum(p.is_file() for p in (restored/"index").rglob("*"))})
                click("label:\u5de5\u4f5c\u533a\u4e0e\u8d44\u6599");cmd("wait 200")
                x=get("id:workspace-input")
                check("UI switched to restored path",Path(x["value"]).resolve()==restored.resolve(),x)
                citation=search_from_settings();check("restored workspace searchable",citation["visible"],citation)
                # Reopen source again to demonstrate independent retained library.
                cmd("key ctrl-,");cmd("wait 170");click("label:\u5de5\u4f5c\u533a\u4e0e\u8d44\u6599");cmd("wait 170")
                edit("id:workspace-input",workspace);click("label:\u6253\u5f00\u5de5\u4f5c\u533a");cmd("wait 1250")
                citation=search_from_settings();check("original workspace independently reopens and searches",citation["visible"],citation)
                check("both independent authorities held",db_content(workspace)==db_content(restored)==expected and tree(workspace/"objects")==tree(restored/"objects")==original_objects,{"objects":len(original_objects)})
    except Exception:
        import traceback
        error=traceback.format_exc();raise
    finally:
        out.write_text(json.dumps(dict(binary=hashlib.sha256((binaries/"lawkb-desktop.exe").read_bytes()).hexdigest(),rows=rows,exception=error),indent=2,ensure_ascii=False),encoding="utf8")
if __name__=="__main__":run(Path(sys.argv[1]),Path(sys.argv[2]))
