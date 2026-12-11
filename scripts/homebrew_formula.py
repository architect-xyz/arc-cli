#!/usr/bin/env python3
"""Print the Homebrew formula of `arc` for one release.

Usage: homebrew_formula.py <directory with the archives> <version>

The directory holds one `arc-<version>-<target>.tar.gz` and one `.sha256` file
for each target that the release builds. The formula downloads those archives
from the GitHub release and checks each one against its checksum.
"""

import sys
from pathlib import Path

REPO = "https://github.com/architect-xyz/arc-cli"

# Homebrew block, then the target of the release archive.
TARGETS = [
    ("on_macos", "on_arm", "aarch64-apple-darwin"),
    ("on_macos", "on_intel", "x86_64-apple-darwin"),
    ("on_linux", "on_arm", "aarch64-unknown-linux-gnu"),
    ("on_linux", "on_intel", "x86_64-unknown-linux-gnu"),
]


def checksum(directory: Path, version: str, target: str) -> str:
    path = directory / f"arc-{version}-{target}.tar.gz.sha256"
    digest = path.read_text().split()[0]
    if len(digest) != 64 or any(c not in "0123456789abcdef" for c in digest):
        sys.exit(f"{path} does not hold a SHA-256 checksum")
    return digest


def formula(directory: Path, version: str) -> str:
    blocks = []
    for os_block in ("on_macos", "on_linux"):
        inner = []
        for _, cpu, target in (t for t in TARGETS if t[0] == os_block):
            inner.append(
                f"    {cpu} do\n"
                f'      url "{REPO}/releases/download/v{version}/arc-{version}-{target}.tar.gz"\n'
                f'      sha256 "{checksum(directory, version, target)}"\n'
                f"    end\n"
            )
        blocks.append(f"  {os_block} do\n" + "\n".join(inner) + "  end\n")
    return (
        "# Written by the release workflow of architect-xyz/arc-cli. Do not edit.\n"
        "class Arc < Formula\n"
        '  desc "Start coding agents against the Architect Inference exchange"\n'
        '  homepage "https://inference.ai.exchange/cli"\n'
        f'  version "{version}"\n'
        '  license "Apache-2.0"\n\n'
        + "\n".join(blocks)
        + "\n"
        "  def install\n"
        '    bin.install "arc"\n'
        "  end\n\n"
        "  test do\n"
        '    assert_match "arc #{version}", shell_output("#{bin}/arc --version")\n'
        "  end\n"
        "end\n"
    )


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    sys.stdout.write(formula(Path(sys.argv[1]), sys.argv[2].removeprefix("v")))
