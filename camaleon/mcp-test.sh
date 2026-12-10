#!/bin/sh
# Exercise the external entry point without starting an app or reading real account settings.
set -eu
repo=$(CDPATH='' cd -P "$(dirname "$0")/.." && pwd)
fixture=$(mktemp -d "${TMPDIR:-/tmp}/camaleon-mcp-test.XXXXXX")
trap 'rm -rf "$fixture"' EXIT
bundle="$fixture/Camaleón prueba.app"
profile="$fixture/profile"
bin="$bundle/Contents/MacOS"
mkdir -p "$bin" "$profile" "$fixture/read" "$fixture/write"
cp "$repo/camaleon/mcp.sh" "$bin/figcraft-codex-mcp"
chmod +x "$bin/figcraft-codex-mcp"
cat > "$bundle/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>LSEnvironment</key><dict><key>FIGCRAFT_CONFIG_DIR</key><string>$profile</string></dict></dict></plist>
PLIST
printf '{"prefs":{"agents":{"readRoot":"%s/read","writeRoot":"%s/write"}}}\n' "$fixture" "$fixture" > "$profile/state.json"
cat > "$bin/figcraft-cli" <<'CLI'
#!/bin/sh
set -eu
printf '%s\n' "$@" > "$MCP_TEST_OUTPUT"
printf '%s\n' "$FIGCRAFT_CONFIG_DIR" > "$MCP_TEST_OUTPUT.profile"
CLI
chmod +x "$bin/figcraft-cli"
export MCP_TEST_OUTPUT="$fixture/args"
mode() { awk 'previous { print; exit } $0 == "--when-closed" { previous=1 }' "$MCP_TEST_OUTPUT"; }
"$bin/figcraft-codex-mcp"
[ "$(mode)" = launch ]
[ "$(cat "$MCP_TEST_OUTPUT.profile")" = "$profile" ]
[ "$(awk '$0 == "--require-live" { n++ } END { print n+0 }' "$MCP_TEST_OUTPUT")" = 1 ]
"$bin/figcraft-codex-mcp" mcp --when-closed error
[ "$(mode)" = error ]
[ "$(awk '$0 == "mcp" { n++ } END { print n+0 }' "$MCP_TEST_OUTPUT")" = 1 ]
[ "$(awk '$0 == "--when-closed" { n++ } END { print n+0 }' "$MCP_TEST_OUTPUT")" = 1 ]
"$bin/figcraft-codex-mcp" --when-closed=error
[ "$(awk '/^--when-closed/ { n++ } END { print n+0 }' "$MCP_TEST_OUTPUT")" = 1 ]
ln -s 'Camaleón prueba.app/Contents/MacOS/figcraft-codex-mcp' "$fixture/mcp-entry"
"$fixture/mcp-entry"
[ "$(mode)" = launch ]
[ "$(cat "$MCP_TEST_OUTPUT.profile")" = "$profile" ]
printf '%s\n' 'MCP: inicio automático, opción explícita, perfil y enlace simbólico correctos.'
