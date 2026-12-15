#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Hesperus contributors
#
# Packs built release programs into dist/hesperus-emulator-PLATFORM.{zip,tar.gz}.
#
#   packaging/package.sh linux-x86_64 target/release
#   packaging/package.sh windows-x86_64 target/release
#   packaging/package.sh macos-universal target/universal
#
# Needs cargo-about. Run it from the repository root.

set -euo pipefail

platform=$1
bin=$2

version=$(cargo pkgid -p hesperus-gui | sed 's/.*[#@]//')
name="hesperus-emulator-$version-$platform"
stage="dist/$name"

rm -rf dist
mkdir -p "$stage"
cp README.md LICENSE "$stage/"
cargo about generate --locked --fail -c packaging/about.toml \
    -o "$stage/THIRD-PARTY-LICENSES.html" packaging/about.hbs

case "$platform" in
linux-*)
    install -m 755 "$bin/hesperus" "$bin/hesperus-gui" "$stage/"
    tar -C dist -czf "dist/hesperus-emulator-$platform.tar.gz" "$name"
    ;;
windows-*)
    cp "$bin/hesperus.exe" "$bin/hesperus-gui.exe" "$stage/"
    (cd dist && 7z a -tzip -bso0 "hesperus-emulator-$platform.zip" "$name")
    ;;
macos-*)
    app="$stage/Hesperus Emulator.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    install -m 755 "$bin/hesperus-gui" "$app/Contents/MacOS/"
    install -m 755 "$bin/hesperus" "$stage/"
    sed "s/@VERSION@/$version/g" packaging/macos/Info.plist >"$app/Contents/Info.plist"

    iconset=$(mktemp -d)/AppIcon.iconset
    mkdir -p "$iconset"
    for size in 16 32 128 256 512; do
        sips -z "$size" "$size" packaging/macos/icon-1024.png \
            --out "$iconset/icon_${size}x${size}.png" >/dev/null
        sips -z $((size * 2)) $((size * 2)) packaging/macos/icon-1024.png \
            --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
    done
    iconutil -c icns "$iconset" -o "$app/Contents/Resources/AppIcon.icns"

    # Ad-hoc signatures: Apple silicon runs nothing unsigned. Not notarised.
    codesign --force --sign - "$stage/hesperus"
    codesign --force --sign - "$app"
    ditto -c -k --keepParent "$stage" "dist/hesperus-emulator-$platform.zip"
    ;;
*)
    echo "unknown platform: $platform" >&2
    exit 1
    ;;
esac

rm -rf "$stage"
ls -l dist
