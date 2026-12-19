"""Shared distribution and signing policy for community releases.

The project cannot provide public-CA Authenticode or Apple notarization
credentials. Community releases therefore use explicit, verifiable platform
artifacts instead of claiming public trust:

* Windows: publish the unsigned portable package only (no NSIS artifact in the
  public release channel);
* macOS: publish a self-signed portable archive plus standard app bundle and
  un-notarized DMG, with public certificate and codesign evidence;
* Linux: publish self-signed OpenPGP detached signatures and the public signing
  key alongside the tar.gz/deb artifacts.

The policy closes only the signing/notarization gate. Clean-machine, legal,
license, and representative evaluation gates remain tracked separately.
"""

from __future__ import annotations

COMMUNITY_POLICY_ID = "community-self-signed-v1"
MACOS_SELF_SIGNED_RELEASE_MODE = "self-signed-community-release"
MACOS_SELF_SIGNED_LEGACY_MODE = "self-signed-local-acceptance"
MACOS_SELF_SIGNED_MODES = frozenset(
    {
        MACOS_SELF_SIGNED_RELEASE_MODE,
        MACOS_SELF_SIGNED_LEGACY_MODE,
    }
)
WINDOWS_RELEASE_ARTIFACT = "portable-zip"
LINUX_RELEASE_SIGNATURE_SCHEME = "openpgp-detached"


def is_macos_self_signed_status(status: object) -> bool:
    return isinstance(status, str) and status in MACOS_SELF_SIGNED_MODES


def policy_summary() -> dict[str, object]:
    return {
        "id": COMMUNITY_POLICY_ID,
        "platforms": {
            "windows-x86_64": {
                "artifact": WINDOWS_RELEASE_ARTIFACT,
                "signature": "unsigned-portable",
                "installer": "not-published",
            },
            "macos": {
                "artifact": "portable-tar.gz+app+dmg",
                "signature": MACOS_SELF_SIGNED_RELEASE_MODE,
                "notarization": "not-required",
            },
            "linux-x86_64": {
                "artifact": "portable-tar.gz+deb",
                "signature": "self-signed-openpgp-detached",
                "public_trust": False,
            },
        },
    }
