#!/bin/sh
set -eu

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

repo=$(CDPATH='' cd -P "$(/usr/bin/dirname "$0")/.." && pwd)
workspace=$(CDPATH='' cd -P "$repo/.." && pwd)
app_name='FigCraft Camaleón.app'
bundle_id=dev.local.figcraft.chameleon
profile="$workspace/.figcraft-grid-profile"
artifacts="$repo/target/camaleon"
template="$repo/camaleon/macos"
destination="$workspace/$app_name"
distribution=0
if [ "${1:-}" = --distribute ] && [ "$#" -eq 1 ]; then
    distribution=1
    shift
fi

[ "$(/usr/bin/uname -s)" = Darwin ] || fail 'Camaleón se empaqueta en macOS.'

verify_package() {
    plist="$1/Contents/Info.plist"
    [ "$(/usr/bin/plutil -extract CFBundleIdentifier raw "$plist")" = "$bundle_id" ] ||
        fail "El paquete no corresponde a Camaleón: $1"
    if [ "$distribution" -eq 0 ]; then
        [ "$(/usr/bin/plutil -extract LSEnvironment.FIGCRAFT_CONFIG_DIR raw "$plist")" = "$profile" ] ||
            fail "El paquete apunta a otro perfil: $1"
        [ "$(/usr/bin/plutil -extract LSEnvironment.FIGCRAFT_MANAGED_UPDATES raw "$plist")" = 1 ] ||
            fail "El paquete no tiene actualizaciones administradas: $1"
    fi
    /usr/bin/codesign --verify --deep --strict "$1"
    [ -x "$1/Contents/MacOS/figcraft-cli" ] || fail 'El paquete no incluye el cliente MCP de Camaleón.'
    [ -x "$1/Contents/MacOS/figcraft-codex-mcp" ] || fail 'El paquete no incluye el punto de entrada de Codex.'
}

if [ "${1:-}" = --install ] && [ "$#" -eq 2 ]; then
    candidate=$2
    verify_package "$candidate"
    [ ! "$candidate" -ef "$destination" ] || fail 'Ese paquete ya está instalado.'
    [ ! -L "$destination" ] || fail 'El destino es un enlace simbólico.'
    if [ -e "$destination" ]; then
        installed_plist="$destination/Contents/Info.plist"
        [ "$(/usr/bin/plutil -extract CFBundleIdentifier raw "$installed_plist")" = "$bundle_id" ] ||
            fail "La app existente en $destination tiene otro identificador."
        processes=$(/bin/ps -ww -axo comm=) || fail 'No se pudo comprobar si Camaleón sigue abierto.'
        if printf '%s\n' "$processes" | (
            while IFS= read -r process; do
                [ "$process" -ef "$destination/Contents/MacOS/figcraft" ] && exit 0
            done
            exit 1
        ); then
            fail 'Guarda tu trabajo y cierra Camaleón antes de instalar.'
        fi
    fi

    /bin/mkdir -p "$artifacts"
    replacement=$(/usr/bin/mktemp -d "$artifacts/install.XXXXXX")
    /usr/bin/ditto "$candidate" "$replacement/$app_name"
    verify_package "$replacement/$app_name"

    previous=''
    if [ -e "$destination" ]; then
        previous=$(/usr/bin/mktemp -d "$artifacts/previous.XXXXXX")
        /bin/mv "$destination" "$previous/$app_name"
    fi

    if ! /bin/mv "$replacement/$app_name" "$destination"; then
        if [ -n "$previous" ]; then
            /bin/mv "$previous/$app_name" "$destination"
        fi
        fail 'No se pudo instalar Camaleón.'
    fi
    verify_package "$destination"
    printf 'Instalado: %s\n' "$destination"
    if [ -n "$previous" ]; then
        printf 'Versión anterior: %s\n' "$previous/$app_name"
    fi
    exit 0
fi

[ "$#" -eq 0 ] || fail "Uso: $0 [--distribute | --install 'ruta al paquete']"

version=$(/usr/bin/awk '
    /^\[workspace\.package\]/ { package = 1; next }
    package && /^\[/ { exit }
    package && /^version[[:space:]]*=/ { split($0, parts, "\""); print parts[2]; exit }
' "$repo/Cargo.toml")
[ -n "$version" ] || fail 'No se encontró la versión de FigCraft en Cargo.toml.'

(cd "$repo" && cargo build --locked --release -p figcraft -p figcraft-cli --target-dir "$repo/target")
/bin/mkdir -p "$artifacts"
build=$(/usr/bin/mktemp -d "$artifacts/build.XXXXXX")
app="$build/$app_name"
/bin/mkdir -p "$app/Contents/MacOS"
/usr/bin/install -m 755 "$repo/target/release/figcraft" "$app/Contents/MacOS/figcraft"
/usr/bin/install -m 755 "$repo/target/release/figcraft-cli" "$app/Contents/MacOS/figcraft-cli"
/usr/bin/install -m 755 "$repo/camaleon/mcp.sh" "$app/Contents/MacOS/figcraft-codex-mcp"
/usr/bin/ditto "$template/Resources" "$app/Contents/Resources"
/usr/bin/install -m 644 "$template/Info.plist" "$app/Contents/Info.plist"
/usr/bin/install -m 644 "$repo/camaleon/VERSION" "$app/Contents/Resources/CamaleonVersion.txt"
camaleon_version=$(cat "$repo/camaleon/VERSION")
/usr/bin/plutil -replace CFBundleShortVersionString -string "$camaleon_version" "$app/Contents/Info.plist"
if [ "$distribution" -eq 1 ]; then
    /usr/bin/plutil -remove LSEnvironment "$app/Contents/Info.plist"
    /usr/bin/install -m 644 "$repo/LICENSE-MIT" "$app/Contents/Resources/LICENSE-MIT"
    /usr/bin/install -m 644 "$repo/LICENSE-APACHE" "$app/Contents/Resources/LICENSE-APACHE"
    /usr/bin/install -m 644 "$repo/NOTICE" "$app/Contents/Resources/NOTICE"
else
    /usr/bin/plutil -insert LSEnvironment.FIGCRAFT_CONFIG_DIR -string "$profile" "$app/Contents/Info.plist"
fi
/usr/bin/codesign --force --sign - --timestamp=none "$app/Contents/MacOS/figcraft-cli"
/usr/bin/codesign --force --sign - --timestamp=none "$app/Contents/MacOS/figcraft-codex-mcp"
/usr/bin/codesign --force --sign - --timestamp=none "$app"
verify_package "$app"
printf '%s\n' "$app"
