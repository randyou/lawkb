#!/usr/bin/env bash
set -euo pipefail
umask 077

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
python="${LAWKB_MACOS_PYTHON:-python3}"
openssl="${LAWKB_MACOS_OPENSSL:-/usr/bin/openssl}"
security="${LAWKB_MACOS_SECURITY:-/usr/bin/security}"
codesign="${LAWKB_MACOS_CODESIGN:-/usr/bin/codesign}"
subject_name="LawKB Local Acceptance"

version=""
arch="auto"
output_root="$repo/dist"
cli=""
worker=""
desktop=""
embedding_pack=""
onnx_runtime=""
skip_build="false"

usage() {
  cat <<'EOF'
Usage: scripts/package-macos-self-signed.sh --version VERSION [options]

Builds or packages macOS binaries, creates an ephemeral local self-signed
code-signing identity in a temporary keychain, signs CLI/worker/desktop,
assembles a verified local-acceptance tar.gz, and wraps the signed binaries in
a standard LawKB.app plus an un-notarized local-acceptance DMG. The private
key and keychain are removed on exit and are never placed in either artifact.

Options:
  --version VERSION
  --arch auto|arm64|x86_64
  --output-root DIR
  --cli PATH --worker PATH --desktop PATH
  --skip-build
  --embedding-pack DIR --onnx-runtime-lib FILE
EOF
}

while [[ "$#" -gt 0 ]]; do
  case "$1" in
    --version) version="${2:?missing version}"; shift 2 ;;
    --arch) arch="${2:?missing architecture}"; shift 2 ;;
    --output-root) output_root="${2:?missing output directory}"; shift 2 ;;
    --cli) cli="${2:?missing CLI path}"; shift 2 ;;
    --worker) worker="${2:?missing worker path}"; shift 2 ;;
    --desktop) desktop="${2:?missing desktop path}"; shift 2 ;;
    --embedding-pack) embedding_pack="${2:?missing embedding pack}"; shift 2 ;;
    --onnx-runtime-lib) onnx_runtime="${2:?missing ONNX Runtime library}"; shift 2 ;;
    --skip-build) skip_build="true"; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "package-macos-self-signed: unknown argument: $1" >&2; exit 2 ;;
  esac
done

if [[ -z "$version" ]]; then
  echo "package-macos-self-signed: --version is required" >&2
  exit 2
fi
if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "package-macos-self-signed: macOS self-signed codesign must run on macOS" >&2
  exit 1
fi
for tool in "$openssl" "$security" "$codesign" "$python"; do
  if ! command -v "$tool" >/dev/null 2>&1 && [[ ! -x "$tool" ]]; then
    echo "package-macos-self-signed: required tool was not found: $tool" >&2
    exit 1
  fi
done

state_dir="$(mktemp -d "${TMPDIR:-/tmp}/lawkb-selfsigned.XXXXXX")"
keychain="$state_dir/lawkb-selfsigned.keychain-db"
keychain_password="$("$openssl" rand -hex 24)"
p12_password="$("$openssl" rand -hex 24)"
original_keychains=()
while IFS= read -r line; do
  line="${line#\"}"
  line="${line%\"}"
  if [[ -n "$line" ]]; then
    original_keychains+=("$line")
  fi
done < <("$security" list-keychains -d user)

cleanup() {
  if [[ "${#original_keychains[@]}" -gt 0 ]]; then
    "$security" list-keychains -d user -s "${original_keychains[@]}" >/dev/null 2>&1 || true
  fi
  "$security" delete-keychain "$keychain" >/dev/null 2>&1 || true
  rm -rf "$state_dir"
}
trap cleanup EXIT

cat > "$state_dir/openssl.cnf" <<'EOF'
[req]
distinguished_name = dn
x509_extensions = code_sign
prompt = no

[dn]
CN = LawKB Local Acceptance

[code_sign]
basicConstraints = critical, CA:FALSE
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
subjectKeyIdentifier = hash
EOF

"$openssl" req -x509 -newkey rsa:3072 -nodes -days 730 \
  -config "$state_dir/openssl.cnf" \
  -keyout "$state_dir/key.pem" \
  -out "$state_dir/cert.pem" >/dev/null 2>&1
chmod 600 "$state_dir/key.pem"
"$openssl" x509 -in "$state_dir/cert.pem" -outform der \
  -out "$state_dir/lawkb-self-signed.cer"
"$openssl" pkcs12 -export \
  -inkey "$state_dir/key.pem" \
  -in "$state_dir/cert.pem" \
  -name "$subject_name" \
  -out "$state_dir/identity.p12" \
  -passout "pass:$p12_password" >/dev/null 2>&1

"$security" create-keychain -p "$keychain_password" "$keychain" >/dev/null
"$security" unlock-keychain -p "$keychain_password" "$keychain" >/dev/null
"$security" set-keychain-settings -lut 21600 "$keychain"
"$security" import "$state_dir/identity.p12" \
  -P "$p12_password" \
  -T "$codesign" \
  -T "$security" \
  -k "$keychain" >/dev/null
"$security" set-key-partition-list \
  -S apple-tool:,apple:,codesign: \
  -s -k "$keychain_password" \
  "$keychain" >/dev/null
"$security" list-keychains -d user -s "$keychain" "${original_keychains[@]}" >/dev/null

identity="$("$security" find-identity -p codesigning "$keychain" |
  sed -n 's/^[[:space:]]*[0-9][0-9]*) \([0-9A-Fa-f]\{40,64\}\).*/\1/p' |
  head -n 1)"
if [[ -z "$identity" ]]; then
  echo "package-macos-self-signed: temporary keychain contains no signing identity" >&2
  exit 1
fi
subject="$("$openssl" x509 -in "$state_dir/cert.pem" -noout -subject -nameopt RFC2253 |
  sed 's/^subject=//')"

export LAWKB_MACOS_IDENTITY="$identity"
export LAWKB_MACOS_KEYCHAIN="$keychain"
export LAWKB_MACOS_CERTIFICATE_DER="$state_dir/lawkb-self-signed.cer"
export LAWKB_MACOS_SUBJECT="$subject"
export LAWKB_MACOS_CODESIGN="$codesign"
export LAWKB_MACOS_PYTHON="$python"

arguments=(
  "$repo/tools/package_release.py"
  --repo "$repo"
  --platform macos
  --arch "$arch"
  --version "$version"
  --profile release
  --output-root "$output_root"
  --sign-command "$repo/scripts/sign-macos-self-signed.sh"
  --macos-self-signed
  --require-signed
)
if [[ "$skip_build" == "true" ]]; then
  arguments+=(--skip-build)
fi
if [[ -n "$cli" ]]; then
  arguments+=(--cli "$cli")
fi
if [[ -n "$worker" ]]; then
  arguments+=(--worker "$worker")
fi
if [[ -n "$desktop" ]]; then
  arguments+=(--desktop "$desktop")
fi
if [[ -n "$embedding_pack" ]]; then
  arguments+=(--embedding-pack "$embedding_pack")
fi
if [[ -n "$onnx_runtime" ]]; then
  arguments+=(--onnx-runtime-lib "$onnx_runtime")
fi

package_output="$("$python" "${arguments[@]}")"
printf '%s\n' "$package_output"
package_dir="$(
  printf '%s\n' "$package_output" |
    sed -n 's/^package_dir=//p' |
    tail -n 1
)"
if [[ -z "$package_dir" || ! -d "$package_dir" ]]; then
  echo "package-macos-self-signed: could not resolve the packaged directory" >&2
  exit 1
fi

"$python" "$repo/tools/package_macos_app_dmg.py" \
  --package-dir "$package_dir" \
  --output-root "$output_root" \
  --identity "$identity" \
  --keychain "$keychain" \
  --codesign "$codesign"
