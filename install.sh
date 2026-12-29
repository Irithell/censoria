#!/bin/sh
# Installs censoria from GitHub Releases.
#   curl -fsSL https://github.com/Irithell/censoria/releases/latest/download/install.sh | sh
# Environment: CENSORIA_VERSION (tag, default latest), CENSORIA_INSTALL_DIR (bundle),
# CENSORIA_BIN_DIR (where the `censoria` link goes).
set -eu
if (set -o pipefail) 2>/dev/null; then
  set -o pipefail
fi

REPO="Irithell/censoria"
tmp_dir=""

base_url() {
  if [ -n "${CENSORIA_VERSION:-}" ]; then
    echo "https://github.com/${REPO}/releases/download/${CENSORIA_VERSION}"
  else
    echo "https://github.com/${REPO}/releases/latest/download"
  fi
}

detect_platform() {
  local uname_s uname_m os arch
  uname_s="$(uname -s | tr '[:upper:]' '[:lower:]')"
  uname_m="$(uname -m)"
  case "$uname_s" in
    linux*)
      os="linux"
      if [ "$(uname -o 2>/dev/null || true)" = "Android" ] || [ -n "${TERMUX_VERSION:-}" ]; then
        os="android"
      fi
      ;;
    darwin*) os="darwin" ;;
    msys*|mingw*|cygwin*)
      echo "On Windows, download censoria-windows-amd64.zip from https://github.com/${REPO}/releases" >&2
      exit 1
      ;;
    *)
      echo "Unsupported OS: $uname_s" >&2
      exit 1
      ;;
  esac
  case "$uname_m" in
    x86_64|amd64) arch="amd64" ;;
    aarch64|arm64) arch="arm64" ;;
    *)
      echo "Unsupported architecture: $uname_m" >&2
      exit 1
      ;;
  esac
  case "${os}-${arch}" in
    linux-amd64|linux-arm64|darwin-arm64|android-arm64) echo "${os}-${arch}" ;;
    *)
      echo "No release build for ${os}-${arch}" >&2
      exit 1
      ;;
  esac
}

# Prints "<bundle dir> <bin dir>". Paths with spaces are not supported.
resolve_dirs() {
  local bundle bin
  if [ -n "${PREFIX:-}" ] && [ -d "${PREFIX}/bin" ] && [ -w "${PREFIX}/bin" ]; then
    bundle="${PREFIX}/opt/censoria"
    bin="${PREFIX}/bin"
  elif [ -d "/usr/local/bin" ] && [ -w "/usr/local/bin" ] && [ -w "/usr/local/lib" ]; then
    bundle="/usr/local/lib/censoria"
    bin="/usr/local/bin"
  else
    bundle="${HOME}/.local/share/censoria"
    bin="${HOME}/.local/bin"
  fi
  echo "${CENSORIA_INSTALL_DIR:-$bundle} ${CENSORIA_BIN_DIR:-$bin}"
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    # never install unverified
    echo "sha256sum or shasum is required to verify the download" >&2
    exit 1
  fi
}

verify_checksum() {
  local file="$1"
  local expected_file="$2"
  local asset_name="$3"
  local expected actual

  expected="$(awk -v target="$asset_name" 'NF >= 2 && ($NF == target || $NF == "*" target) { print $1; exit }' "$expected_file")"
  if [ -z "$expected" ]; then
    echo "Checksum entry not found for ${asset_name}" >&2
    exit 1
  fi
  actual="$(sha256_of "$file")"
  if [ "$actual" != "$expected" ]; then
    echo "Checksum mismatch for ${asset_name}: expected ${expected}, got ${actual}" >&2
    exit 1
  fi
}

main() {
  local platform asset_name dirs bundle_dir bin_dir url root
  platform="$(detect_platform)"
  asset_name="censoria-${platform}.tar.gz"
  dirs="$(resolve_dirs)"
  bundle_dir="${dirs% *}"
  bin_dir="${dirs##* }"
  url="$(base_url)"

  trap 'if [ -n "${tmp_dir:-}" ]; then rm -rf "$tmp_dir"; fi' EXIT
  tmp_dir="$(mktemp -d)"

  echo "Downloading ${asset_name} from ${REPO}..."
  curl -fsSL "${url}/${asset_name}" -o "${tmp_dir}/${asset_name}"
  curl -fsSL "${url}/checksums.sha256" -o "${tmp_dir}/checksums.sha256"
  verify_checksum "${tmp_dir}/${asset_name}" "${tmp_dir}/checksums.sha256" "${asset_name}"

  mkdir -p "${tmp_dir}/x"
  tar -xzf "${tmp_dir}/${asset_name}" -C "${tmp_dir}/x"
  root="${tmp_dir}/x/censoria-${platform}"
  if [ ! -f "${root}/censoria" ]; then
    echo "Archive ${asset_name} has no censoria-${platform}/censoria" >&2
    exit 1
  fi
  chmod +x "${root}/censoria"

  # An installed model is left as it is; "censoria models update" replaces it.
  for model in "$root"/models/*/; do
    name="$(basename "$model")"
    if [ -f "${bundle_dir}/models/${name}/model.json" ] && [ -f "${bundle_dir}/models/${name}/model.onnx" ]; then
      rm -rf "$model"
    fi
  done

  # Replace file by file: models the user added to the bundle stay, and running
  # processes keep their old (unlinked) binary and library.
  mkdir -p "$bundle_dir" "$bin_dir"
  (cd "$root" && find . -type f) | while IFS= read -r f; do
    mkdir -p "$(dirname "${bundle_dir}/${f}")"
    rm -f "${bundle_dir}/${f}"
    mv "${root}/${f}" "${bundle_dir}/${f}"
  done
  ln -sf "${bundle_dir}/censoria" "${bin_dir}/censoria"

  echo "Installed censoria to ${bundle_dir} (linked from ${bin_dir}/censoria)"
  if ! echo ":${PATH}:" | grep -q ":${bin_dir}:"; then
    echo "Add ${bin_dir} to your PATH:"
    echo "  export PATH=\"${bin_dir}:\$PATH\""
  fi
}

main "$@"
