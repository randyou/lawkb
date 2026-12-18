#!/usr/bin/env bash
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
case "$(uname -s)" in
  Darwin) platform="macos" ;;
  Linux) platform="linux" ;;
  *)
    echo "packaging failed: unsupported host $(uname -s); use tools/package_release.py --platform explicitly" >&2
    exit 1
    ;;
esac

exec python3 "$repo/tools/package_release.py" --platform "$platform" "$@"
