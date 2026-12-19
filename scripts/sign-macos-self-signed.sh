#!/usr/bin/env bash
set -euo pipefail

# Invoked by tools/package_release.py after it copies the three binaries.
# Secrets stay in environment variables and are never printed.
: "${LAWKB_MACOS_IDENTITY:?missing signing identity hash}"
: "${LAWKB_MACOS_KEYCHAIN:?missing signing keychain}"
: "${LAWKB_MACOS_CERTIFICATE_DER:?missing public certificate}"
: "${LAWKB_MACOS_SUBJECT:?missing certificate subject}"

codesign="${LAWKB_MACOS_CODESIGN:-/usr/bin/codesign}"
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$script_dir/.." && pwd)"
python="${LAWKB_MACOS_PYTHON:-python3}"

if [[ "$#" -ne 3 ]]; then
  echo "sign-macos-self-signed: expected CLI, worker, and desktop paths" >&2
  exit 2
fi

for target in "$@"; do
  "$codesign" --force \
    --sign "$LAWKB_MACOS_IDENTITY" \
    --keychain "$LAWKB_MACOS_KEYCHAIN" \
    "$target"
done

package_root="$(cd "$(dirname "$1")/.." && pwd)"
exec "$python" "$repo/tools/write_macos_self_signed_evidence.py" \
  --package-root "$package_root" \
  --certificate "$LAWKB_MACOS_CERTIFICATE_DER" \
  --identity-hash "$LAWKB_MACOS_IDENTITY" \
  --subject "$LAWKB_MACOS_SUBJECT" \
  --codesign "$codesign" \
  "$@"
