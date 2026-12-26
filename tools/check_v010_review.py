"""Verify the frozen AI review and reproduce its post-review comparison.

Run from the repository root. No engine results are used as legal judgments.
"""
import csv
import hashlib
import json
from collections import Counter
from pathlib import Path

EVAL = Path("reports/eval")
REVIEW = EVAL / "v0.1.0-auto-review.csv"
FROZEN = "a1e8f217f6726c56ce83cb2743fc520e5e3876cf0e02f7e7a5696a19fc05c92f"


def rows(name):
    with (EVAL / name).open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.reader(stream))[1:]


def digest(path):
    return hashlib.sha256(path.read_bytes().replace(b"\r\n", b"\n")).hexdigest()


def require(ok, message):
    if not ok:
        raise ValueError(message)


def compare():
    require(digest(REVIEW) == FROZEN, "first-pass review changed")
    blind = rows("rc1-review-483.csv")
    opinions = rows(REVIEW.name)
    key = rows("rc1-review-key.csv")
    mapping = dict(key)
    require(len(blind) == len(opinions) == len(mapping) == len(key) == 483, "row count")
    groups = json.loads((EVAL / "rc1-review-sources.json").read_bytes())
    hashes = json.loads((EVAL / "wave44-evidence.json").read_bytes())["results"]
    files = {digest(p): p for p in Path("tests/fixtures").rglob("queries.jsonl")}
    index = {}
    for group, record in hashes.items():
        for line in files[record["query_sha256"]].read_text(encoding="utf-8").splitlines():
            item = json.loads(line)
            k = (group, item["query_id"])
            require(k not in index, "duplicate question")
            index[k] = item
    result = []
    for initial, review in zip(blind, opinions, strict=True):
        rid, query, date, group, decision, cite = review[:6]
        require(review[:4] == initial[:4] and not any(initial[4:]), rid)
        require(decision in {"可回答", "应拒答", "存疑"} and all(review[5:11]), rid)
        if review[11]:
            require(any(f["sha256"] == review[11] and Path(f["path"]).stem in cite
                        for f in groups[group]["files"]), rid)
        else:
            require(review[10] in {"虚构", "越域"}, rid)
        item = index.pop((group, mapping.pop(rid)))
        require(item["query"] == query and item["as_of"] == date, rid)
        refs = item["expected_refs"]
        label = "应拒答" if item["expect_empty"] else "可回答"
        require(bool(refs) == (label == "可回答"), rid)
        match = any(Path(t["path"]).stem in cite and t["unit_key"] in cite for t in refs)
        status = "一致"
        if decision != label:
            status = "判断待议"
        elif refs and not match:
            status = "条款差异"
        result.append([rid, item["query_id"], decision, label, status,
                       "、".join(Path(t["path"]).stem + t["unit_key"] for t in refs), cite])
    require(not mapping and not index, "unmatched questions")
    return result


if __name__ == "__main__":
    result = compare()
    require(result == rows("v0.1.0-review-comparison.csv"), "comparison changed")
    print(dict(Counter(r[4] for r in result)))
