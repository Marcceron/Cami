#!/bin/sh
# Build a relocatable Apple Silicon download. Does not publish or change the installed app.
set -eu
repo=$(CDPATH='' cd -P "$(dirname "$0")/.." && pwd)
version=$(cat "$repo/camaleon/VERSION")
app=$("$repo/camaleon/package-macos.sh" --distribute)
archs=$(/usr/bin/lipo -archs "$app/Contents/MacOS/figcraft")
[ "$archs" = arm64 ] || { echo 'Esta distribución requiere un binario Apple Silicon.' >&2; exit 1; }
if /usr/libexec/PlistBuddy -c 'Print :LSEnvironment' "$app/Contents/Info.plist" >/dev/null 2>&1; then
    echo 'El paquete público contiene variables del perfil local.' >&2
    exit 1
fi
output="$repo/target/camaleon/releases/$version"
mkdir -p "$output"
stage=$(/usr/bin/mktemp -d "$repo/target/camaleon/dmg.XXXXXX")
/usr/bin/ditto "$app" "$stage/FigCraft Camaleón.app"
ln -s /Applications "$stage/Applications"
cat > "$stage/LEEME.txt" <<'NOTICE'
FigCraft Camaleón — edición independiente basada en FigCraft.

Arrastra FigCraft Camaleón.app a Aplicaciones. Guarda tus documentos y cierra la
versión anterior antes de sustituirla. Las preferencias se conservan por usuario.

Esta compilación de prueba tiene firma local; no tiene firma Developer ID ni
notarización de Apple. macOS puede impedir abrirla. La edición con firma de
distribución se publicará cuando esté disponible.

Camaleón comprueba nuevas versiones al abrirse. También puedes comprobarlas desde
Help → Check for Updates. El aviso abre la descarga oficial del fork; no instala
ni reinicia la aplicación automáticamente.

Descargas y notas: https://github.com/Marcceron/figcraft/releases
Código y licencias: https://github.com/Marcceron/figcraft
NOTICE
name="figcraft-camaleon-$version-macos-aarch64.dmg"
/usr/bin/hdiutil create -ov -fs HFS+ -volname 'FigCraft Camaleón' -srcfolder "$stage" -format UDZO "$output/$name"
/usr/bin/hdiutil verify "$output/$name"
(cd "$output" && /usr/bin/shasum -a 256 "$name" > SHA256SUMS.txt)
printf '%s\n' "$output"
