#!/bin/bash
# Keep the entire test off the desktop bus. Only synthetic input enters this context.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
binary=$(realpath "${1:-dist/punto-rs}")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export HOME=$work XDG_RUNTIME_DIR=$work/run XDG_CACHE_HOME=$work/cache
export XDG_CONFIG_HOME=$work/config XDG_DATA_HOME=$work/data GSETTINGS_BACKEND=memory
mkdir "$XDG_RUNTIME_DIR"
unset IBUS_ADDRESS DISPLAY WAYLAND_DISPLAY
export PUNTO_CONFIG=$work/preferences.txt
install -m600 data/preferences.txt "$PUNTO_CONFIG"
export IBUS_ADDRESS="unix:path=$work/ibus"
timeout 35 dbus-run-session -- bash -eu -c '
    ibus-daemon --single --address="$IBUS_ADDRESS" --cache=none --panel=disable --config=disable --emoji-extension=disable &
    bus=$!
    trap "kill $bus 2>/dev/null || true" EXIT
    for _ in {1..100}; do [[ -S "$HOME/ibus" ]] && break; sleep 0.03; done
    [[ -S "$HOME/ibus" ]]
    G_DEBUG=fatal-criticals "$1" --register &
    engine=$!
    trap "kill $bus $engine 2>/dev/null || true" EXIT
    /usr/bin/python3 tests/ibus.py
    kill "$bus"
    wait "$engine"
' -- "$binary"
