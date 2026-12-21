"""Run non-frozen fictional development probes against a real CLI/BGE package."""

import argparse
import csv
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest


FIXTURE_ROOT = Path(__file__).resolve().parents[1] / "tests/fixtures"
FIXTURES = {
    "wave31-development": "云杉创作社工作间守则",
    "wave32-development": "星桥档案馆服务办法",
    "wave33-development": "松屿工坊器材管理办法",
    "wave34-development": "雾湾观测站交接办法",
    "wave35-development": "汀兰模型社值班守则",
}


def probes(fixtures):
    with (fixtures / "probes.tsv").open(encoding="utf-8", newline="") as stream:
        return list(csv.DictReader(stream, delimiter="\t"))


class FixtureTest(unittest.TestCase):
    def test_probes_are_unique_and_cover_both_directions(self):
        for fixture in FIXTURES:
            with self.subTest(fixture=fixture):
                fixtures = FIXTURE_ROOT / fixture
                rows = probes(fixtures)
                for key in ("id", "query"):
                    self.assertEqual(len({row[key] for row in rows}), len(rows))
                rules = (fixtures / "club.md").read_text(encoding="utf-8")
                articles = {line[3:] for line in rules.splitlines() if line.startswith("## ")}
                self.assertEqual({row["article"] for row in rows}, articles)
                for article in articles:
                    directions = {row["expected"] for row in rows if row["article"] == article}
                    self.assertEqual(directions, {"sufficient", "insufficient"})
                for row in rows:
                    self.assertIn(row.get("require_candidate", ""), ("", "yes"))


def run(args, root):
    fixtures = FIXTURE_ROOT / args.fixtures
    package = args.package.resolve()
    suffix = ".exe" if os.name == "nt" else ""
    runtime = {"win32": "onnxruntime.dll", "darwin": "libonnxruntime.dylib",
               "linux": "libonnxruntime.so"}[sys.platform]
    cli = args.cli.resolve() if args.cli else package / "bin" / ("lawkb-cli" + suffix)
    policy = args.policy.resolve() if args.policy else package / "config/evidence-policy.json"
    env = {k: v for k, v in os.environ.items() if not k.startswith("LAWKB_")}
    env["LAWKB_WORKER_BIN"] = str(package / "bin" / ("lawkb-worker" + suffix))
    env["ORT_DYLIB_PATH"] = str(package / "bin" / runtime)
    env["LAWKB_CONFIG_DIR"] = str(root / "config")

    def invoke(*command):
        result = subprocess.run(
            [cli, "--workspace", root / "workspace", "--embedding-pack",
             package / "models/embedding", "--evidence-policy", policy, *command],
            env=env, cwd=root, capture_output=True, timeout=120,
        )
        if result.returncode:
            raise RuntimeError(result.stderr.decode("utf-8", "replace")[-1000:])
        if command[0] in ("index", "search"):
            return json.loads(result.stdout)

    invoke("init")
    invoke("import", fixtures / "club.md", "--title", FIXTURES[args.fixtures],
           "--kind", "regulation",
           "--source-id", "fictional-" + args.fixtures.split("-")[0],
           "--external-version-id", "1",
           "--status", "effective", "--effective-from", "2020-01-01",
           "--jurisdiction", "cn", "--tag", "cn", "--index")
    fingerprint = invoke("index", "status")["embedding_fingerprint"]
    if not (fingerprint.startswith("BAAI/bge-small-zh-v1.5@") and fingerprint.endswith(":512")):
        raise RuntimeError(f"Expected BGE 512, received {fingerprint}")

    rows = []
    for case in probes(fixtures):
        result = invoke("search", case["query"], "--limit", "5", "--json", "--explain",
                        "--authority", "effective", "--as-of", "2026-12-21",
                        "--jurisdiction", "cn")
        if result["mode"] != "hybrid":
            raise RuntimeError(f"Unexpected mode: {result['mode']}")
        actual = result["evidence_status"]
        titles = [hit["title"] for hit in result["hits"]]
        rank = titles.index(case["article"]) + 1 if case["article"] in titles else None
        passed = actual == case["expected"]
        if actual == "sufficient":
            passed = passed and rank == 1
        if case.get("require_candidate") == "yes":
            passed = passed and rank is not None
        rows.append(dict(case, actual=actual, rank=rank, passed=passed))
    return dict(embedding_fingerprint=fingerprint, results=rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--package", required=True, type=Path)
    parser.add_argument("--fixtures", choices=FIXTURES, default="wave31-development")
    parser.add_argument("--cli", type=Path, help="Override the packaged CLI executable")
    parser.add_argument("--policy", type=Path, help="Override the packaged policy JSON")
    parser.add_argument("--output", type=Path, help="Optional JSON report")
    args = parser.parse_args()
    with TemporaryDirectory(prefix=f"lawkb-{args.fixtures}-") as root:
        report = run(args, Path(root))
    if args.output:
        args.output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n",
                               encoding="utf-8")
    for target in ("sufficient", "insufficient"):
        cases = [r for r in report["results"] if r["expected"] == target]
        failed = [r["id"] for r in cases if not r["passed"]]
        print(f"{target}: {len(cases) - len(failed)}/{len(cases)}; failed: {', '.join(failed)}")
    return int(any(not case["passed"] for case in report["results"]))


if __name__ == "__main__":
    sys.exit(main())
