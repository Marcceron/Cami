#!/bin/sh
# Exercise real macOS code signing and bundle exchange in a temporary directory only.
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
swiftc -D CAMI_TEST main.swift -o "$tmp/updater"
swiftc sign.swift -o "$tmp/sign"
cd "$tmp"
./sign init test.key public
mkdir -p Cami.app/Contents/MacOS Cami.app/Contents/Resources releases/v0.30.1
echo 0.30.1 > Cami.app/Contents/Resources/CamiVersion.txt
cp public Cami.app/Contents/Resources/UpdateKey.pub
cp updater Cami.app/Contents/MacOS/cami-update
cp updater Cami.app/Contents/MacOS/cami
plist=Cami.app/Contents/Info.plist
plutil -create xml1 "$plist"
plutil -insert CFBundleIdentifier -string dev.marcceron.cami "$plist"
plutil -insert CFBundleExecutable -string cami "$plist"
plutil -insert CFBundleShortVersionString -string 0.30.1 "$plist"
codesign -fs - Cami.app/Contents/MacOS/cami-update
codesign -fs - Cami.app
name=cami-0.30.1-macos-aarch64.zip
zip=releases/v0.30.1/$name
ditto -c -k --keepParent Cami.app "$zip"
./sign sign test.key public "$zip"
plutil -replace CFBundleShortVersionString -string 0.30.0 "$plist"
helper="$PWD/Cami.app/Contents/MacOS/cami-update"
echo 0.30.0 > Cami.app/Contents/Resources/CamiVersion.txt
cp "$zip.sig" good.sig
echo invalid > "$zip.sig"
if "$helper" stage 0.30.1; then exit 1; fi
test ! -f "cache/0.30.1/$name"
mv good.sig "$zip.sig"
"$helper" stage 0.30.1
cmp "$zip" "cache/0.30.1/$name"
zip=cache/0.30.1/$name
"$helper" stage 0.30.1
if "$helper" stage 0.29.0; then exit 1; fi
cp "$zip" intact
echo tamper >> "$zip"
if "$helper" install 0.30.1 2147483647; then exit 1; fi
test "$(plutil -extract CFBundleShortVersionString raw "$plist")" = 0.30.0
mv intact "$zip"
"$helper" install 0.30.1 2147483647
test "$(plutil -extract CFBundleShortVersionString raw "$plist")" = 0.30.1
codesign --verify --deep --strict Cami.app
test ! -d cache/0.30.1
if "$helper" stage 0.30.1; then exit 1; fi
echo "Verified staging, cache reuse, upgrade, tamper rejection and downgrade rejection."
