"""Stage the exact accepted LawKB 0.1.0 assets. Never execute downloaded files."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import zipfile

REPO = "randyou/lawkb"
BUILD = "df1deb594ce7dbe3bc0226a523dd8090b8f97ebf"
RUN = 51987091399
TAG = "v0.1.0"
ROOT = Path(".tmp/promote-v010")
DEST = ROOT / "assets"


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def api(path, *args):
    return ["gh", "api", f"repos/{REPO}/{path}", *args]


def get(path):
    return json.loads(subprocess.check_output(api(path)))


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def inventory():
    record = json.loads(Path("reports/acceptance/v0.1.0-attachments.json").read_bytes())
    require(record["commit"] == BUILD and record["run"] == RUN and
            record["version"] == "0.1.0", "wrong build")
    names = record["release_files"]
    require(len(names) == 21 and "SHA256SUMS" in names and
            "linux-deb-lifecycle.json" not in names, "wrong public set")
    return record


def stage(record, folder, dest):
    dest.mkdir(parents=True, exist_ok=False)
    expected = record["release_files"]
    for key, meta in record["artifacts"].items():
        archive = folder / (key + ".zip")
        require("sha256:" + digest(archive) == meta["digest"], key)
        with zipfile.ZipFile(archive) as z:
            for entry in z.infolist():
                name = Path(entry.filename).name
                if entry.is_dir() or name not in expected:
                    continue
                require(meta["files"].get(entry.filename) == expected[name], name)
                target = dest / name
                with z.open(entry) as src, target.open("xb") as out:
                    shutil.copyfileobj(src, out)
                require(digest(target) == expected[name], name)
    require({p.name for p in dest.iterdir()} == set(expected), "missing release file")


def fetch(record):
    run = get(f"actions/runs/{RUN}")
    require(run["head_sha"] == BUILD and run["conclusion"] == "success"
            and run["path"] == ".github/workflows/community-release.yml"
            and run["head_branch"] == "main", "unexpected source run")
    artifacts = get(f"actions/runs/{RUN}/artifacts")["artifacts"]
    ROOT.mkdir(parents=True, exist_ok=False)
    for key, meta in record["artifacts"].items():
        item, = [a for a in artifacts if a["id"] == meta["id"]]
        require(not item["expired"] and item["digest"] == meta["digest"], key)
        with (ROOT / (key + ".zip")).open("xb") as out:
            subprocess.run(api(f"actions/artifacts/{item['id']}/zip"), stdout=out, check=True)
    stage(record, ROOT, DEST)


def release_assets(release_id, record):
    items = get(f"releases/{release_id}/assets?per_page=100")
    expected = record["release_files"]
    require(len(items) == len(expected) and {a["name"] for a in items} == set(expected),
            "wrong release file list")
    for asset in items:
        name = asset["name"]
        require(asset["state"] == "uploaded" and asset["digest"] == "sha256:" + expected[name]
                and asset["size"] == (DEST / name).stat().st_size, name)
    return items


def publish(record):
    require(not any(t["ref"] == f"refs/tags/{TAG}" for t in get(f"git/matching-refs/tags/{TAG}")),
            "tag already exists")
    require(not any(r["tag_name"] == TAG for r in get("releases?per_page=100")),
            "release already exists")
    notes = Path("docs/release-notes-v0.1.0.md").read_text(encoding="utf8")
    notes = notes.replace("](../", f"](https://github.com/{REPO}/blob/main/")
    notes = notes.replace("](community-release-policy.md)",
                          f"](https://github.com/{REPO}/blob/{BUILD}/docs/community-release-policy.md)")
    draft = json.loads(subprocess.check_output(api("releases", "--input", "-"), input=json.dumps({
        "target_commitish": BUILD, "draft": True, "prerelease": False,
        "tag_name": TAG, "name": "LawKB v0.1.0 · 社区版", "body": notes
    }).encode()))
    rid = draft["id"]
    require(draft["draft"] and draft["target_commitish"] == BUILD, "wrong draft")
    print("Draft", rid, flush=True)
    subprocess.run(["gh", "release", "upload", TAG, "--repo", REPO,
                    *map(str, sorted(DEST.iterdir()))], check=True)
    release_assets(rid, record)
    public = json.loads(subprocess.check_output(api(f"releases/{rid}", "-X", "PATCH",
                                               "-F", "draft=false", "-f", "make_latest=true")))
    require(not public["draft"] and not public["prerelease"] and public["tag_name"] == TAG,
            "unexpected release state")
    require(get(f"commits/{TAG}")["sha"] == BUILD, "wrong tag")
    for item in release_assets(rid, record):
        file = ROOT / "download"
        with file.open("wb") as out:
            subprocess.run(api(f"releases/assets/{item['id']}", "-H", "Accept: application/octet-stream"),
                           stdout=out, check=True)
        require(digest(file) == record["release_files"][item["name"]], item["name"])
    print(public["html_url"], "21 public files verified")


if __name__ == "__main__":
    data = inventory()
    if sys.argv[1:] == ["fetch"]:
        fetch(data)
    elif sys.argv[1:] == ["publish"]:
        publish(data)
    else:
        raise SystemExit("expected fetch or publish")
