#!/bin/sh
set -eu

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

repo=$(CDPATH='' cd -P "$(/usr/bin/dirname "$0")/.." && pwd)
workspace=$(CDPATH='' cd -P "$repo/.." && pwd)
app_name='Cami.app'
bundle_id=dev.marcceron.cami
profile="$workspace/.cami-profile"
artifacts="$repo/target/cami"
template="$repo/cami/macos"
destination="$workspace/$app_name"
distribution=0
if [ "${1:-}" = --distribute ] && [ "$#" -eq 1 ]; then
    distribution=1
    shift
fi

[ "$(/usr/bin/uname -s)" = Darwin ] || fail 'Cami se empaqueta en macOS.'

verify_package() {
    plist="$1/Contents/Info.plist"
    [ "$(/usr/bin/plutil -extract CFBundleIdentifier raw "$plist")" = "$bundle_id" ] ||
        fail "El paquete no corresponde a Cami: $1"
    if [ "$distribution" -eq 0 ]; then
        [ "$(/usr/bin/plutil -extract LSEnvironment.CAMI_CONFIG_DIR raw "$plist")" = "$profile" ] ||
            fail "El paquete apunta a otro perfil: $1"
        [ "$(/usr/bin/plutil -extract LSEnvironment.CAMI_MANAGED_UPDATES raw "$plist")" = 1 ] ||
            fail "El paquete no tiene actualizaciones administradas: $1"
    fi
    /usr/bin/codesign --verify --deep --strict "$1"
    [ -x "$1/Contents/MacOS/cami-cli" ] || fail 'El paquete no incluye el cliente MCP de Cami.'
    [ -x "$1/Contents/MacOS/cami-mcp" ] || fail 'El paquete no incluye el punto de entrada de Codex.'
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
        processes=$(/bin/ps -ww -axo comm=) || fail 'No se pudo comprobar si Cami sigue abierto.'
        if printf '%s\n' "$processes" | (
            while IFS= read -r process; do
                [ "$process" -ef "$destination/Contents/MacOS/cami" ] && exit 0
            done
            exit 1
        ); then
            fail 'Guarda tu trabajo y cierra Cami antes de instalar.'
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
        fail 'No se pudo instalar Cami.'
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
[ -n "$version" ] || fail 'No se encontró la versión de Cami en Cargo.toml.'

(cd "$repo" && cargo build --locked --release -p cami -p cami-cli --target-dir "$repo/target")
/bin/mkdir -p "$artifacts"
build=$(/usr/bin/mktemp -d "$artifacts/build.XXXXXX")
app="$build/$app_name"
/bin/mkdir -p "$app/Contents/MacOS"
/usr/bin/install -m 755 "$repo/target/release/cami" "$app/Contents/MacOS/cami"
/usr/bin/install -m 755 "$repo/target/release/cami-cli" "$app/Contents/MacOS/cami-cli"
/usr/bin/install -m 755 "$repo/cami/mcp.sh" "$app/Contents/MacOS/cami-mcp"
/usr/bin/ditto "$template/Resources" "$app/Contents/Resources"
/usr/bin/install -m 644 "$template/Info.plist" "$app/Contents/Info.plist"
/usr/bin/install -m 644 "$repo/cami/VERSION" "$app/Contents/Resources/CamiVersion.txt"
cami_version=$(cat "$repo/cami/VERSION")
/usr/bin/plutil -replace CFBundleShortVersionString -string "$cami_version" "$app/Contents/Info.plist"
if [ "$distribution" -eq 1 ]; then
    if [ -f "$repo/cami/updates/UpdateKey.pub" ]; then
        /usr/bin/install -m 644 "$repo/cami/updates/UpdateKey.pub" "$app/Contents/Resources/UpdateKey.pub"
        /usr/bin/swiftc -O "$repo/cami/updates/main.swift" -o "$app/Contents/MacOS/cami-update"
        /usr/bin/codesign --force --sign - --timestamp=none "$app/Contents/MacOS/cami-update"
    fi
    /usr/bin/plutil -remove LSEnvironment "$app/Contents/Info.plist"
    /usr/bin/install -m 644 "$repo/LICENSE-MIT" "$app/Contents/Resources/LICENSE-MIT"
    /usr/bin/install -m 644 "$repo/LICENSE-APACHE" "$app/Contents/Resources/LICENSE-APACHE"
    /usr/bin/install -m 644 "$repo/NOTICE" "$app/Contents/Resources/NOTICE"
else
    /usr/bin/plutil -insert LSEnvironment.CAMI_CONFIG_DIR -string "$profile" "$app/Contents/Info.plist"
fi
/usr/bin/codesign --force --sign - --timestamp=none "$app/Contents/MacOS/cami-cli"
/usr/bin/codesign --force --sign - --timestamp=none "$app/Contents/MacOS/cami-mcp"
/usr/bin/codesign --force --sign - --timestamp=none "$app"
verify_package "$app"
printf '%s\n' "$app"
