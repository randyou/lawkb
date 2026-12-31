#!/usr/bin/env python3
"""Offline native CLI contract and split-install isolation smoke.

Requires a local verified legacy portable package and new actual split packages.
Never launches the desktop, calls a model endpoint, edits PATH globally or
touches an existing workspace. The only persistent output is the requested JSON.
"""
from __future__ import annotations

import argparse
import contextlib
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import zipfile

from verify_release_package import verify_package
from smoke_desktop_navigation import QUESTION, require

UUID = re.compile(r"(?i)\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b")
TIME = re.compile(r"\b\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})")
SUFFIX = ".exe" if os.name == "nt" else ""
ORT = "onnxruntime.dll" if os.name == "nt" else ("libonnxruntime.dylib" if os.sys.platform == "darwin" else "libonnxruntime.so")


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def clean_env(home, config, old=None):
    home.mkdir(exist_ok=True)
    config.mkdir(exist_ok=True)
    env = {k: v for k, v in os.environ.items()
           if not k.upper().startswith(("LAWKB_", "GPUI_KIT_DRIVER", "ORT_", "DISPLAY", "WAYLAND_DISPLAY", "HF_", "HUGGINGFACE_"))}
    env.update(HOME=str(home), USERPROFILE=str(home), APPDATA=str(home/"appdata"),
               LOCALAPPDATA=str(home/"localappdata"), XDG_CONFIG_HOME=str(home/"config"),
               LAWKB_CONFIG_DIR=str(config), HF_HUB_OFFLINE="1", TRANSFORMERS_OFFLINE="1")
    safe_path = os.path.join(os.environ["SystemRoot"], "System32") if os.name == "nt" else os.defpath
    env["PATH"] = safe_path if old is None else str(old/"bin") + os.pathsep + safe_path
    return env


def run(exe, env, workspace, args, expected=0):
    result = subprocess.run([str(exe),"--workspace",str(workspace),*map(str,args)],
                            cwd=workspace.parent, env=env, capture_output=True, timeout=120)
    stdout=result.stdout.decode("utf8", errors="strict")
    stderr=result.stderr.decode("utf8", errors="replace")
    require(result.returncode == expected,
            f"{args}: exit {result.returncode}, expected {expected}; {stderr[-1200:]}")
    return {"exit":result.returncode,"stdout":stdout,"stderr":stderr}


def normalize(value, root, install=None):
    if isinstance(value,dict):
        result={}
        for key,item in value.items():
            if key in {"created_at_unix","updated_at"} and isinstance(item,int):
                result[key]="<unix-timestamp>"
            elif key=="database_sha256" and isinstance(item,str) and re.fullmatch("[0-9a-f]{64}",item):
                result[key]="<verified-database-hash>"
            elif key=="lance_table" and isinstance(item,str) and re.fullmatch("passages_[0-9a-f]{32}",item):
                result[key]="passages_<generation-id>"
            else:
                result[key]=normalize(item,root,install)
        return result
    if isinstance(value,list):
        return [normalize(v,root,install) for v in value]
    if isinstance(value,str):
        value=value.replace(chr(92)*2+"?"+chr(92),"")
        for location,label in ((root,"<test-root>"),(install,"<install-root>")):
            if location is not None:
                value=value.replace(str(location),label).replace(location.as_posix(),label)
        value=UUID.sub("<uuid>",value)
        return TIME.sub("<timestamp>",value)
    return value


def stable(record, root, install=None):
    text=record["stdout"]
    try:
        stdout=normalize(json.loads(text),root,install)
    except json.JSONDecodeError:
        stdout=normalize(text,root,install)
    return {"exit":record["exit"],"stdout":stdout,"stderr":normalize(record["stderr"],root,install)}


@contextlib.contextmanager
def hold_lock(path):
    with path.open("r+b") as f:
        if os.name == "nt":
            import msvcrt
            f.seek(0)
            msvcrt.locking(f.fileno(),msvcrt.LK_NBLCK,1)
            try:
                yield
            finally:
                f.seek(0)
                msvcrt.locking(f.fileno(),msvcrt.LK_UNLCK,1)
        else:
            import fcntl
            fcntl.flock(f.fileno(),fcntl.LOCK_EX | fcntl.LOCK_NB)
            try:
                yield
            finally:
                fcntl.flock(f.fileno(),fcntl.LOCK_UN)


def unpack_legacy(archive, root, expected):
    require(sha256(archive) == expected.lower(), "Legacy archive SHA-256 differs from approved baseline")
    with zipfile.ZipFile(archive) as z:
        tops=set()
        for info in z.infolist():
            p=Path(info.filename)
            require(not p.is_absolute() and ".." not in p.parts and ":" not in info.filename and "\\" not in info.filename,
                    "Unsafe legacy ZIP entry")
            require(p.parts, "Empty ZIP entry")
            tops.add(p.parts[0])
            out=root/p
            if info.is_dir():
                out.mkdir(parents=True,exist_ok=True)
            else:
                out.parent.mkdir(parents=True,exist_ok=True)
                with z.open(info) as src, out.open("xb") as dst:
                    shutil.copyfileobj(src,dst)
        require(len(tops)==1,"Expected one legacy package root")
    return root/next(iter(tops))


def suite(exe, home, config, root, old_path=None):
    root.mkdir()
    env=clean_env(home,config, old_path)
    if old_path:
        # An inherited legacy worker/ORT setting triple must not override split worker/ORT.
        env["LAWKB_WORKER_BIN"]=str(old_path/"bin"/f"lawkb-worker{SUFFIX}")
        env["ORT_DYLIB_PATH"]=str(old_path/"bin"/"missing-runtime")
    workspace=root/"workspace"
    sample=root/"sample.md"
    sample.write_text("# 样例资料管理办法\n\n"+QUESTION+"\n",encoding="utf8")
    bad=root/"sample.invalid"
    bad.write_text("invalid",encoding="utf8")
    records={}
    def invoke(label,args,code=0,ws=workspace):
        records[label]=run(exe,env,ws,args,expected=code)
        return records[label]
    invoke("help",["--help"])
    invoke("version",["--version"])
    invoke("unknown-option",["search",QUESTION,"--not-a-real-option"],2)
    invoke("init",["init"])
    invoke("import",["import",sample,"--status","effective","--jurisdiction","cn",
                     "--source-id","smoke","--tag","synthetic"])
    invoke("unsupported-input",["import",bad],1)
    invoke("rebuild",["index","rebuild"])
    status=invoke("index-status",["index","status"])
    settings= ["--authority","all","--as-of","2026-01-01","--jurisdiction","cn",
               "--source-id","smoke","--tag","synthetic","--limit","10"]
    hybrid=invoke("search-json",["search",QUESTION,*settings,"--json"])
    data=json.loads(hybrid["stdout"])
    require(data["evidence_status"]=="sufficient" and data["hits"],"Hybrid fixture failed")
    require("bge-small-zh-v1.5" in status["stdout"],"CLI did not use BGE")
    invoke("search-plain",["search",QUESTION,*settings,"--explain"])
    invoke("search-bm25",["search",QUESTION,*settings,"--json","--retrieval","lexical-only"])
    explicit=invoke("explicit-model-and-policy",["--embedding-pack",exe.parent.parent/"models"/"embedding",
                     "--evidence-policy",exe.parent.parent/"config"/"evidence-policy.json",
                     "search",QUESTION,*settings,"--json"])
    require(stable(hybrid,root,exe.parent.parent)==stable(explicit,root,exe.parent.parent),
            "Explicit compatible model/policy changed selected evidence")
    invoke("models-list",["models","list"])
    shown=invoke("show-json",["show",data["hits"][0]["block_id"],"--json"])
    require(json.loads(shown["stdout"])["block_id"]==data["hits"][0]["block_id"],"Show referred to a different block")
    invoke("invalid-date",["search",QUESTION,"--as-of","not-a-date"],1)
    with hold_lock(workspace/"library.lock"):
        locked=invoke("workspace-lock",["init"],1)
        require("another writer" in locked["stderr"],"Workspace lock was not enforced")
    backup=root/"backup"
    backed=invoke("backup",["backup","create",backup])
    manifest=json.loads(backed["stdout"])["manifest"]
    database=backup/"library.sqlite3"
    require(database.is_file() and sha256(database)==manifest["database_sha256"]
            and database.stat().st_size==manifest["database_size"],"Backup DB hash or size differs")
    restored=root/"restored"
    invoke("restore",["backup","restore",backup],ws=restored)
    invoke("restored-rebuild",["index","rebuild"],ws=restored)
    restored_result=invoke("restored-search",["search",QUESTION,*settings,"--json"],ws=restored)
    restored_data=json.loads(restored_result["stdout"])
    require(restored_data["evidence_status"]=="sufficient","Restored search failed")
    require([hit["block_id"] for hit in restored_data["hits"]]==[hit["block_id"] for hit in data["hits"]],
            "Restoration changed authoritative block identity/order")
    occupied=root/"occupied"
    occupied.mkdir()
    sentinel=occupied/"preserve.txt"
    sentinel.write_text("keep",encoding="ascii")
    invoke("restore-nonempty",["backup","restore",backup],1,ws=occupied)
    require(sentinel.read_text(encoding="ascii")=="keep","Nonempty destination was overwritten")
    # The desktop's separate tuning file is deliberately ignored by CLI.
    config.joinpath("tuning.user.json").write_text('{"invalid":"desktop-only"}',encoding="utf8")
    again=invoke("ignore-desktop-config",["search",QUESTION,*settings,"--json"])
    require(stable(hybrid,root,exe.parent.parent)==stable(again,root,exe.parent.parent),"Desktop tuning changed CLI result")
    return {"records":{label:stable(record,root,exe.parent.parent) for label,record in records.items()},
            "workspace":workspace, "env":env,"settings":settings}


def smoke(legacy, cli, desktop, root):
    for package in (legacy,cli,desktop):
        verify_package(package,mode="development")
    old_exe=legacy/"bin"/f"lawkb-cli{SUFFIX}"
    cli_exe=cli/"bin"/f"lawkb-cli{SUFFIX}"
    baseline=suite(old_exe,root/"old-home",root/"old-config",root/"old")
    fresh=suite(cli_exe,root/"cli-home",root/"cli-config",root/"new",legacy)
    mismatches=[label for label,old in baseline["records"].items() if old!=fresh["records"][label]]
    # Record exact differences for the caller before asserting, without normalizing legal fields.
    comparison={label:{"equal":label not in mismatches,
                       **({"legacy":baseline["records"][label],"split":fresh["records"][label]} if label in mismatches else {})}
                for label in baseline["records"]}
    result={"comparison":comparison,"mismatches":mismatches}
    print(f"Compared {len(comparison)} CLI observations; differences: {mismatches}",flush=True)
    # Only move binaries in a private copied installation, never in an actual package root.
    test_install=root/"isolated-cli"
    shutil.copytree(cli,test_install)
    private_exe=test_install/"bin"/cli_exe.name
    own_worker=test_install/"bin"/f"lawkb-worker{SUFFIX}"
    own_ort=test_install/"bin"/ORT
    test_env=fresh["env"].copy()
    test_env["PATH"]=str(desktop/"bin")+os.pathsep+test_env["PATH"]
    test_env["LAWKB_WORKER_BIN"]=str(desktop/"bin"/own_worker.name)
    test_env["ORT_DYLIB_PATH"]=str(desktop/"bin"/ORT)
    def expect_failure(path,label,command,ws):
        hidden=path.with_name(path.name+".missing")
        path.rename(hidden)
        try:
            record=run(private_exe,test_env,ws,command,expected=1)
            result[label]={"exit":record["exit"],"stderr":normalize(record["stderr"],root)}
        finally:
            hidden.rename(path)
    path=root/"isolated-workspace"
    expect_failure(own_worker,"missing-own-worker",["init"],path)
    marker=test_install/"bin"/"lawkb-product.json"
    hidden_marker=marker.with_name(marker.name+".missing")
    marker.rename(hidden_marker)
    try:
        expect_failure(own_worker,"missing-marker-and-worker",["init"],path)
    finally:
        hidden_marker.rename(marker)
    # Use new, non-indexed data: an existing generation can reuse cached embeddings.
    no_ort_workspace=root/"no-ort-workspace"
    new_sample=root/"no-ort.md"
    new_sample.write_text("# 独立模型测试\n\n新资料的收件人应登记。\n",encoding="utf8")
    run(private_exe,test_env,no_ort_workspace,["init"])
    run(private_exe,test_env,no_ort_workspace,["import",new_sample])
    expect_failure(own_ort,"missing-own-ort",["index","rebuild"],no_ort_workspace)
    run(private_exe,test_env,no_ort_workspace,["index","rebuild"])
    # Simulate removing the other product from a private installation pair.
    desktop_copy=root/"removable-desktop"
    shutil.copytree(desktop,desktop_copy)
    test_env["PATH"]=str(desktop_copy/"bin")+os.pathsep+os.defpath
    test_env["LAWKB_WORKER_BIN"]=str(desktop_copy/"bin"/own_worker.name)
    test_env["ORT_DYLIB_PATH"]=str(desktop_copy/"bin"/ORT)
    if os.name == "nt":
        test_env["PATH"]+=os.pathsep+os.path.join(os.environ["SystemRoot"],"System32")
    shutil.rmtree(desktop_copy)
    run(private_exe,test_env,fresh["workspace"],["search",QUESTION,*fresh["settings"],"--json"])
    result["other-product-removal"]="pass"
    return result


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--legacy-zip",type=Path,required=True)
    p.add_argument("--legacy-sha256",required=True)
    p.add_argument("--cli-product",type=Path,required=True)
    p.add_argument("--desktop-product",type=Path,required=True)
    p.add_argument("--output",type=Path,required=True)
    args=p.parse_args()
    require(not args.output.exists(),"Refusing to overwrite existing smoke evidence")
    with tempfile.TemporaryDirectory(prefix="lawkb-split-") as raw:
        root=Path(raw)
        old=unpack_legacy(args.legacy_zip.resolve(),root/"legacy",args.legacy_sha256)
        outcome=smoke(old,args.cli_product.resolve(),args.desktop_product.resolve(),root)
        args.output.write_text(json.dumps(outcome,ensure_ascii=False,indent=2)+"\n",encoding="utf8")
        require(not outcome["mismatches"],f"CLI contract differs: {outcome['mismatches']}")
        print(f"PASS: {len(outcome['comparison'])} CLI observations and independent-product isolation")
