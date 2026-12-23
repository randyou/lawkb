"""Replay pinned hosted portable archives on disposable runners, without rebuilding."""
import argparse
import json
import os
import platform
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

from check_release_manifest import validate_manifest
from fetch_rc_profile_package import api, digest, require, select, unpack
from smoke_windows_rollback import BGE, exercise
from verify_release_package import verify_package

ROOT = Path(".tmp/rc-offline")
SYSTEM = platform.system()
HOST = "macOS" if SYSTEM == "Darwin" else SYSTEM
PROFILES = ("rc1-hosted-profile", "rc1-community6-profile")
EXPECTED = {"lawkb-cli", "lawkb-desktop", "lawkb-worker", "evidence-policy",
            "semantic-embedding-pack", "onnxruntime-cpu"}


def profile(name):
    return json.loads(Path(f"reports/acceptance/{name}.json").read_text(encoding="utf8"))[HOST]


def fetch():
    repo = os.environ["GITHUB_REPOSITORY"]
    for name in PROFILES:
        ref = profile(name)["source"]
        run = ref["source_run"]
        select(json.loads(subprocess.check_output(api(f"runs/{run}"))), repo, ref["commit"], run)
        archive = ROOT / name / "outer.zip"
        archive.parent.mkdir(parents=True, exist_ok=True)
        if not archive.exists():
            temp = archive.with_suffix(".part")
            with temp.open("wb") as out:
                subprocess.run(api(f"artifacts/{ref['artifact_id']}/zip"), stdout=out, check=True)
            require("sha256:" + digest(temp) == ref["artifact_digest"], "outer digest mismatch")
            temp.rename(archive)
        require("sha256:" + digest(archive) == ref["artifact_digest"], "bad archive")


def inventory(root, expected):
    path = root / "release-manifest.json"
    require(digest(path) == expected["metrics"]["manifest_sha256"], "unexpected manifest")
    manifest = json.loads(path.read_text(encoding="utf-8-sig"))
    components = manifest["components"]
    ids = {item["id"] for item in components if item.get("artifact") and item["status"] == "verified"}
    require(EXPECTED <= ids, "missing packaged components")
    _, errors, _ = verify_package(root, mode="community")
    require(not errors, str(errors))
    supplement = Path("docs/licenses/bge-onnxruntime-1.31.0.md").read_text(encoding="utf8")
    require(supplement.strip() and supplement in (root / "THIRD_PARTY_NOTICES.md").read_text(
        encoding="utf8"), "missing license supplement")
    return manifest


def install(name):
    expected = profile(name)
    directory = ROOT / name
    archive = directory / "outer.zip"
    ref = expected["source"]
    require("sha256:" + digest(archive) == ref["artifact_digest"], "changed archive")
    suffix = "-windows-x64.zip" if SYSTEM == "Windows" else ".tar.gz"
    package, checksum = unpack(archive, directory, suffix)
    require((package, checksum) == (ref["package"], ref["sha256"]), "wrong portable release")
    return inventory(directory / "package", expected)


def native_payloads():
    """Extract only named native payloads from the pinned outer archives."""
    suffix = ".deb" if SYSTEM == "Linux" else ".dmg"
    for name in PROFILES:
        directory = ROOT / name
        archive = directory / "outer.zip"
        require("sha256:" + digest(archive) == profile(name)["source"]["artifact_digest"],
                "untrusted installer source")
        with zipfile.ZipFile(archive) as outer:
            entry, = [p for p in outer.namelist() if p.endswith(suffix)]
            target = directory / ("native" + suffix)
            with outer.open(entry) as src, target.open("xb") as dst:
                shutil.copyfileobj(src, dst)
            require(digest(target) == outer.read(entry + ".sha256").decode().split()[0],
                    "native checksum mismatch")


def clean_environment(root):
    env = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "LANG": "en_US.UTF-8"}
    directories = ["HOME", "TMPDIR", "XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_DATA_HOME"]
    if SYSTEM == "Windows":
        env = {k: os.environ[k] for k in ("SYSTEMROOT", "WINDIR", "COMSPEC")}
        env["PATH"] = os.pathsep.join([str(Path(env["SYSTEMROOT"]) / "System32"), env["SYSTEMROOT"]])
        directories = ["TEMP", "TMP", "USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA"]
    for key in directories:
        (root / key).mkdir()
        env[key] = str(root / key)
    return env


def replay():
    packages = [ROOT / name / "package" for name in PROFILES]
    old, candidate = [inventory(root, profile(name)) for root, name in zip(packages, PROFILES)]
    exe = "lawkb-cli.exe" if SYSTEM == "Windows" else "lawkb-cli"
    previous, current = [(p / "bin" / exe).resolve() for p in packages]
    with tempfile.TemporaryDirectory(prefix="lawkb-rc-") as temp:
        root = Path(temp).resolve()
        result = exercise(root, previous, current, clean_environment(root), BGE, recover=True)
    require(len(set(result["schemas"])) == 1, "unexpected schema transition")
    require(old["release"] != candidate["release"], "expected distinct versions")
    evidence = ROOT / "evidence"
    evidence.mkdir()
    for name, package in zip(PROFILES, packages):
        shutil.copyfile(package / "release-manifest.json", evidence / (name + ".json"))
    # Verify every artifact against the extracted root before exporting a
    # separate acceptance inventory. Never rewrite signed package metadata.
    errors, _ = validate_manifest(candidate, root=packages[1], mode="development")
    require(not errors, str(errors))
    result["objects_verified"] = len(result["objects"])
    result.pop("objects")
    result["platform"] = HOST
    result["sources"] = [profile(n)["source"] for n in PROFILES]
    result["commit"] = os.environ["GITHUB_SHA"]
    result["run_id"] = os.environ["GITHUB_RUN_ID"]
    (evidence / "drill.json").write_text(json.dumps(result, indent=2), encoding="utf8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", choices=("fetch", "install", "replay", "native"))
    stage = parser.parse_args().stage
    if stage == "install":
        for item in PROFILES:
            install(item)
    else:
        {"fetch": fetch, "native": native_payloads, "replay": replay}[stage]()
