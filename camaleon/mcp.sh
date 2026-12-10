#!/bin/sh
# Stable MCP entry point inside the installed app. No fixed port or copied authentication token.
set -eu
entry=$0
while [ -L "$entry" ]; do
    entry_dir=$(CDPATH='' cd -P "$(dirname "$entry")" && pwd)
    link=$(/usr/bin/readlink "$entry")
    case "$link" in /*) entry="$link" ;; *) entry="$entry_dir/$link" ;; esac
done
bin_dir=$(CDPATH='' cd -P "$(dirname "$entry")" && pwd)
# The suite launcher invokes <app>-cli mcp; direct Codex registration invokes this wrapper alone.
if [ "${1:-}" = mcp ]; then shift; fi
# External clients should reconnect to the window, starting this same app when necessary.
# An explicit caller choice still wins; do not add a duplicate CLI option.
closed_choice=0
for arg do
    case "$arg" in --when-closed|--when-closed=*) closed_choice=1 ;; esac
done
if [ "$closed_choice" -eq 0 ]; then set -- "$@" --when-closed launch; fi
profile=$(/usr/libexec/PlistBuddy -c 'Print :LSEnvironment:FIGCRAFT_CONFIG_DIR' "$bin_dir/../Info.plist" 2>/dev/null || true)
if [ -z "$profile" ]; then profile="$HOME/Library/Application Support/FigCraft Camaleón"; fi
export FIGCRAFT_CONFIG_DIR="$profile"
state="$profile/state.json"
pref() { /usr/bin/plutil -extract "$1" raw -o - "$state" 2>/dev/null || true; }
default_folder="$HOME/Documents/ArtCraft/Agents/FigCraft"
read_folder=$(pref prefs.agents.readRoot)
write_folder=$(pref prefs.agents.writeRoot)
case "$read_folder" in ''|null) read_folder="$default_folder" ;; esac
case "$write_folder" in ''|null) write_folder="$default_folder" ;; esac
if [ "$read_folder" = "$default_folder" ] || [ "$write_folder" = "$default_folder" ]; then
    mkdir -p "$default_folder"
fi
exec "$bin_dir/figcraft-cli" mcp --require-live --automation-read-root "$read_folder" --automation-write-root "$write_folder" "$@"
