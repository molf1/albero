#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

set -eu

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

quiet=0
for arg in "$@"; do
    case "$arg" in
        --quiet|-q) quiet=1 ;;
        --help|-h)
            echo "usage: uninstall.sh [--quiet]"
            exit 0
            ;;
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
