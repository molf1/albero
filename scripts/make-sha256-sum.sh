#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

# Build one deterministic sha256.sum for every release payload file in <dir>.
# Cargo-dist 0.34 cannot emit a unified checksum without also writing per-archive
# .sha256 files, so release CI calls this after all artifacts are collected.
set -euo pipefail

if [ "$#" -ne 1 ]; then
  echo "usage: $0 <artifact-dir>" >&2
  exit 2
fi

dir="$1"
cd "$dir"

if find . -maxdepth 1 -type f \( -name '*.sha256' -o -name 'source.tar.gz' -o -name 'source.tar.gz.sha256' -o -name 'linux-packages.sha256' \) -print -quit | grep -q .; then
  echo "unexpected per-file or legacy checksum/archive artifact in $dir" >&2
  find . -maxdepth 1 -type f \( -name '*.sha256' -o -name 'source.tar.gz' -o -name 'source.tar.gz.sha256' -o -name 'linux-packages.sha256' \) -print >&2
  exit 1
fi

files=()
while IFS= read -r name; do
  files+=("$name")
done < <(
  find . -maxdepth 1 -type f \
    ! -name 'sha256.sum' \
    ! -name 'dist-manifest.json' \
    ! -name '*-dist-manifest.json' \
    -printf '%f\n' | LC_ALL=C sort
)

if [ "${#files[@]}" -eq 0 ]; then
  echo "no release payload files found in $dir" >&2
  exit 1
fi

tmp="sha256.sum.tmp"
: > "$tmp"
for name in "${files[@]}"; do
  hash="$(sha256sum -b "$name" | awk '{print $1}')"
  printf '%s *%s\n' "$hash" "$name" >> "$tmp"
done
mv "$tmp" sha256.sum
