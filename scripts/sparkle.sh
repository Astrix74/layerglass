#!/bin/sh
# Prepares Sparkle for the updater. Xcode runs this before it compiles the updater.
#
#   scripts/sparkle.sh <output folder>
#
# Reuses a verified archive in target/sparkle. Otherwise downloads the official archive and stops if
# its checksum is wrong. To build offline, put the archive there first. To upgrade, change the two
# lines below. Checksums are at https://github.com/sparkle-project/Sparkle/releases.
set -eu
version=2.11.1
checksum=d1ab0b72bb04127d1bc3c530a65521a69399149c772d18937e4b5a18a73ade98

root=$(cd "$(dirname "$0")/.." && pwd)
out=$1
cache="$root/target/sparkle"
archive="$cache/Sparkle-$version.tar.xz"

verified() { [ -f "$1" ] && [ "$(shasum -a 256 "$1" | cut -d ' ' -f 1)" = "$checksum" ]; }

if ! verified "$archive"; then
    mkdir -p "$cache"
    curl --fail --location --silent --show-error --retry 3 --output "$archive.part" \
        "https://github.com/sparkle-project/Sparkle/releases/download/$version/Sparkle-$version.tar.xz"
    verified "$archive.part" || { echo "error: The checksum of Sparkle $version is wrong" >&2; exit 1; }
    mv "$archive.part" "$archive"
fi

# Keep an extracted copy of this version, so Xcode doesn't have to link again.
if [ "$(cat "$out/Sparkle.version" 2>/dev/null)" = "$checksum" ] && [ -d "$out/Sparkle.framework" ]; then exit 0; fi
mkdir -p "$out"
rm -rf "$out/Sparkle.framework"
tar -xf "$archive" -C "$out" ./Sparkle.framework
# Only sandboxed apps use these services:
# https://sparkle-project.org/documentation/sandboxing/#removing-xpc-services
rm -rf "$out/Sparkle.framework/XPCServices" "$out/Sparkle.framework/Versions/B/XPCServices"
echo "$checksum" > "$out/Sparkle.version"
