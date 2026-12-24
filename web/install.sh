#!/bin/sh
# Albero installer entry point for https://molf1.github.io/albero/install.sh
# Uses the system package manager when available, otherwise falls back to the
# cargo-dist shell installer from GitHub Releases.
set -eu

base="https://github.com/molf1/albero/releases/latest/download"
tmp="$(mktemp "${TMPDIR:-/tmp}/albero-install.XXXXXX")"
checksum_file="$tmp.sha256"
trap 'rm -f "$tmp" "$tmp".*' 0 1 2 3 15

if ! command -v curl >/dev/null 2>&1 && ! command -v wget >/dev/null 2>&1; then
    echo "albero: curl or wget is required to install" >&2
    exit 1
fi

download() {
    if command -v curl >/dev/null 2>&1; then
        curl --proto '=https' --tlsv1.2 -fsSL "$1" -o "$2"
    else
        wget -qO "$2" "$1"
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

canonical_checksum_pattern() {
    pattern=""
    case "$1" in
        albero_*.rpm)
            arch="${1#albero_}"
            arch="${arch%.rpm}"
            pattern="^albero-[0-9].*[.-]${arch}[.]rpm$"
            ;;
        albero_*.pkg.tar.zst)
            arch="${1#albero_}"
            arch="${arch%.pkg.tar.zst}"
            pattern="^albero-[0-9].*-${arch}[.]pkg[.]tar[.]zst$"
            ;;
        albero_*.apk)
            arch="${1#albero_}"
            arch="${arch%.apk}"
            pattern="^albero_[0-9].*-r[0-9][0-9]*_${arch}[.]apk$"
            ;;
    esac
    if [ -n "$pattern" ]; then
        printf '%s\n' "$pattern"
    fi
}

verify_sha256() {
    file="$1"
    name="$2"
    sums="$3"
    expected="$(awk -v name="$name" '{f=$2; sub(/^\*/, "", f); if (f == name) {print $1; exit}}' "$sums")"
    if [ -z "$expected" ]; then
        pattern="$(canonical_checksum_pattern "$name")"
        if [ -n "$pattern" ]; then
            expected="$(awk -v re="$pattern" '{f=$2; sub(/^\*/, "", f); if (f ~ re) {print $1; exit}}' "$sums")"
        fi
    fi
    if [ -z "$expected" ]; then
        echo "albero: no SHA-256 checksum for $name in linux-packages.sha256" >&2
        return 1
    fi
    actual="$(sha256_of "$file")" || {
        echo "albero: no SHA-256 tool available to verify $name" >&2
        return 1
    }
    if [ "$actual" != "$expected" ]; then
        echo "albero: SHA-256 mismatch for $name" >&2
        echo "  expected: $expected" >&2
        echo "  actual:   $actual" >&2
        return 1
    fi
}

fetch_package() {
    url="$1"
    dest="$2"
    name="$3"
    download "$url" "$dest" || return 1
    if ! download "$base/linux-packages.sha256" "$checksum_file"; then
        echo "albero: failed to download linux-packages.sha256" >&2
        exit 1
    fi
    verify_sha256 "$dest" "$name" "$checksum_file" || exit 1
}

run_privileged() {
    if [ "$(id -u)" -eq 0 ]; then
        "$@"
    elif command -v sudo >/dev/null 2>&1; then
        if sudo -n true >/dev/null 2>&1 || (: </dev/tty) >/dev/null 2>&1; then
            sudo "$@"
        else
            return 1
        fi
    else
        return 1
    fi
}

glibc_supported() {
    command -v ldd >/dev/null 2>&1 || return 1
    out="$(ldd --version 2>&1 || true)"
    case "$out" in
        *musl*) return 1 ;;
    esac
    ver="$(printf '%s\n' "$out" | awk 'NR == 1 { print $NF }')"
    major="${ver%%.*}"
    rest="${ver#*.}"
    minor="${rest%%[!0-9]*}"
    case "$major" in ''|*[!0-9]*) return 1 ;; esac
    case "$minor" in ''|*[!0-9]*) return 1 ;; esac
    [ "$major" -gt 2 ] || { [ "$major" -eq 2 ] && [ "$minor" -ge 35 ]; }
}

if [ "$#" -eq 0 ]; then
    machine="$(uname -m 2>/dev/null || true)"
    case "$machine" in
        x86_64|amd64) deb_arch=amd64; rpm_arch=x86_64; pac_arch=x86_64; apk_arch=x86_64 ;;
        aarch64|arm64) deb_arch=arm64; rpm_arch=aarch64; pac_arch=aarch64; apk_arch="" ;;
        *) deb_arch=""; rpm_arch=""; pac_arch=""; apk_arch="" ;;
    esac

    glibc_ok=0
    if glibc_supported; then
        glibc_ok=1
    fi

    if [ "$glibc_ok" -eq 1 ] && command -v apt-get >/dev/null 2>&1 && command -v dpkg >/dev/null 2>&1 && [ -n "$deb_arch" ]; then
        pkg="$tmp.deb"
        if fetch_package "$base/albero_${deb_arch}.deb" "$pkg" "albero_${deb_arch}.deb" && run_privileged apt-get install -y "$pkg"; then
            echo "albero: installed via apt (remove with: sudo apt remove albero)"
            exit 0
        fi
    elif [ "$glibc_ok" -eq 1 ] && command -v dnf >/dev/null 2>&1 && [ -n "$rpm_arch" ]; then
        pkg="$tmp.rpm"
        if fetch_package "$base/albero_${rpm_arch}.rpm" "$pkg" "albero_${rpm_arch}.rpm" && run_privileged dnf install -y --nogpgcheck "$pkg"; then
            echo "albero: installed via dnf (remove with: sudo dnf remove albero)"
            exit 0
        fi
    elif [ "$glibc_ok" -eq 1 ] && command -v yum >/dev/null 2>&1 && [ -n "$rpm_arch" ]; then
        pkg="$tmp.rpm"
        if fetch_package "$base/albero_${rpm_arch}.rpm" "$pkg" "albero_${rpm_arch}.rpm" && run_privileged yum install -y --nogpgcheck "$pkg"; then
            echo "albero: installed via yum (remove with: sudo yum remove albero)"
            exit 0
        fi
    elif [ "$glibc_ok" -eq 1 ] && command -v zypper >/dev/null 2>&1 && [ -n "$rpm_arch" ]; then
        pkg="$tmp.rpm"
        if fetch_package "$base/albero_${rpm_arch}.rpm" "$pkg" "albero_${rpm_arch}.rpm" && run_privileged zypper --non-interactive --no-gpg-checks install "$pkg"; then
            echo "albero: installed via zypper (remove with: sudo zypper remove albero)"
            exit 0
        fi
    elif [ "$glibc_ok" -eq 1 ] && command -v pacman >/dev/null 2>&1 && [ -n "$pac_arch" ]; then
        pkg="$tmp.pkg.tar.zst"
        if fetch_package "$base/albero_${pac_arch}.pkg.tar.zst" "$pkg" "albero_${pac_arch}.pkg.tar.zst" && run_privileged pacman -U --noconfirm "$pkg"; then
            echo "albero: installed via pacman (remove with: sudo pacman -R albero)"
            exit 0
        fi
    elif command -v apk >/dev/null 2>&1 && [ -n "$apk_arch" ]; then
        pkg="$tmp.apk"
        if fetch_package "$base/albero_${apk_arch}.apk" "$pkg" "albero_${apk_arch}.apk" && run_privileged apk add --allow-untrusted --force-non-repository "$pkg"; then
            echo "albero: installed via apk (remove with: sudo apk del albero)"
            exit 0
        fi
    fi
fi

url="$base/albero-installer.sh"
if ! download "$url" "$tmp"; then
    echo "albero: failed to download $url" >&2
    exit 1
fi

sh "$tmp" "$@"

# Register desktop integration / uninstaller for the installed binary.
receipt="${XDG_CONFIG_HOME:-$HOME/.config}/albero/albero-receipt.json"
registered=0
if [ -f "$receipt" ]; then
    prefix=$(sed -n 's/.*"install_prefix":"\([^"]*\)".*/\1/p' "$receipt" | head -n 1)
    if [ -n "$prefix" ]; then
        for candidate in "$prefix/bin/albero" "$prefix/albero"; do
            if [ -x "$candidate" ]; then
                "$candidate" register --quiet >/dev/null 2>&1 && registered=1
                break
            fi
        done
    fi
fi
if [ "$registered" -eq 0 ] && command -v albero >/dev/null 2>&1; then
    albero register --quiet >/dev/null 2>&1 || true
fi
