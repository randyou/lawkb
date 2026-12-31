"""Promote an approved, digest-pinned split candidate without rebuilding binaries."""
import argparse
import json
from pathlib import Path
import shutil
import tarfile
import tempfile
import zipfile

from verify_release_package import sha256_file, verify_package

REPO = Path(__file__).resolve().parents[1]
MANIFEST = "release-manifest.json"
EDITABLE = {MANIFEST, "README.md", "verify-package.py"}


def require(value, message):
    if not value:
        raise ValueError(message)


def inventory(root):
    return {p.relative_to(root).as_posix(): sha256_file(p)
            for p in root.rglob("*") if p.is_file()}


def compare(before, after):
    require(before.keys() == after.keys(), "package members changed")
    for name in before.keys() - EDITABLE:
        require(before[name] == after[name], f"payload changed: {name}")


def unpack(archive, base, dest):
    modes = {}
    zipped = archive.suffix == ".zip"
    with (zipfile.ZipFile(archive) if zipped else tarfile.open(archive, "r:gz")) as source:
        for entry in (source.infolist() if zipped else source):
            name = entry.filename if zipped else entry.name
            require(name.startswith(base + "/") and not {"", ".", ".."}.intersection(name.split("/"))
                    and ":" not in name and "\\" not in name, "unexpected archive path")
            if zipped:
                require((entry.external_attr >> 16) & 0o170000 in (0, 0o100000), "non-file ZIP entry")
            else:
                require(entry.isfile() and entry.mode in (0o644, 0o755), "invalid tar member")
            target = dest / name
            target.parent.mkdir(parents=True, exist_ok=True)
            with (source.open(entry) if zipped else source.extractfile(entry)) as src:
                with target.open("xb") as dst:
                    shutil.copyfileobj(src, dst)
            modes[name] = 0o644 if zipped else entry.mode
    return modes


def write_archive(path, root, modes):
    if path.suffix == ".zip":
        with zipfile.ZipFile(path, "x", compression=zipfile.ZIP_DEFLATED) as output:
            for name in sorted(modes):
                output.write(root / name, name)
    else:
        with tarfile.open(path, "w:gz", compresslevel=5) as output:
            for name in sorted(modes):
                entry = output.gettarinfo(str(root / name), arcname=name)
                entry.mode = modes[name]
                entry.uid = entry.gid = 0
                entry.uname = entry.gname = ""
                with (root / name).open("rb") as src:
                    output.addfile(entry, src)


def promote(archive, digest, commit, output, notes):
    require(sha256_file(archive) == digest, "candidate digest mismatch")
    base = archive.name.removesuffix(".tar.gz").removesuffix(".zip")
    require(base.startswith("lawkb-"), "invalid archive name")
    output.mkdir(parents=True, exist_ok=True)
    final = output / archive.name
    require(not final.exists(), "refusing to overwrite output")
    with tempfile.TemporaryDirectory(dir=output) as directory:
        tmp = Path(directory)
        modes = unpack(archive, base, tmp)
        root = tmp / base
        verify_package(root, mode="candidate")
        original = inventory(root)
        manifest = root / MANIFEST
        data = json.loads(manifest.read_bytes())
        pkg = data["package"]
        require(pkg["name"] == base and pkg["source_commit"] == commit, "candidate identity mismatch")
        platform = pkg["platform"].split("-")[0]
        require((platform == "windows") == (archive.suffix == ".zip"), "wrong archive type")
        pkg.update(distribution_channel="portable-split", distribution_policy="unsigned-portable-v1",
                   candidate_sha256=digest)
        decisions = {
            platform + "-code-signing": "Unsigned portable edition. No publisher signature claimed.",
            "macos-notarization": "Not notarized. Follow local security policy.",
            "offline-release-acceptance": "Limited offline and lifecycle coverage disclosed in README.md.",
            "production-embedding-model-pack": "BGE and ORT included under bundled third-party notices.",
            "split-product-candidate-acceptance": "Unsigned community edition with documented limitations.",
        }
        for item in data["unresolved_release_inputs"]:
            if item["id"] in decisions:
                item.update(status="resolved", blocking_release=False, reason=decisions[item["id"]])
            else:
                require(item["status"] == "excluded" and not item["blocking_release"], "unknown release gate")
        cmd = "bin/lawkb-" + pkg["product"] + (".exe" if platform == "windows" else "")
        if pkg["product"] == "cli":
            cmd += " --help"
        text = notes.read_text("utf8")
        require(text.startswith("# LawKB v" + pkg["version"] + " "), "notes version mismatch")
        header = f"# {base}\n\n启动命令 / Start: `{cmd}`\n\n"
        (root / "README.md").write_text(header + text, encoding="utf8", newline="\n")
        shutil.copyfile(REPO / "tools/verify_release_package.py", root / "verify-package.py")
        data["portable_sha256"] = inventory(root)
        del data["portable_sha256"][MANIFEST]
        manifest.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf8")
        current = inventory(root)
        compare(original, current)
        verify_package(root, mode="portable")
        staged = tmp / archive.name
        write_archive(staged, tmp, modes)
        check = tmp / "check"
        require(unpack(staged, base, check) == modes, "archive modes changed")
        require(inventory(check / base) == current, "archive round trip mismatch")
        verify_package(check / base, mode="portable")
        staged.rename(final)
    print(sha256_file(final), final.name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--notes", type=Path, required=True)
    parser.add_argument("--approve-unsigned", action="store_true", required=True)
    args = parser.parse_args()
    promote(args.archive, args.sha256, args.commit, args.output, args.notes)
