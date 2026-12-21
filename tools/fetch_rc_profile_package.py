"""Select an exact-commit main release artifact for the manual RC profile."""

import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import zipfile


def require(condition, message):
    if not condition:
        raise ValueError(message)


def api(path):
    return ["gh", "api", f"repos/{os.environ['GITHUB_REPOSITORY']}/actions/{path}"]


def select(run, repository, sha, run_id):
    require(run["id"] == int(run_id)
            and run["repository"]["full_name"] == repository
            and run["head_repository"]["full_name"] == repository
            and run["head_branch"] == "main" and run["head_sha"] == sha
            and run["event"] == "workflow_dispatch"
            and run["path"] == ".github/workflows/community-release.yml"
            and run["status"] == "completed" and run["conclusion"] == "success",
            "expected successful main community-release dispatch on this exact commit")


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def unpack(archive, directory, suffix):
    with zipfile.ZipFile(archive) as outer:
        files = [name for name in outer.namelist() if name.endswith(suffix)]
        require(len(files) == 1, "ambiguous or missing package")
        name = files[0]
        require(re.fullmatch(r"lawkb-v[a-zA-Z0-9._+-]+", name), "unexpected package name")
        package = directory / name
        with outer.open(name) as src, package.open("xb") as dst:
            shutil.copyfileobj(src, dst)
        checksum = digest(package)
        require(checksum == outer.read(name + ".sha256").decode("utf-8-sig").split()[0],
                "package checksum mismatch")
    tree = directory / "tree"
    tree.mkdir()
    if suffix.endswith(".zip"):
        with zipfile.ZipFile(package) as z:
            z.extractall(tree)
    else:
        with tarfile.open(package, "r:gz") as tar:
            tar.extractall(tree, filter="data")
    roots = list(tree.iterdir())
    require(len(roots) == 1 and (roots[0] / "release-manifest.json").is_file(),
            "expected one portable release tree")
    roots[0].rename(directory / "package")
    return name, checksum


def main():
    env = os.environ
    run_id = env["SOURCE_RUN_ID"]
    require(env["GITHUB_REF"] == "refs/heads/main" and re.fullmatch("[1-9][0-9]*", run_id),
            "main and numeric run ID required")
    sha = env["GITHUB_SHA"]
    run = json.loads(subprocess.check_output(api(f"runs/{run_id}")))
    select(run, env["GITHUB_REPOSITORY"], sha, run_id)
    prefix, suffix = {
        "win32": ("windows-portable", "-windows-x64.zip"),
        "darwin": ("macos-self-signed", "-macos-arm64.tar.gz"),
        "linux": ("linux-self-signed", "-linux-x86_64.tar.gz"),
    }[sys.platform]
    artifacts = json.loads(subprocess.check_output(api(f"runs/{run_id}/artifacts")))["artifacts"]
    selected = [a for a in artifacts if a["name"] == f"lawkb-{prefix}-{sha}" and not a["expired"]]
    require(len(selected) == 1, "expected exactly one live platform artifact")
    artifact = selected[0]
    directory = Path(".tmp/rc-profile")
    directory.mkdir(parents=True)
    archive = directory / "artifact.zip"
    with archive.open("xb") as stream:
        subprocess.run(api(f"artifacts/{artifact['id']}/zip"), stdout=stream, check=True)
    require("sha256:" + digest(archive) == artifact["digest"], "artifact checksum mismatch")
    name, checksum = unpack(archive, directory, suffix)
    supplement = Path("docs/licenses/bge-onnxruntime-1.31.0.md").read_text(encoding="utf-8")
    notices = (directory / "package/THIRD_PARTY_NOTICES.md").read_text(encoding="utf-8")
    require(supplement.strip() and supplement in notices, "missing BGE or ORT notices")
    (directory / "source.json").write_text(json.dumps({
        "bge_ort_notices_verified": True,
        "commit": sha, "source_run": run_id, "artifact_id": artifact["id"],
        "artifact_digest": artifact["digest"], "package": name, "sha256": checksum,
    }, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
