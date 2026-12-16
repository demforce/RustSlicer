#!/bin/sh
# The source archive can use an adjacent release archive or fetch it once.
set -eu
fail() { printf '%s\n' "$*" >&2; exit 1; }
[ "$(uname -sm)" = "Linux x86_64" ] || fail "Serve Linux x86-64."
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
name=OrcaRust-linux-x64.tar.gz
expected=$(awk -v file="$name" '$2 == file {print $1}' "$root/SHA256SUMS")
printf '%s\n' "$expected" | grep -Eq '^[0-9a-f]{64}$' || fail "SHA256SUMS mancante o non valido."
cache="$root/.portable"
dir="$cache/linux-$expected"
if [ ! -x "$dir/OrcaRust/OrcaRust" ]; then
    mkdir -p "$cache"
    work=$(mktemp -d "$cache/.download.XXXXXXXX")
    trap 'rm -rf -- "$work"' EXIT
    archive="$work/$name"
    if [ -f "$root/$name" ]; then
        cp "$root/$name" "$archive"
    else
        url="https://github.com/demforce/OrcaSlicer-in-Rust/releases/download/v0.3.0/$name"
        echo "Scarico OrcaRust per Linux da GitHub..."
        if command -v curl >/dev/null; then
            curl --fail --location --proto '=https' --retry 2 -o "$archive" "$url"
        elif command -v wget >/dev/null; then
            wget --https-only -O "$archive" "$url"
        else
            fail "Installa curl o wget, oppure copia $name accanto a questo script."
        fi
    fi
    actual=$(sha256sum < "$archive" | cut -d ' ' -f1)
    [ "$actual" = "$expected" ] || fail "Archivio non valido. Verifica SHA-256 fallita."
    mkdir "$work/app"
    tar -xzf "$archive" --no-same-owner -C "$work/app"
    chmod +x "$work/app/OrcaRust/OrcaRust"
    mv -T "$work/app" "$dir"
    rm -rf -- "$work"
    trap - EXIT
fi
if [ -f "$root/local-a1/head.bin" ]; then
    export ORCARUST_A1_HEAD="$root/local-a1/head.bin"
fi
exec "$dir/OrcaRust/OrcaRust" "$@"
