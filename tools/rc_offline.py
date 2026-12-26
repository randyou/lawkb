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
PROFILES = ("previous", "candidate")
EXPECTED = {"lawkb-cli", "lawkb-desktop", "lawkb-worker", "evidence-policy",
            "semantic-embedding-pack", "onnxruntime-cpu"}


def profile(name):
    return json.loads((ROOT / name / "profile.json").read_bytes())


def checked_profile(run, repo, commit, run_id):
    require(str(run["id"]) == run_id and run["head_sha"] == commit
            and run["repository"]["full_name"] == run["head_repository"]["full_name"] == repo
            and run["path"] == ".github/workflows/rc-profile.yml"
            and run["head_branch"] == "main" and run["event"] == "workflow_dispatch"
            and run["status"] == "completed" and run["conclusion"] == "success",
            "expected successful profile on this exact main commit")


def stable_profile(repo, run_id):
    require(run_id.isascii() and run_id.isdigit(), "invalid profile id")
    sha = os.environ["GITHUB_SHA"]
    run = json.loads(subprocess.check_output(api(f"runs/{run_id}")))
    checked_profile(run, repo, sha, run_id)
    artifacts = json.loads(subprocess.check_output(api(f"runs/{run_id}/artifacts")))["artifacts"]
    item, = [a for a in artifacts if a["name"] == f"rc-profile-{HOST}-{sha}" and not a["expired"]]
    archive = ROOT / "stable-profile.zip"
    with archive.open("xb") as out:
        subprocess.run(api(f"artifacts/{item['id']}/zip"), stdout=out, check=True)
    require("sha256:" + digest(archive) == item["digest"], "profile digest mismatch")
    with zipfile.ZipFile(archive) as z:
        result = {k: json.loads(z.read(k + ".json")) for k in ("source", "metrics")}
    source = result["source"]
    suffix = {"Linux": "linux-x86_64.tar.gz", "macOS": "macos-arm64.tar.gz",
              "Windows": "windows-x64.zip"}[HOST]
    require(source["commit"] == sha and source["package"] == "lawkb-v0.1.0-" + suffix
            and source["bge_ort_notices_verified"] is True, "wrong stable profile")
    return result


def fetch():
    repo = os.environ["GITHUB_REPOSITORY"]
    ROOT.mkdir(parents=True, exist_ok=True)
    run_id = os.environ.get("STABLE_PROFILE_RUN")

    def pinned(name):
        return json.loads(Path(f"reports/acceptance/{name}.json").read_bytes())[HOST]

    pair = ((pinned("rc1-profile"), stable_profile(repo, run_id)) if run_id else
            (pinned("rc1-community7-profile"), pinned("rc1-profile")))
    for name, expected in zip(PROFILES, pair):
        (ROOT / name).mkdir(exist_ok=True)
        (ROOT / name / "profile.json").write_text(json.dumps(expected), encoding="utf8")
        ref = expected["source"]
        run = ref["source_run"]
        select(json.loads(subprocess.check_output(api(f"runs/{run}"))), repo, ref["commit"], run)
        if name == "candidate" and run_id:
            artifacts = json.loads(subprocess.check_output(api(f"runs/{run}/artifacts")))["artifacts"]
            require(any(a["id"] == ref["artifact_id"] and a["digest"] == ref["artifact_digest"]
                        and not a["expired"] for a in artifacts), "artifact outside source run")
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
    manifest = inventory(directory / "package", expected)
    if name == "candidate":
        stable = profile("previous")["source"]["package"].startswith("lawkb-v0.1.0-rc.1-")
        version = "0.1.0" if stable else "0.1.0-rc.1"
        require(manifest["package"]["version"] == version, "wrong candidate version")
    return manifest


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
