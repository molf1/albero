#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

set -euo pipefail

if [ "$#" -ne 3 ]; then
  echo "usage: $0 <tag> <downloads-dir> <output-dir>" >&2
  exit 2
fi

tag="$1"
downloads="$2"
out="$3"
version="${tag#v}"
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$script_dir/../.." && pwd)"
cd "$root"
nfpm_bin="${NFPM_BIN:-nfpm}"

out_abs="$(cd "$(mkdir -p "$out" && cd "$out" && pwd)" && pwd)"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT

extract() {
  local triple="$1"
  local dest="$2"
  mkdir -p "$stage/$dest"
  tar -xJf "$downloads/albero-$triple.tar.xz" -C "$stage/$dest" --strip-components=1
  chmod 0755 "$stage/$dest/albero"
}

build() {
  local arch="$1"
  local binary="$2"
  local packager="$3"
  local output_name="$4"
  local pkgdir="$stage/pkg-$packager-$arch"
  local config="$stage/nfpm-$packager-$arch.yaml"
  mkdir -p "$pkgdir"
  sed \
    -e "s|@ARCH@|$arch|g" \
    -e "s|@VERSION@|$version|g" \
    -e "s|@BINARY@|$binary|g" \
    "$script_dir/nfpm.yaml" > "$config"
  "$nfpm_bin" package --config "$config" --packager "$packager" --target "$pkgdir/"
  local built
  built="$(find "$pkgdir" -maxdepth 1 -type f -print -quit)"
  if [ -z "$built" ]; then
    echo "nfpm did not produce a $packager package for $arch" >&2
    exit 1
  fi
  mv "$built" "$out_abs/$output_name"
}

extract x86_64-unknown-linux-gnu x86_64
extract x86_64-unknown-linux-musl x86_64-musl
extract aarch64-unknown-linux-gnu aarch64

build amd64 "$stage/x86_64/albero" deb albero_amd64.deb
build arm64 "$stage/aarch64/albero" deb albero_arm64.deb
build x86_64 "$stage/x86_64/albero" rpm albero_x86_64.rpm
build aarch64 "$stage/aarch64/albero" rpm albero_aarch64.rpm
build x86_64 "$stage/x86_64/albero" archlinux albero_x86_64.pkg.tar.zst
build aarch64 "$stage/aarch64/albero" archlinux albero_aarch64.pkg.tar.zst
build amd64 "$stage/x86_64-musl/albero" apk albero_x86_64.apk
