#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

set -eu

base="${ALBERO_RELEASE_BASE:-https://github.com/molf1/albero/releases/latest/download}"
base="${base%/}"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/albero-install.XXXXXX")"
stage=""
trap 'rm -rf "$tmp"; if [ -n "$stage" ]; then rm -f "$stage"; fi' 0 1 2 3 15

die() {
    echo "albero: $*" >&2
    exit 1
}

detect_package_manager() {
    if command -v apt-get >/dev/null 2>&1 || command -v apt >/dev/null 2>&1; then
        echo apt
    elif command -v dnf >/dev/null 2>&1; then
        echo dnf
    elif command -v yum >/dev/null 2>&1; then
        echo yum
    elif command -v pacman >/dev/null 2>&1; then
        echo pacman
    elif command -v apk >/dev/null 2>&1; then
        echo apk
    elif command -v zypper >/dev/null 2>&1; then
        echo zypper
    else
        echo unknown
    fi
}

uninstall_command() {
    case "$1" in
        apt) echo "sudo apt remove albero" ;;
        dnf) echo "sudo dnf remove albero" ;;
        yum) echo "sudo yum remove albero" ;;
        pacman) echo "sudo pacman -R albero" ;;
        apk) echo "sudo apk del albero" ;;
        zypper) echo "sudo zypper remove albero" ;;
        *) echo "your package manager" ;;
    esac
}

download_to() {
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL "$1" -o "$2"
    elif command -v wget >/dev/null 2>&1; then
        wget -qO "$2" "$1"
    else
        die "curl or wget is required"
    fi
}

sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{print $1}'
    elif command -v openssl >/dev/null 2>&1; then
        openssl dgst -sha256 "$1" | awk '{print $NF}'
    else
        return 1
    fi
}

verify_sha256() {
    file="$1"
    name="$2"
    sums="$3"
    expected="$(awk -v name="$name" '{f=$2; sub(/^\*/, "", f); if (f == name) {print $1; exit}}' "$sums")"
    if [ -z "$expected" ]; then
        echo "albero: no SHA-256 checksum for $name in sha256.sum" >&2
        return 1
    fi
    actual="$(sha256_of "$file")" || {
        echo "albero: no SHA-256 tool available" >&2
        return 1
    }
    if [ "$actual" != "$expected" ]; then
        echo "albero: SHA-256 mismatch for $name" >&2
        return 1
    fi
}

uninstall_albero() {
    quiet=0
    for arg in "$@"; do
        case "$arg" in
            --quiet|-q) quiet=1 ;;
            *) die "unknown option: $arg" ;;
        esac
    done
    if [ -f /usr/share/albero/package-managed ] && [ -z "${ALBERO_FORCE_UNINSTALL:-}" ]; then
        die "Albero is managed by a system package manager; remove it with: $(uninstall_command "$(detect_package_manager)")"
    fi
    uid="$(id -u)"
    if [ -n "${ALBERO_INSTALL_DIR:-}" ]; then
        bin_dir="$ALBERO_INSTALL_DIR"
    elif [ "$uid" -eq 0 ]; then
        bin_dir=/usr/local/bin
    else
        bin_dir="${HOME:?HOME is not set}/.local/bin"
    fi
    if [ -n "${ALBERO_DESKTOP_DIR:-}" ]; then
        desktop_dir="$ALBERO_DESKTOP_DIR"
    elif [ "$uid" -eq 0 ]; then
        desktop_dir=/usr/local/share/applications
    else
        desktop_dir="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
    fi
    rm -f "$bin_dir/albero" "$desktop_dir/albero.desktop"
    config_dir="${XDG_CONFIG_HOME:-$HOME/.config}/albero"
    rm -f "$config_dir/registered" "$config_dir/albero-receipt.json" "$config_dir/albero.ico"
    rmdir "$config_dir" 2>/dev/null || true
    if [ "$quiet" -eq 0 ]; then
        echo "Albero uninstalled."
    fi
}

if [ "$#" -gt 0 ]; then
    case "$1" in
        --uninstall)
            shift
            uninstall_albero "$@"
            exit 0
            ;;
        --help|-h)
            echo "usage: install.sh [--uninstall [--quiet]]"
            exit 0
            ;;
        *)
            die "unknown option: $1"
            ;;
    esac
fi

pkg_manager="$(detect_package_manager)"

case "$(uname -m 2>/dev/null || true)" in
    x86_64|amd64)
        arch=x86_64
        musl_target=x86_64-unknown-linux-musl
        gnu_target=x86_64-unknown-linux-gnu
        ;;
    aarch64|arm64)
        arch=aarch64
        musl_target=aarch64-unknown-linux-musl
        gnu_target=aarch64-unknown-linux-gnu
        ;;
    armv7l|armv7|armv7*)
        arch=armv7
        musl_target=armv7-unknown-linux-musleabihf
        gnu_target=armv7-unknown-linux-gnueabihf
        ;;
    *)
        die "unsupported architecture: $(uname -m 2>/dev/null || echo unknown)"
        ;;
esac

is_musl=0
if [ "$pkg_manager" = apk ] || [ -f /etc/alpine-release ]; then
    is_musl=1
elif command -v ldd >/dev/null 2>&1 && ldd --version 2>&1 | grep -qi musl; then
    is_musl=1
else
    for loader in /lib/ld-musl-*.so.1 /lib64/ld-musl-*.so.1; do
        if [ -e "$loader" ]; then
            is_musl=1
        fi
    done
fi

candidates="$musl_target"
if [ "$is_musl" -eq 0 ]; then
    candidates="$candidates $gnu_target"
fi

checksum_file="$tmp/sha256.sum"
download_to "$base/sha256.sum" "$checksum_file" || die "failed to download sha256.sum"

binary=""
for target in $candidates; do
    raw_name="albero-$target"
    raw_path="$tmp/albero.raw"
    rm -f "$raw_path"
    if download_to "$base/$raw_name" "$raw_path" 2>/dev/null; then
        verify_sha256 "$raw_path" "$raw_name" "$checksum_file" || exit 1
        binary="$raw_path"
        break
    fi
    archive_name="albero-$target.tar.xz"
    archive_path="$tmp/$archive_name"
    rm -f "$archive_path"
    if download_to "$base/$archive_name" "$archive_path" 2>/dev/null; then
        verify_sha256 "$archive_path" "$archive_name" "$checksum_file" || exit 1
        mkdir -p "$tmp/extract"
        tar -xJf "$archive_path" -C "$tmp/extract" 2>/dev/null || die "failed to extract $archive_name"
        binary="$(find "$tmp/extract" -type f -name albero -print -quit 2>/dev/null || true)"
        [ -n "$binary" ] || die "$archive_name does not contain albero"
        break
    fi
done

if [ -z "$binary" ]; then
    libc_name=glibc
    if [ "$is_musl" -eq 1 ]; then
        libc_name=musl
    fi
    die "no prebuilt binary for $arch ($libc_name) in $base"
fi

uid="$(id -u)"
if [ -n "${ALBERO_INSTALL_DIR:-}" ]; then
    bin_dir="$ALBERO_INSTALL_DIR"
elif [ "$uid" -eq 0 ]; then
    bin_dir=/usr/local/bin
else
    bin_dir="${HOME:?HOME is not set}/.local/bin"
fi
if [ -n "${ALBERO_DESKTOP_DIR:-}" ]; then
    desktop_dir="$ALBERO_DESKTOP_DIR"
elif [ "$uid" -eq 0 ]; then
    desktop_dir=/usr/local/share/applications
else
    desktop_dir="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
fi

mkdir -p "$bin_dir" "$desktop_dir"
stage="$bin_dir/.albero.$$"
cp "$binary" "$stage"
chmod 0755 "$stage"
mv -f "$stage" "$bin_dir/albero"
stage=""

installed="$bin_dir/albero"
escaped_exec="$(printf '%s' "$installed" | sed 's/\\/\\\\/g; s/"/\\"/g')"
desktop_file="$desktop_dir/albero.desktop"
cat > "$desktop_file" <<EOF
[Desktop Entry]
Type=Application
Name=Albero
Comment=Git history, grown as a living bonsai.
Exec="$escaped_exec"
Terminal=true
Categories=Development;
StartupNotify=false
EOF
chmod 0644 "$desktop_file"

echo "albero: installed $installed"
case ":$PATH:" in
    *":$bin_dir:"*) ;;
    *) echo "albero: add $bin_dir to PATH" ;;
esac
if [ -f /usr/share/albero/package-managed ]; then
    echo "albero: remove with: $(uninstall_command "$pkg_manager")"
else
    echo "albero: uninstall with scripts/uninstall.sh or 'albero uninstall'"
fi
