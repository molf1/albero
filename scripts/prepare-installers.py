#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

"""Make the cargo-dist installers verify archive SHA-256 checksums.

cargo-dist 0.34.0's shell installer embeds checksums when checksum = "sha256",
but its PowerShell installer template has no checksum support. This checks that
the shell installer verifies every archive and injects the same per-archive
hashes into the PowerShell installer before it unpacks anything.
"""
import pathlib
import re
import sys


def read_checksums(artifact_dir):
    checksums = {}
    for path in sorted(artifact_dir.glob("*.sha256")):
        line = path.read_text(encoding="utf-8").splitlines()[0]
        match = re.match(r"^([0-9a-fA-F]{64})\s+\*?(.+?)\s*$", line)
        if not match:
            raise SystemExit(f"unrecognized checksum file format: {path}")
        name = pathlib.Path(match.group(2)).name
        checksums[name] = match.group(1).lower()
    if not checksums:
        raise SystemExit(f"no per-archive .sha256 files found in {artifact_dir}")
    return checksums


def check_shell_installer(path, checksums):
    text = path.read_text(encoding="utf-8")
    for name, digest in checksums.items():
        block = re.search(rf'"{re.escape(name)}"\)(.*?);;', text, re.S)
        if not block:
            raise SystemExit(f"{path}: no case for {name}")
        body = block.group(1)
        if '_checksum_style="sha256"' not in body or f'_checksum_value="{digest}"' not in body:
            raise SystemExit(f"{path}: missing SHA-256 verification for {name}")


def patch_powershell_installer(path, checksums):
    text = path.read_text(encoding="utf-8")
    if "$artifact_checksums" in text:
        raise SystemExit(f"{path} already contains injected checksums")

    anchor = re.search(r"(?m)^\$app_version\s*=\s*'[^']*'[ \t]*$", text)
    if not anchor:
        raise SystemExit(f"could not find $app_version anchor in {path}")
    lines = ["", "$artifact_checksums = @{"]
    for name, digest in checksums.items():
        lines.append(f'  "{name}" = "{digest}"')
    lines.append("}")
    text = text[: anchor.end()] + "\n".join(lines) + text[anchor.end() :]

    needle = "  Invoke-DownloadFile -client $wc -url $url -path $dir_path\n"
    if needle not in text:
        raise SystemExit(f"could not find archive download in {path}")
    verification = (
        needle
        + "  $expected_checksum = $artifact_checksums[$artifact_name]\n"
        + "  if (-not $expected_checksum) {\n"
        + '    throw "no embedded SHA-256 checksum for $artifact_name"\n'
        + "  }\n"
        + "  $actual_checksum = (Get-FileHash -LiteralPath $dir_path -Algorithm SHA256).Hash.ToLowerInvariant()\n"
        + "  if ($actual_checksum -ne $expected_checksum) {\n"
        + '    throw "checksum mismatch for $artifact_name (want $expected_checksum, got $actual_checksum)"\n'
        + "  }\n"
    )
    text = text.replace(needle, verification, 1)
    path.write_text(text, encoding="utf-8")
    print(f"patched {path} with {len(checksums)} archive checksum(s)")


def main():
    if len(sys.argv) != 2:
        raise SystemExit(f"usage: {sys.argv[0]} <artifact-dir>")
    artifact_dir = pathlib.Path(sys.argv[1])
    checksums = read_checksums(artifact_dir)
    check_shell_installer(artifact_dir / "albero-installer.sh", checksums)
    patch_powershell_installer(artifact_dir / "albero-installer.ps1", checksums)


if __name__ == "__main__":
    main()
