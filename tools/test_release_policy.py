from __future__ import annotations

from pathlib import Path
import sys
import unittest

TOOLS = Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS))

import release_policy  # noqa: E402
import verify_release_package  # noqa: E402


class CommunityReleasePolicyTests(unittest.TestCase):
    def test_policy_matches_the_user_approved_distribution_model(self):
        policy = release_policy.policy_summary()
        self.assertEqual(policy["id"], "community-self-signed-v1")
        platforms = policy["platforms"]
        self.assertEqual(platforms["windows-x86_64"]["artifact"], "portable-zip")
        self.assertEqual(platforms["windows-x86_64"]["installer"], "not-published")
        self.assertEqual(
            platforms["macos"]["signature"],
            "self-signed-community-release",
        )
        self.assertEqual(platforms["macos"]["notarization"], "not-required")
        self.assertEqual(
            platforms["linux-x86_64"]["signature"],
            "self-signed-openpgp-detached",
        )
        self.assertFalse(platforms["linux-x86_64"]["public_trust"])

    def test_verifier_bundle_constants_match_shared_policy(self):
        self.assertEqual(
            verify_release_package.MACOS_SELF_SIGNED_RELEASE_MODE,
            release_policy.MACOS_SELF_SIGNED_RELEASE_MODE,
        )
        self.assertEqual(
            verify_release_package.MACOS_SELF_SIGNED_LEGACY_MODE,
            release_policy.MACOS_SELF_SIGNED_LEGACY_MODE,
        )


if __name__ == "__main__":
    unittest.main()
