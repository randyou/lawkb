"""Exercise hosted community.2 -> community.3 -> community.2 on disposable data."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

FIXTURE = Path(__file__).resolve().parents[1] / "tests/fixtures/windows-clean-profile"
OLD = "c4f32942457c46b508785ab922fd1ce49fec16b5c0507233847fe15cbfe2d0b3"
NEW = "f7bc7cfbfe67c8a40f5490031fe3f72b783812298e33755361d1015d76c8506d"
HASH = "local-hash-char-ngram-v1:256"
BGE = "BAAI/bge-small-zh-v1.5@1.0.0-qdrant-46fbe35f:fastembed-8.0.0-ort-dynamic-cpu:aa8a96c766c6:512"


def check(condition, message):
    if not condition:
        raise RuntimeError(message)


def unpack(archive, target, expected):
    with archive.open("rb") as stream:
        check(hashlib.file_digest(stream, "sha256").hexdigest() == expected,
              f"unexpected hosted archive: {archive.name}")
    with zipfile.ZipFile(archive) as package:
        package.extractall(target)
    cli, = target.glob("*/bin/lawkb-cli.exe")
    return cli


def drill(root, previous, candidate):
    old = unpack(previous, root / "previous", OLD)
    new = unpack(candidate, root / "candidate", NEW)
    env = {k: os.environ[k] for k in ("SYSTEMROOT", "WINDIR", "COMSPEC")}
    env["PATH"] = os.pathsep.join([str(Path(env["SYSTEMROOT"]) / "System32"), env["SYSTEMROOT"]])
    for name in ("TEMP", "TMP", "USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA"):
        (root / name).mkdir()
        env[name] = str(root / name)

    return {"previous_zip": OLD, "candidate_zip": NEW,
            **exercise(root, old, new, env, HASH)}


def exercise(root, old, new, env, previous_fingerprint, *, recover=False):
    """Exercise a side-by-side upgrade without changing the original workspace."""
    def run(cli, workspace, *args, reject=None):
        result = subprocess.run(
            [cli, "--workspace", root / workspace, *args], cwd=root, env=env,
            capture_output=True, encoding="utf-8", timeout=180,
        )
        if reject:
            check(result.returncode != 0 and reject in result.stderr,
                  f"expected rejection {reject}: {result.stderr}")
            return
        check(result.returncode == 0, f"{args[0]}: {result.stderr}")
        return result.stdout

    query = (FIXTURE / "query.txt").read_text(encoding="utf-8-sig").strip()
    phrase = (FIXTURE / "expected-phrase.txt").read_text(encoding="utf-8-sig").strip()
    source = root / "source.md"
    shutil.copyfile(FIXTURE / "labour-contract-law.md", source)
    run(old, "original", "init")
    run(old, "original", "import", source, "--title", "Rollback fixture",
        "--kind", "regulation", "--source-id", "rollback", "--status", "effective",
        "--external-version-id", "2026-12-19", "--effective-from", "2020-01-01",
        "--effective-to", "2099-12-31", "--jurisdiction", "cn", "--tag", "cn", "--index")

    def probe(cli, workspace, fingerprint):
        status = json.loads(run(cli, workspace, "index", "status"))
        check(status["status"] == "active" and status["expected_items"] == 5 and
              status["embedding_fingerprint"] == fingerprint, f"{workspace} unexpected index")
        result = json.loads(run(cli, workspace, "search", query, "--limit", "5", "--json",
                                "--authority", "effective", "--as-of", "2026-12-19",
                                "--jurisdiction", "cn", "--source-id", "rollback"))
        hits = result["hits"]
        check(result["mode"] == "hybrid" and result["evidence_status"] == "sufficient"
              and phrase in hits[0]["excerpt"], f"{workspace} search failed")
        if fingerprint == BGE:
            check(hits[0].get("dense_similarity") is not None, "missing dense match")
        records = {h["block_id"]: json.loads(run(cli, workspace, "show", h["block_id"], "--json"))
                   for h in hits}
        check(len(records) == 5, f"{workspace} missing authoritative records")
        return {
            "fingerprint": fingerprint, "revision": status["library_revision"],
            "authority_sha256": hashlib.sha256(json.dumps(records, sort_keys=True).encode()).hexdigest(),
            "first_block": hits[0]["block_id"], "mode": result["mode"],
            "evidence": result["evidence_status"], "records": len(records),
        }

    before = probe(old, "original", previous_fingerprint)
    backup = root / "before"
    manifest = json.loads(run(old, "original", "backup", "create", backup))["manifest"]
    check("index" in manifest["excluded"] and manifest["objects"], "invalid backup manifest")
    run(new, "upgraded", "backup", "restore", backup)
    run(new, "upgraded", "index", "rebuild")
    upgraded = probe(new, "upgraded", BGE)
    after = json.loads(run(new, "upgraded", "backup", "create", root / "after"))["manifest"]
    check(after["objects"] == manifest["objects"], "source objects changed")

    damaged = root / "damaged"
    shutil.copytree(backup, damaged)
    with (damaged / "library.sqlite3").open("ab") as stream:
        stream.write(b"corrupt")
    run(old, "invalid", "backup", "restore", damaged, reject="backup database checksum or size mismatch")
    check(not (root / "invalid").exists(), "damaged backup published a workspace")
    run(old, "upgraded", "backup", "restore", backup, reject="restore destination already exists")
    check(probe(new, "upgraded", BGE) == upgraded, "failed restore changed upgraded data")

    recovery = {}
    if recover:
        run(new, "recovered", "backup", "restore", root / "after")
        run(new, "recovered", "index", "rebuild")
        check(probe(new, "recovered", BGE) == upgraded, "candidate recovery mismatch")
        run(new, "invalid-new", "backup", "restore", damaged,
            reject="backup database checksum or size mismatch")
        check(not (root / "invalid-new").exists(), "damaged backup was restored")
        run(new, "original", "backup", "restore", root / "after",
            reject="restore destination already exists")
        recovery = {"candidate_recovery": True, "candidate_rejections": True}
    run(old, "rolled-back", "backup", "restore", backup)
    run(old, "rolled-back", "index", "rebuild")
    restored = probe(old, "rolled-back", previous_fingerprint)
    check(before == restored == probe(old, "original", previous_fingerprint), "rollback changed original results")
    check({**upgraded, "fingerprint": previous_fingerprint} == before, "upgrade changed authoritative results")
    return {**recovery, "before": before,
            "upgraded": upgraded, "restored": restored, "objects": manifest["objects"],
            "schemas": [manifest["schema_version"], after["schema_version"]],
            "corrupt_backup_rejected": True, "overwrite_rejected": True}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("previous", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="lawkb-rollback-") as directory:
        print(json.dumps(drill(Path(directory), args.previous, args.candidate), indent=2))
