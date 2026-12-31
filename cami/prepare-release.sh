#!/bin/sh
# Build a relocatable Apple Silicon download. Does not publish or change the installed app.
set -eu
repo=$(CDPATH='' cd -P "$(dirname "$0")/.." && pwd)
version=$(cat "$repo/cami/VERSION")
revision=local
if [ -z "$(git -C "$repo" status --porcelain)" ]; then
    revision=$(git -C "$repo" rev-parse HEAD)
fi
key="${CAMI_SIGNING_KEY:-$HOME/Library/Application Support/CamiSigning/release.key}"
pin="$repo/cami/updates/UpdateKey.pub"
if [ ! -f "$pin" ] || [ ! -f "$key" ]; then
    echo "Falta la firma de actualizaciones. Consulta cami/README.md antes de distribuir." >&2
    exit 1
fi
app=$("$repo/cami/package-macos.sh" --distribute)
archs=$(/usr/bin/lipo -archs "$app/Contents/MacOS/cami")
[ "$archs" = arm64 ] || { echo 'Esta distribución requiere un binario Apple Silicon.' >&2; exit 1; }
if /usr/libexec/PlistBuddy -c 'Print :LSEnvironment' "$app/Contents/Info.plist" >/dev/null 2>&1; then
    echo 'El paquete público contiene variables del perfil local.' >&2
    exit 1
fi
output="$repo/target/cami/releases/$version"
mkdir -p "$output"
stage=$(/usr/bin/mktemp -d "$repo/target/cami/dmg.XXXXXX")
/usr/bin/ditto "$app" "$stage/Cami.app"
ln -s /Applications "$stage/Applications"
cat > "$stage/LEEME.txt" <<'NOTICE'
Cami — edición independiente basada en FigCraft.

Arrastra Cami.app a Aplicaciones. Guarda tus documentos y cierra la
versión anterior antes de sustituirla. Las preferencias se conservan por usuario.

Esta compilación de prueba tiene firma local; no tiene firma Developer ID ni
notarización de Apple. macOS puede impedir abrirla. La edición con firma de
distribución se publicará cuando esté disponible.

NOTICE
echo 'Cami descarga versiones estables firmadas y las instala al salir con ⌘Q.
En Help → Check for Updates puedes activar las preliminares o desactivar la instalación automática.' >> "$stage/LEEME.txt"
cat >> "$stage/LEEME.txt" <<'NOTICE'

Descargas y notas: https://github.com/Marcceron/Cami/releases
Código y licencias: https://github.com/Marcceron/Cami
NOTICE
name="cami-$version-macos-aarch64.dmg"
/usr/bin/hdiutil create -ov -fs HFS+ -volname 'Cami' -srcfolder "$stage" -format UDZO "$output/$name"
/usr/bin/hdiutil verify "$output/$name"
archive="cami-$version-macos-aarch64.zip"
test -x "$app/Contents/MacOS/cami-update"
/usr/bin/ditto -c -k --keepParent "$app" "$stage/$archive"
/usr/bin/swift "$repo/cami/updates/sign.swift" sign "$key" "$pin" "$stage/$archive"
if [ -n "$(git -C "$repo" status --porcelain)" ]; then revision=local; fi
printf '%s\n' "$revision" > "$output/source-commit"
mv "$stage/$archive" "$stage/$archive.sig" "$output/"
(cd "$output" && /usr/bin/shasum -a 256 "$name" "$archive" "$archive.sig" > SHA256SUMS.txt)
printf '%s\n' "$output"
