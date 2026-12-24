#!/usr/bin/env bash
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

extract x86_64-unknown-linux-gnu x86_64
extract x86_64-unknown-linux-musl x86_64-musl
extract aarch64-unknown-linux-gnu aarch64

build() {
  local arch="$1"
  local binary="$2"
  local packager="$3"
  local config="$stage/nfpm-$packager-$arch.yaml"
  sed \
    -e "s|@ARCH@|$arch|g" \
    -e "s|@VERSION@|$version|g" \
    -e "s|@BINARY@|$binary|g" \
    "$script_dir/nfpm.yaml" > "$config"
  "$nfpm_bin" package --config "$config" --packager "$packager" --target "$out_abs/"
}

for item in "amd64 x86_64" "arm64 aarch64"; do
  set -- $item
  arch="$1"
  staged="$2"
  build "$arch" "$stage/$staged/albero" deb
  build "$arch" "$stage/$staged/albero" rpm
  build "$arch" "$stage/$staged/albero" archlinux
done
build amd64 "$stage/x86_64-musl/albero" apk

cp "$out_abs/albero_${version}-1_amd64.deb" "$out_abs/albero_amd64.deb"
cp "$out_abs/albero_${version}-1_arm64.deb" "$out_abs/albero_arm64.deb"
cp "$out_abs/albero-${version}-1.x86_64.rpm" "$out_abs/albero_x86_64.rpm"
cp "$out_abs/albero-${version}-1.aarch64.rpm" "$out_abs/albero_aarch64.rpm"
cp "$out_abs/albero-${version}-1-x86_64.pkg.tar.zst" "$out_abs/albero_x86_64.pkg.tar.zst"
cp "$out_abs/albero-${version}-1-aarch64.pkg.tar.zst" "$out_abs/albero_aarch64.pkg.tar.zst"
cp "$out_abs/albero_${version}-r1_x86_64.apk" "$out_abs/albero_x86_64.apk"

(
  cd "$out_abs"
  sha256sum albero_*.deb albero_*.rpm albero-*.rpm albero_*.pkg.tar.zst albero-*.pkg.tar.zst albero_*.apk > linux-packages.sha256
)
