"""Build a separate acceptance inventory from downloaded rc-offline evidence.

Run from the repository root after confirming the named run succeeded.
The immutable manifests inside the packages are never edited.
"""
import argparse
import hashlib
import json
from pathlib import Path

from check_release_manifest import validate_manifest

PLATFORMS = {"Windows": "windows-x86_64", "Linux": "linux-x86_64", "macOS": "macos-arm64"}
SERIES = {
    "community.6": (("rc1-hosted-profile", "rc1-community6-profile"),
                    ("0.1.0-community.5", "0.1.0-community.6")),
    "rc.1": (("rc1-community7-profile", "rc1-profile"), ("0.1.0-community.7", "0.1.0-rc.1")),
    "0.1.0": (("rc1-profile", "v0.1.0-profile"), ("0.1.0-rc.1", "0.1.0")),
}
MODEL_GATE = "production-embedding-model-pack"
OFFLINE_GATES = {"offline-release-acceptance", "linux-macos-release-validation"}
PACKAGED = {"lawkb-cli", "lawkb-worker", "lawkb-desktop", "evidence-policy",
            "semantic-embedding-pack", "onnxruntime-cpu"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def verify_drill(record):
    before = record["before"]
    require(before == record["upgraded"] == record["restored"]
            and before["records"] == 5 and before["mode"] == "hybrid"
            and before["evidence"] == "sufficient" and record["objects_verified"] > 0
            and record["schemas"] == [4, 4], "incomplete or inconsistent recovery")
    for key in ("candidate_recovery", "candidate_rejections",
                "corrupt_backup_rejected", "overwrite_rejected"):
        require(record[key] is True, f"missing {key}")


def assemble(folder, host, run, commit, series="community.6"):
    profiles, versions = SERIES[series]
    record = read(folder / "drill.json")
    require(record["platform"] == host and record["run_id"] == run and record["commit"] == commit,
            "unexpected workflow evidence")
    verify_drill(record)
    require(len(record["sources"]) == len(profiles), "unexpected archive count")
    for i, name in enumerate(profiles):
        ref = read(Path("reports/acceptance") / (name + ".json"))[host]
        source = record["sources"][i]
        require(source == ref["source"] and source["bge_ort_notices_verified"] is True,
                "wrong build or missing notices")
        metrics = ref["metrics"]
        slot = name if series == "community.6" else ("previous", "candidate")[i]
        path = folder / (slot + ".json")
        require(hashlib.sha256(path.read_bytes()).hexdigest() == metrics["manifest_sha256"]
                and record["before"]["fingerprint"] == metrics["embedding_fingerprint"],
                "wrong package manifest or model")
        manifest = read(path)
        require(manifest["package"]["version"] == versions[i], "wrong version")
    if host == "Windows":
        profiles = read(folder / "profiles.json")
        require({p["Name"] for p in profiles if p["Enabled"] == 1} == {"Domain", "Private", "Public"},
                "inactive firewall profile")
        record["firewall_profiles"] = profiles
    else:
        marker = (folder / "native.txt").read_text(encoding="utf-8").strip()
        expected = {"Linux": "deb install upgrade downgrade smoke remove",
                    "macOS": "dmg install replace rollback codesign cli-help"}
        require(marker == expected[host], "missing installer checks")
        record["native"] = marker

    platform, = manifest["platforms"]
    require(platform["id"] == PLATFORMS[host], "wrong platform")
    require(PACKAGED <= {x["id"] for x in manifest["components"]
                         if x["artifact"] and x["status"] == "verified"}, "missing component")
    platform.update(status="verified", evidence=f"rc-offline {run}, {host}, schema 4, portable CLI")
    gates = {x["id"]: x for x in manifest["unresolved_release_inputs"]}
    require(gates[MODEL_GATE]["blocking_release"] and gates[MODEL_GATE]["status"] == "pending",
            "redistribution still requires an independent decision")
    gate, = OFFLINE_GATES.intersection(gates)
    gates[gate].update(status="resolved", blocking_release=False,
                       reason=f"Hosted offline install, {versions[0]} to {versions[1]} to {versions[0]} rollback and recovery, run {run}. "
                              "Limited to community portable packages and schema 4.")
    manifest["acceptance"] = {"scope": f"internal {series} only", "run_id": run,
                              "source": source, "original_manifest_sha256": metrics["manifest_sha256"]}
    errors, _ = validate_manifest(manifest, mode="release")
    require(errors == [f"unresolved input {MODEL_GATE}: pending"], str(errors))
    return manifest, record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifacts", type=Path)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--run", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--series", choices=SERIES, default="community.6")
    args = parser.parse_args()
    results = {}
    for host, target in PLATFORMS.items():
        folder = args.artifacts / f"offline-{host}-{args.commit}"
        results[target] = assemble(folder, host, args.run, args.commit, args.series)
    require(len({r["before"]["fingerprint"] for _, r in results.values()}) == 1,
            "model drift between platforms")
    args.output.mkdir(parents=True, exist_ok=False)
    for target, (manifest, record) in results.items():
        for prefix, value in (("manifest", manifest), ("drill", record)):
            path = args.output / f"{prefix}.{target}.json"
            path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n",
                            encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
