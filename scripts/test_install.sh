#!/bin/sh
set -eu

# Offline regression tests for install.sh using a stubbed curl and fixtures.
# Usage: scripts/test_install.sh [path/to/install.sh]

TARGET_SCRIPT="${1:-./install.sh}"
if [ ! -f "$TARGET_SCRIPT" ]; then
  printf 'test_install.sh: target script not found: %s\n' "$TARGET_SCRIPT" >&2
  exit 2
fi
TARGET_ABS="$(cd "$(dirname "$TARGET_SCRIPT")" && pwd)/$(basename "$TARGET_SCRIPT")"

work_dir=""
cleanup() {
  if [ -n "${work_dir:-}" ]; then
    rm -rf "$work_dir"
  fi
}
trap cleanup EXIT
work_dir="$(mktemp -d)"

detect_platform() {
  case "$(uname -s | tr '[:upper:]' '[:lower:]')" in
    linux*)
      os=linux
      if [ "$(uname -o 2>/dev/null || true)" = "Android" ] || [ -n "${TERMUX_VERSION:-}" ]; then
        os=android
      fi
      ;;
    darwin*) os=darwin ;;
    *) printf 'Unsupported OS for test\n' >&2; exit 1 ;;
  esac
  case "$(uname -m)" in
    x86_64|amd64) printf '%s-amd64' "$os" ;;
    aarch64|arm64) printf '%s-arm64' "$os" ;;
    *) printf 'Unsupported arch for test\n' >&2; exit 1 ;;
  esac
}

compute_sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

PLATFORM="$(detect_platform)"
ASSET="censoria-${PLATFORM}.tar.gz"
BIN_STUB="${work_dir}/bin-stub"
FIXTURES="${work_dir}/fixtures"
mkdir -p "$BIN_STUB" "${FIXTURES}/tree/censoria-${PLATFORM}/models/stub" "${FIXTURES}/nobin/censoria-${PLATFORM}"

cat > "${FIXTURES}/tree/censoria-${PLATFORM}/censoria" <<'STUB'
#!/bin/sh
printf '{"ok":true,"data":{"version":"v0.0.0-stub"}}\n'
STUB
printf '{}' > "${FIXTURES}/tree/censoria-${PLATFORM}/models/stub/model.json"
printf 'weights' > "${FIXTURES}/tree/censoria-${PLATFORM}/models/stub/model.onnx"
printf 'x' > "${FIXTURES}/nobin/censoria-${PLATFORM}/README.md"
tar -czf "${FIXTURES}/good.tar.gz" -C "${FIXTURES}/tree" "censoria-${PLATFORM}"
tar -czf "${FIXTURES}/nobin.tar.gz" -C "${FIXTURES}/nobin" "censoria-${PLATFORM}"

GOOD_HASH="$(compute_sha256 "${FIXTURES}/good.tar.gz")"
NOBIN_HASH="$(compute_sha256 "${FIXTURES}/nobin.tar.gz")"
BAD_HASH="0000000000000000000000000000000000000000000000000000000000000000"
printf '%s  %s\n%s  install.sh\n' "$GOOD_HASH" "$ASSET" "$BAD_HASH" > "${FIXTURES}/checksums.good.sha256"
printf '%s *%s\n' "$GOOD_HASH" "$ASSET" > "${FIXTURES}/checksums.binary-mode.sha256"
printf '%s  %s\n' "$BAD_HASH" "$ASSET" > "${FIXTURES}/checksums.bad.sha256"
printf '%s  %s\n' "$GOOD_HASH" "censoria-other-arch.tar.gz" > "${FIXTURES}/checksums.missing-asset.sha256"
printf '%s  %s\n' "$NOBIN_HASH" "$ASSET" > "${FIXTURES}/checksums.nobin.sha256"
: > "${FIXTURES}/checksums.empty.sha256"

cat > "${BIN_STUB}/curl" <<'STUB'
#!/bin/sh
set -eu
out=""
url=""
while [ $# -gt 0 ]; do
  case "$1" in
    -o) out="$2"; shift 2 ;;
    -*) shift ;;
    *) url="$1"; shift ;;
  esac
done
printf '%s\n' "$url" >> "$STUB_URL_LOG"
case "$url" in
  */checksums.sha256)
    [ "${STUB_FAIL_CHECKSUMS:-0}" = "1" ] && exit 22
    cp "$STUB_CHECKSUMS_FILE" "$out"
    ;;
  */censoria-*.tar.gz)
    [ "${STUB_FAIL_ARCHIVE:-0}" = "1" ] && exit 22
    cp "$STUB_ARCHIVE_FILE" "$out"
    ;;
  *) printf 'stub curl: unexpected URL %s\n' "$url" >&2; exit 1 ;;
esac
STUB
chmod +x "${BIN_STUB}/curl"

# run_install <case dir> <shell> <checksums> <archive> <fail archive> <fail checksums> [version]
run_install() {
  mkdir -p "$1/tmp"
  set +e
  TMPDIR="$1/tmp" \
  CENSORIA_INSTALL_DIR="$1/bundle" \
  CENSORIA_BIN_DIR="$1/bin" \
  CENSORIA_VERSION="${7:-}" \
  PATH="${BIN_STUB}:${PATH}" \
  STUB_URL_LOG="$1/urls" \
  STUB_CHECKSUMS_FILE="$3" \
  STUB_ARCHIVE_FILE="$4" \
  STUB_FAIL_ARCHIVE="$5" \
  STUB_FAIL_CHECKSUMS="$6" \
  "$2" "$TARGET_ABS" >"$1/stdout" 2>"$1/stderr"
  rc=$?
  set -e
}

fail() {
  printf 'FAIL [%s]: %s\n' "$1" "$2" >&2
  exit 1
}

assert_tmp_clean() {
  [ -z "$(ls -A "$1/tmp")" ] || fail "$2" "leftover files in tmp: $(ls -A "$1/tmp")"
}

run_valid_case() {
  label="$1/$2"
  dir="${work_dir}/$1-$2"
  mkdir -p "${dir}/bundle/models/mine"
  printf 'mine' > "${dir}/bundle/models/mine/model.json"
  run_install "$dir" "$2" "$3" "${FIXTURES}/good.tar.gz" 0 0 "${4:-}"
  [ "$rc" -eq 0 ] || fail "$label" "exit $rc; stderr: $(cat "${dir}/stderr")"
  [ ! -s "${dir}/stderr" ] || fail "$label" "stderr: $(cat "${dir}/stderr")"
  [ -L "${dir}/bin/censoria" ] || fail "$label" "bin/censoria is not a symlink"
  case "$("${dir}/bin/censoria" version)" in
    *v0.0.0-stub*) ;;
    *) fail "$label" "linked binary does not run" ;;
  esac
  [ -f "${dir}/bundle/models/stub/model.json" ] || fail "$label" "bundled model missing"
  [ "$(cat "${dir}/bundle/models/mine/model.json")" = "mine" ] || fail "$label" "user model lost"
  if [ -n "${4:-}" ]; then
    grep -q "/releases/download/$4/" "${dir}/urls" || fail "$label" "did not fetch tag $4"
  else
    grep -q "/releases/latest/download/" "${dir}/urls" || fail "$label" "did not fetch latest"
  fi
  assert_tmp_clean "$dir" "$label"
  # reinstall over an existing bundle, with the bundled model edited
  printf 'edited' > "${dir}/bundle/models/stub/model.json"
  run_install "$dir" "$2" "$3" "${FIXTURES}/good.tar.gz" 0 0 "${4:-}"
  [ "$rc" -eq 0 ] || fail "$label" "reinstall exit $rc; stderr: $(cat "${dir}/stderr")"
  [ "$(cat "${dir}/bundle/models/mine/model.json")" = "mine" ] || fail "$label" "user model lost on reinstall"
  [ "$(cat "${dir}/bundle/models/stub/model.json")" = "edited" ] || fail "$label" "edited model replaced"
  # a model without its weights is repaired
  rm "${dir}/bundle/models/stub/model.onnx"
  run_install "$dir" "$2" "$3" "${FIXTURES}/good.tar.gz" 0 0 "${4:-}"
  [ "$rc" -eq 0 ] || fail "$label" "repair exit $rc; stderr: $(cat "${dir}/stderr")"
  [ "$(cat "${dir}/bundle/models/stub/model.json")" = "{}" ] || fail "$label" "broken model not repaired"
  [ -f "${dir}/bundle/models/stub/model.onnx" ] || fail "$label" "weights not repaired"
  printf 'PASS [%s]\n' "$label"
}

run_failure_case() {
  label="$1/$2"
  dir="${work_dir}/$1-$2"
  run_install "$dir" "$2" "$3" "$4" "$5" "$6"
  [ "$rc" -ne 0 ] || fail "$label" "expected non-zero exit"
  [ ! -e "${dir}/bin/censoria" ] || fail "$label" "binary installed on failure"
  [ ! -e "${dir}/bundle/censoria" ] || fail "$label" "bundle written on failure"
  if [ -n "$7" ] && ! grep -q "$7" "${dir}/stderr"; then
    fail "$label" "expected stderr containing '$7', got: $(cat "${dir}/stderr")"
  fi
  assert_tmp_clean "$dir" "$label"
  printf 'PASS [%s]: exit=%d\n' "$label" "$rc"
}

SHELLS="sh bash"
if command -v dash >/dev/null 2>&1; then
  SHELLS="sh bash dash"
fi

for s in $SHELLS; do
  G="${FIXTURES}/good.tar.gz"
  run_valid_case "valid" "$s" "${FIXTURES}/checksums.good.sha256"
  run_valid_case "binary-mode-checksum" "$s" "${FIXTURES}/checksums.binary-mode.sha256"
  run_valid_case "pinned-version" "$s" "${FIXTURES}/checksums.good.sha256" "v0.1.0-rc.1"
  run_failure_case "bad-checksum" "$s" "${FIXTURES}/checksums.bad.sha256" "$G" 0 0 "Checksum mismatch"
  run_failure_case "missing-asset-checksum" "$s" "${FIXTURES}/checksums.missing-asset.sha256" "$G" 0 0 "Checksum entry not found"
  run_failure_case "empty-checksums" "$s" "${FIXTURES}/checksums.empty.sha256" "$G" 0 0 "Checksum entry not found"
  run_failure_case "archive-without-binary" "$s" "${FIXTURES}/checksums.nobin.sha256" "${FIXTURES}/nobin.tar.gz" 0 0 "has no censoria"
  run_failure_case "curl-fail-archive" "$s" "${FIXTURES}/checksums.good.sha256" "$G" 1 0 ""
  run_failure_case "curl-fail-checksums" "$s" "${FIXTURES}/checksums.good.sha256" "$G" 0 1 ""
done
