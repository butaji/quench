#!/bin/sh
# Build one pinned Lua reference without changing an existing installation.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
target=${TARGET_ROOT:-"$root/target"}
mode=${1-}
case "$mode" in
    lua55)
        dir=lua5.5 exe=lua version=5.5.1
        pin=1c4b4068d67061f2a2231ad2b5422e77acea1487ea9890f6320af614f4373dce
        marker="Source SHA-256: $pin"
        ;;
    luajit)
        dir=luajit exe=bin/luajit
        pin=b82d612fe6d4d9901e63cb9fb9d7ddd201b03180
        marker="Upstream commit: $pin"
        ;;
    *) echo "usage: sh tools/install-lua-oracles.sh lua55|luajit" >&2; exit 2 ;;
esac
[ "$(uname -s)" = Linux ] || { echo "this setup script currently builds Linux engines" >&2; exit 1; }
mkdir -p "$target"
target=$(CDPATH= cd -- "$target" && pwd)
dest="$target/$dir"
owner='Managed by tools/install-lua-oracles.sh'
verify() {
    if [ "$mode" = lua55 ]; then
        "$dest/$exe" -v 2>&1 | grep -F "Lua $version" >/dev/null
    else
        "$dest/$exe" -e 'assert(jit.status()); assert(require("jit.v"))'
    fi
}
if [ -e "$dest" ] || [ -L "$dest" ]; then
    if [ -x "$dest/$exe" ] && grep -Fqx "$owner" "$dest/SOURCE.txt" &&
       grep -Fqx "$marker" "$dest/SOURCE.txt" && verify; then
        echo "Already installed at $dest/$exe"
        exit 0
    fi
    echo "refusing to replace $dest, choose another TARGET_ROOT" >&2
    exit 1
fi
stage=$(mktemp -d "$target/.lua-oracle.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
trap 'exit 1' HUP INT TERM
source="$stage/src"
mkdir "$source"
if [ "$mode" = lua55 ]; then
    archive="$stage/lua.tar.gz"
    curl -fsSL --retry 2 "https://www.lua.org/ftp/lua-$version.tar.gz" -o "$archive"
    printf '%s  %s\n' "$pin" "$archive" | sha256sum -c -
    tar -xzf "$archive" -C "$source" --strip-components=1
    make -C "$source" -j2 linux
    ln -s src/lua "$source/lua"
    install="$source"
else
    git init -q "$source"
    git -C "$source" fetch -q --depth 1 https://github.com/LuaJIT/LuaJIT.git "$pin"
    git -C "$source" checkout -q --detach "$pin"
    # LuaJIT embeds the final prefix. Stage under DESTDIR before moving.
    make -C "$source" -j2 install BUILDMODE=static PREFIX="$dest" DESTDIR="$stage/root"
    install="$stage/root$dest"
fi
printf '%s\n' "$owner" "$marker" > "$install/SOURCE.txt"
mv -T "$install" "$dest"
verify
