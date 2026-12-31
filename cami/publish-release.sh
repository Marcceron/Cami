#!/bin/sh
# Without an explicit channel this script only validates local artifacts.
set -eu
repo=$(CDPATH='' cd -P "$(dirname "$0")/.." && pwd)
cd "$repo"
case "${1:---check}" in
    --check) channel=check ;;
    --stable) channel=stable ;;
    --preview) channel=preview ;;
    *) echo 'Uso: sh cami/publish-release.sh [--check|--stable|--preview]' >&2; exit 2 ;;
esac
test "$#" -le 1
v=$(cat cami/VERSION)
echo "$v" | grep -Eq '^(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})$'
base="cami-$v-macos-aarch64"
dir="$repo/target/cami/releases/$v"
for file in "$base.dmg" "$base.zip" "$base.zip.sig" SHA256SUMS.txt; do
    test -s "$dir/$file" || { echo "Falta $file" >&2; exit 1; }
done
(cd "$dir" && shasum -a 256 "$base.dmg" "$base.zip" "$base.zip.sig" | cmp - SHA256SUMS.txt)
hdiutil verify "$dir/$base.dmg" >/dev/null
# Exercise the same verifier and bundle exchange a Mac running an older copy uses.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
old="$tmp/Cami.app/Contents"
mkdir -p "$old/MacOS" "$old/Resources" "$tmp/releases/v$v"
cp cami/updates/UpdateKey.pub "$old/Resources/"
cp cami/macos/Info.plist "$old/"
plutil -replace CFBundleShortVersionString -string 0.0.0 "$old/Info.plist"
swiftc -D CAMI_TEST cami/updates/main.swift -o "$old/MacOS/cami-update"
cp "$dir/$base.zip" "$dir/$base.zip.sig" "$tmp/releases/v$v/"
"$old/MacOS/cami-update" stage "$v"
"$old/MacOS/cami-update" install "$v" 2147483647
test "$(plutil -extract CFBundleShortVersionString raw "$old/Info.plist")" = "$v"
codesign --verify --deep --strict "$tmp/Cami.app"
echo "Cami $v verificada con instalación de prueba local."
[ "$channel" != check ] || exit 0
test -s "cami/releases/$v.md"
test -z "$(git status --porcelain)" || { echo 'Guarda los cambios en Git antes de publicar.' >&2; exit 1; }
test "$(git rev-parse HEAD)" = "$(git rev-parse "refs/tags/v$v^{commit}")"
test "$(git rev-parse HEAD)" = "$(cat "$dir/source-commit")"
set -- "v$v" --repo Marcceron/Cami --verify-tag --title "Cami $v" --notes-file "cami/releases/$v.md" \
    "$dir/$base.dmg" "$dir/$base.zip" "$dir/$base.zip.sig" "$dir/SHA256SUMS.txt"
if [ "$channel" = preview ]; then
    gh release create "$@" --prerelease
else
    gh release create "$@" --latest
fi
