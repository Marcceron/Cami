#!/bin/sh
set -eu
root=$(CDPATH='' cd -P "$(dirname "$0")" && pwd)
swift -module-cache-path "${TMPDIR:-/tmp}/figcraft-swift-cache" "$root/make-document-icon.swift" "$root"
build=$(mktemp -d "${TMPDIR:-/tmp}/camaleon-document.XXXXXX")
trap 'rm -rf "$build"' EXIT
set_dir="$build/CamaleonDocument.iconset"
mkdir "$set_dir"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$root/macos/Resources/CamaleonDocument.png" --out "$set_dir/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" "$root/macos/Resources/CamaleonDocument.png" --out "$set_dir/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$set_dir" -o "$root/macos/Resources/CamaleonDocument.icns"
