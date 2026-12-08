#!/usr/bin/env bash
# Installs the `arc` command, and `liquid` as a link to it for the old name. Served at https://inference.ai.exchange/cli/install.sh.
#
#   curl -fsSL https://inference.ai.exchange/cli/install.sh | bash
#
# INFERENCE_CLI_URL     Where the release files are. Default: the origin above.
# INFERENCE_CLI_VERSION Install this version, not the latest. Example: 1.6.0
# INFERENCE_INSTALL_DIR Where to put the binary. Default: ~/.local/bin
#
# The old names LIQUID_CLI_URL, LIQUID_CLI_VERSION and LIQUID_INSTALL_DIR still work.
set -euo pipefail

origin="${INFERENCE_CLI_URL:-${LIQUID_CLI_URL:-https://inference.ai.exchange/cli}}"
dir="${INFERENCE_INSTALL_DIR:-${LIQUID_INSTALL_DIR:-$HOME/.local/bin}}"

fail() {
  echo "error: $*" >&2
  exit 1
}

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) target="aarch64-apple-darwin" ;;
  Darwin-x86_64) target="x86_64-apple-darwin" ;;
  Linux-aarch64 | Linux-arm64) target="aarch64-unknown-linux-gnu" ;;
  Linux-x86_64) target="x86_64-unknown-linux-gnu" ;;
  *) fail "no build of arc for $(uname -s) $(uname -m)" ;;
esac

command -v curl >/dev/null || fail "curl is not installed"
command -v tar >/dev/null || fail "tar is not installed"

version="${INFERENCE_CLI_VERSION:-${LIQUID_CLI_VERSION:-}}"
if [ -z "$version" ]; then
  version="$(curl -fsSL "$origin/latest.txt")" || fail "could not read the latest version from $origin"
fi
version="${version#v}"

# A release before the rename names its archive `liquid-<version>-<target>.tar.gz`.
archive="arc-$version-$target.tar.gz"
if ! curl -fsI "$origin/v$version/$archive" >/dev/null 2>&1; then
  archive="liquid-$version-$target.tar.gz"
fi
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

echo "downloading arc $version for $target"
curl -fsSL "$origin/v$version/$archive" -o "$tmp/$archive" || fail "no build at $origin/v$version/$archive"
curl -fsSL "$origin/v$version/$archive.sha256" -o "$tmp/$archive.sha256" || fail "no checksum for $archive"

expected="$(cut -d ' ' -f 1 "$tmp/$archive.sha256")"
if command -v sha256sum >/dev/null; then
  actual="$(sha256sum "$tmp/$archive" | cut -d ' ' -f 1)"
else
  actual="$(shasum -a 256 "$tmp/$archive" | cut -d ' ' -f 1)"
fi
[ "$expected" = "$actual" ] || fail "checksum mismatch for $archive; nothing installed"

tar -xzf "$tmp/$archive" -C "$tmp"
mkdir -p "$dir"
if [ -f "$tmp/arc" ]; then
  install -m 0755 "$tmp/arc" "$dir/arc"
  ln -sf arc "$dir/liquid"
  echo "installed $dir/arc (and $dir/liquid, the old name)"
else
  install -m 0755 "$tmp/liquid" "$dir/liquid"
  echo "installed $dir/liquid"
fi

case ":$PATH:" in
  *":$dir:"*) ;;
  *) echo "add $dir to your PATH: export PATH=\"$dir:\$PATH\"" ;;
esac
echo "next: arc login"
