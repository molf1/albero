#!/bin/sh
# Albero installer entry point for https://molf1.github.io/albero/install.sh
# Resolves the latest cargo-dist shell installer from GitHub Releases and runs it.
set -eu

url="https://github.com/molf1/albero/releases/latest/download/albero-installer.sh"
tmp="$(mktemp "${TMPDIR:-/tmp}/albero-install.XXXXXX")"
trap 'rm -f "$tmp"' 0 1 2 3 15

if command -v curl >/dev/null 2>&1; then
    curl --proto '=https' --tlsv1.2 -fsSL "$url" -o "$tmp"
elif command -v wget >/dev/null 2>&1; then
    wget -qO "$tmp" "$url"
else
    echo "albero: curl or wget is required to install" >&2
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
