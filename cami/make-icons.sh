#!/bin/sh
set -eu
root=$(CDPATH='' cd -P "$(dirname "$0")" && pwd)
asset_cli=${CAMI_ASSET_CLI:-"$root/../target/release/cami-cli"}
build=$(mktemp -d "${TMPDIR:-/tmp}/cami-icons.XXXXXX")
trap 'rm -rf "$build"' EXIT
python3 - "$root" "$build" <<'PY'
from pathlib import Path
import sys
root, build = map(Path, sys.argv[1:])
(build/'App.svg').write_text((root/'artwork/App.svg').read_text().replace('viewBox="0 0 305 304"','viewBox="0 0 305 305"'))
(root/'artwork/Inside-mask.svg').write_text((root/'artwork/Inside.svg').read_text().replace('#00ff8f','#ffffff'))
PY
"$asset_cli" export "$build/App.svg" --out "$root/macos/Resources/Appearance/App.png" --scale 3.35737704918
"$asset_cli" export "$root/artwork/Inside-mask.svg" --out "$root/macos/Resources/Appearance/Inside.png" --scale 2
iconset="$build/Cami.iconset"
mkdir "$iconset"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$root/macos/Resources/Appearance/App.png" --out "$iconset/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" "$root/macos/Resources/Appearance/App.png" --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$root/macos/Resources/Cami.icns"
sh "$root/make-document-icon.sh"
