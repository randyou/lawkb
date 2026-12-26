"""Verify the selected RC assets and their notices. Never grants legal approval."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import tarfile
import zipfile

from prepare_linux_release_resources import BGE_FILES, BGE_REVISION, embedding_manifest

ROOT = Path(__file__).resolve().parents[1]
NOTICES = {
    "bge-onnxruntime-1.31.0.md": "3229354997138c92b9070fda0f6e9ca45c8825e57349bb5c32dcecb878fda427",
    "bge-provenance.md": "2764e1ab505da3c31856c88cd15eca5cebc3bbe9583dfdc237ede2547f489e71",
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def reviewed_texts():
    texts = []
    for name, expected in NOTICES.items():
        text = (ROOT / "docs/licenses" / name).read_text(encoding="utf8")
        require(sha(text.encode()) == expected, f"unreviewed notice change: {name}")
        texts.append(text)
    return texts


def verify_notices(path):
    content = path.read_text(encoding="utf-8-sig")
    for name, text in zip(NOTICES, reviewed_texts()):
        require(content.count(text) == 1, f"missing, truncated or repeated notice: {name}")


def verify_package_inputs(root):
    pack = root / "models/embedding"
    manifest = json.loads((pack / "embedding-pack.json").read_text(encoding="utf8"))
    require(manifest == embedding_manifest(), "unexpected embedding manifest")
    for item in BGE_FILES:
        path = pack / item.local_name
        require(path.stat().st_size == item.size and sha(path.read_bytes()) == item.sha256,
                f"unreviewed BGE input: {item.local_name}")
    meta = json.loads((root / "release-manifest.json").read_text(encoding="utf-8-sig"))
    platform, = meta["platforms"]
    target = platform["id"]
    require(target in {"windows-x86_64", "linux-x86_64", "macos-arm64"}, "unreviewed target")
    baseline = ROOT / "release/community.6" / f"manifest.{target}.json"
    def runtime(doc):
        entry, = [c for c in doc["components"] if c["id"] == "onnxruntime-cpu"]
        return entry["artifact"], entry["size"], entry["sha256"]
    artifact, size, expected = runtime(json.loads(baseline.read_text(encoding="utf8")))
    require(runtime(meta) == (artifact, size, expected), "unreviewed runtime manifest")
    path = root / artifact
    require(path.stat().st_size == size and sha(path.read_bytes()) == expected, "runtime mismatch")
    verify_notices(root / "THIRD_PARTY_NOTICES.md")


def verify_vocabulary(tokenizer, vocab):
    mapping = tokenizer["model"]["vocab"]
    require(len(mapping) == 21128 and sorted(mapping.values()) == list(range(21128)),
            "invalid vocabulary IDs")
    actual = ("\n".join(sorted(mapping, key=mapping.get)) + "\n").encode()
    require(actual == vocab and sha(actual) ==
            "45bbac6b341c319adc98a532532882e91a9cefc0329aa57bac9ae761c27b291c",
            "vocabulary mismatch")
    return sha(actual)


def audit_archives(directory):
    import prepare_linux_release_resources as linux
    import prepare_macos_release_resources as mac
    import prepare_windows_release_resources as windows

    release = json.loads((directory / "ort.json").read_bytes())
    require(release["tag_name"] == "v1.31.0", "unexpected runtime release")
    for target, name, expected, suffix in [
        ("windows-x86_64", windows.ORT_NAME + ".zip", windows.ORT_SHA256, "/lib/onnxruntime.dll"),
        ("linux-x86_64", linux.ORT_ARCHIVE_NAME, linux.ORT_ARCHIVE_SHA256, linux.ORT_MEMBER_SUFFIX),
        ("macos-arm64", mac.ORT_ARCHIVE_NAME, mac.ORT_ARCHIVE_SHA256, mac.ORT_MEMBER_SUFFIX),
    ]:
        archive = directory / name
        asset, = [a for a in release["assets"] if a["name"] == name]
        require(asset["digest"] == "sha256:" + expected and sha(archive.read_bytes()) == expected,
                f"unexpected release archive: {name}")
        is_zip = name.endswith(".zip")
        with (zipfile.ZipFile(archive) if is_zip else tarfile.open(archive)) as package:
            names = package.namelist() if is_zip else [m.name for m in package if m.isfile()]

            def member(ending):
                path, = [n for n in names if n.endswith(ending)]
                return package.read(path) if is_zip else package.extractfile(path).read()

            require(member("/GIT_COMMIT_ID").decode().strip() ==
                    "402979ac1bef89dcd55add41eaa7277c407599eb", "runtime source changed")
            for text in ("LICENSE", "ThirdPartyNotices.txt"):
                supplied = member("/" + text).decode().replace("\r\n", "\n")
                require(supplied == (directory / ("ort-" + text)).read_text(encoding="utf8"),
                        f"runtime notice mismatch: {name}/{text}")
            root = ROOT / "release/community.6"
            manifest = json.loads((root / f"manifest.{target}.json").read_bytes())
            runtime, = [x for x in manifest["components"] if x["id"] == "onnxruntime-cpu"]
            require(sha(member(suffix)) == runtime["sha256"], "binary mismatch")
            pack, = [x for x in manifest["components"] if x["id"] == "semantic-embedding-pack"]
            canonical = json.dumps(embedding_manifest(), indent=2, ensure_ascii=False) + "\n"
            require(sha(canonical.encode()) == pack["sha256"], "embedding pack mismatch")


def audit_sources(directory):
    inputs = json.loads((ROOT / "reports/acceptance/rc1-license-inputs.json").read_bytes())
    for filename, entry in inputs.items():
        # The release and repository API responses contain changing counters.
        # Compare their identifying fields below rather than pinning the counters.
        if entry["sha256"] is not None:
            require(sha((directory / filename).read_bytes()) == entry["sha256"],
                    f"changed source input: {filename}")

    def data(name):
        return (directory / name).read_bytes()
    def doc(name):
        return json.loads(data(name))
    revisions = {"baai": "7999e1d3359715c523056ef9478215996d62a620",
                 "qdrant": BGE_REVISION, "bert": "8f23c25b06e129b6c986331a13d8d025a92cf0ea"}
    repos = {"baai": "BAAI/bge-small-zh-v1.5", "qdrant": "Qdrant/bge-small-zh-v1.5",
             "bert": "google-bert/bert-base-chinese"}
    for key, revision in revisions.items():
        meta = doc(key + ".json")
        license_id = "apache-2.0" if key == "bert" else "mit"
        require(meta["id"] == repos[key] and meta["sha"] == revision
                and meta["cardData"]["license"] == license_id,
                f"wrong revision or license: {key}")
        require(re.search(r"(?mi)^license:\s*" + re.escape(license_id) + r"\s*$",
                          data(key + "-README.md").decode()), "model card mismatch")
        require(not any(re.match(r"(?i)^(license|notice|copying)(\.|$)",
                                 Path(x["rfilename"]).name) for x in meta["siblings"]),
                "additional upstream notice requires review")
        verify_vocabulary(doc(key + "-tokenizer.json"), data(key + "-vocab.txt"))
    exported, = [x for x in doc("qdrant.json")["siblings"] if x["rfilename"] == "model_optimized.onnx"]
    for item in BGE_FILES:
        if item.remote_name == "model_optimized.onnx":
            require(exported["lfs"]["sha256"] == item.sha256 and exported["size"] == item.size,
                    "export mismatch")
        else:
            content = data("qdrant-" + item.remote_name)
            require(sha(content) == item.sha256, item.remote_name)
            if item.remote_name != "config.json":
                require(content == data("baai-" + item.remote_name), "tokenizer difference")
    base, converted = doc("baai-config.json"), doc("qdrant-config.json")
    require({k for k in set(base) | set(converted) if base.get(k) != converted.get(k)}
            == {"transformers_version", "_name_or_path"}, "configuration difference")
    original, extra = reviewed_texts()
    for text, names in [(original, ["ort-LICENSE", "ort-ThirdPartyNotices.txt"]),
                        (extra, ["flag-LICENSE", "apache.txt"])]:
        blocks = re.findall(r"~~~~text\n(.*?)~~~~", text, re.S)[-2:]
        require(len(blocks) == 2, "missing license blocks")
        for block, name in zip(blocks, names):
            require(block.rstrip("\n") == data(name).decode().replace("\r\n", "\n").rstrip("\n"),
                    f"changed legal text: {name}")
    for name, expected in {
        "eigen.zip": "6a60d76351f97132669daeeb721d6bf14b008101883ad2d687a3201c5c461eb0",
        "s390x-build.patch": "6d41f4504f665bc591336c668a1aa16ffc5e0f02fe9c2f9c46c6f5660b54c849",
        "s390x-build-werror.patch": "a1a7b0ca8382cb00542587b6bc725f59abd59ad5bb491825f7876ad6e344ef0b",
    }.items():
        require(sha(data(name)) == expected, f"source mismatch: {name}")
    require(hashlib.sha1(data("eigen.zip")).hexdigest() in data("ort-deps.txt").decode(),
            "Eigen does not match the ORT dependency list")
    for patch in ("s390x-build.patch", "s390x-build-werror.patch"):
        require(patch in data("ort-eigen.cmake").decode(), "missing patch reference")


def bundle_eigen_sources(directory, output):
    """Preserve the exact, reviewed Eigen inputs without including model assets."""
    inputs = json.loads((ROOT / "reports/acceptance/rc1-license-inputs.json").read_bytes())
    names = ("eigen.zip", "s390x-build.patch", "s390x-build-werror.patch",
             "ort-deps.txt", "ort-eigen.cmake", "ort-LICENSE", "ort-ThirdPartyNotices.txt")
    files = {name: (directory / name).read_bytes() for name in names}
    for name, data in files.items():
        require(sha(data) == inputs[name]["sha256"], f"source mismatch: {name}")
    files["sources.json"] = (json.dumps({n: inputs[n] for n in names}, indent=2) + "\n").encode()
    files["README.txt"] = b"""Eigen source inputs for ONNX Runtime 1.31.0 CPU
Check SHA-256 values in sources.json. Extract eigen.zip, preserve its COPYING
files and apply the Microsoft patches from the extracted Eigen source root.
Replace /path/to with the directory containing this README.

patch --binary --ignore-whitespace -p1 < /path/to/s390x-build.patch
patch --binary --ignore-whitespace -p1 < /path/to/s390x-build-werror.patch

See ort-eigen.cmake and ort-deps.txt for the original dependency recipe.
This archive covers Eigen only. It is not an ONNX Runtime source distribution.
"""
    with zipfile.ZipFile(output, "x") as archive:
        for name, data in files.items():
            entry = zipfile.ZipInfo(name)
            entry.create_system = 3
            entry.external_attr = 0o100644 << 16
            archive.writestr(entry, data)
    print(f"{sha(output.read_bytes())}  {output.name}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--package", type=Path)
    parser.add_argument("--notices", type=Path)
    parser.add_argument("--sources", type=Path)
    parser.add_argument("--eigen-bundle", type=Path, help="save verified sources to a new ZIP")
    args = parser.parse_args()
    if args.eigen_bundle and not args.sources:
        parser.error("--eigen-bundle requires --sources")
    if not any(vars(args).values()):
        parser.error("supply --package, --notices or --sources")
    if args.sources:
        audit_sources(args.sources)
        audit_archives(args.sources)
    if args.package:
        verify_package_inputs(args.package)
    if args.notices:
        verify_notices(args.notices)
    if args.eigen_bundle:
        bundle_eigen_sources(args.sources, args.eigen_bundle)
    print("Selected resource checks passed. Redistribution approval remains separate.")
