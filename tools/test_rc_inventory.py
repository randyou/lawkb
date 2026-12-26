import copy
import unittest
from pathlib import Path

import rc_inventory as rc


class OfflineEvidenceTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = Path(__file__).resolve().parents[1] / "release/community.6"

    def test_inventory_matches_drill_and_keeps_model_gate(self):
        for series, (names, versions) in rc.SERIES.items():
            folder = self.folder.parent / ("0.1.0-rc.1" if series == "rc.1" else series)
            for platform in rc.PLATFORMS.values():
                with self.subTest(series=series, platform=platform):
                    manifest = rc.read(folder / f"manifest.{platform}.json")
                    record = rc.read(folder / f"drill.{platform}.json")
                    rc.verify_drill(record)
                    self.assertEqual(manifest["package"]["version"], versions[1])
                    for ref, name in zip(record["sources"], names, strict=True):
                        profile = folder.parents[1] / "reports/acceptance" / (name + ".json")
                        self.assertEqual(ref, rc.read(profile)[record["platform"]]["source"])
                    self.assertEqual(manifest["acceptance"]["source"], record["sources"][1])
                    self.assertEqual(manifest["acceptance"]["run_id"], record["run_id"])
                    self.assertEqual(manifest["platforms"][0]["id"], platform)
                    self.assertEqual(rc.PLATFORMS[record["platform"]], platform)
                    packaged = {x["id"] for x in manifest["components"]
                                if x["artifact"] and x["status"] == "verified"}
                    self.assertTrue(rc.PACKAGED <= packaged)
                    errors, _ = rc.validate_manifest(manifest, mode="release")
                    self.assertEqual(errors, ["unresolved input production-embedding-model-pack: pending"])

    def test_reject_partial_recovery_and_changed_records(self):
        original = rc.read(self.folder / "drill.windows-x86_64.json")
        for key in ("candidate_recovery", "candidate_rejections",
                    "overwrite_rejected", "corrupt_backup_rejected"):
            with self.subTest(key=key), self.assertRaises(ValueError):
                rc.verify_drill({**original, key: False})
        for key in ("authority_sha256", "revision", "first_block", "fingerprint"):
            record = copy.deepcopy(original)
            record["restored"][key] = "changed"
            with self.subTest(key=key), self.assertRaises(ValueError):
                rc.verify_drill(record)
        with self.assertRaises(ValueError):
            rc.verify_drill({**original, "schemas": [4, 5]})

    def test_stable_profile_requires_matching_main_dispatch(self):
        from rc_offline import checked_profile
        repo = {"full_name": "owner/project"}
        run = dict(id=123, head_sha="abc", repository=repo, head_repository=repo,
                   path=".github/workflows/rc-profile.yml", head_branch="main",
                   event="workflow_dispatch", status="completed", conclusion="success")
        checked_profile(run, "owner/project", "abc", "123")
        for key, value in dict(id=124, head_sha="other", head_branch="other",
                               head_repository={"full_name": "fork/project"},
                               path="other", event="push", status="waiting",
                               conclusion="failure").items():
            with self.subTest(key=key), self.assertRaises(ValueError):
                checked_profile({**run, key: value}, "owner/project", "abc", "123")
