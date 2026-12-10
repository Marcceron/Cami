#!/bin/sh
# Build a relocatable Apple Silicon download. Does not publish or change the installed app.
set -eu
repo=$(CDPATH='' cd -P "$(dirname "$0")/.." && pwd)
version=$(cat "$repo/cami/VERSION")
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

Cami comprueba nuevas versiones al abrirse. También puedes comprobarlas desde
Help → Check for Updates. El aviso abre la descarga oficial del fork; no instala
ni reinicia la aplicación automáticamente.

Descargas y notas: https://github.com/Marcceron/Cami/releases
Código y licencias: https://github.com/Marcceron/Cami
NOTICE
name="cami-$version-macos-aarch64.dmg"
/usr/bin/hdiutil create -ov -fs HFS+ -volname 'Cami' -srcfolder "$stage" -format UDZO "$output/$name"
/usr/bin/hdiutil verify "$output/$name"
(cd "$output" && /usr/bin/shasum -a 256 "$name" > SHA256SUMS.txt)
printf '%s\n' "$output"
