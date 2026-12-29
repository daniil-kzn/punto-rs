#!/bin/bash
# Test the installed launch sequence against private GNOME settings and IBus.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export HOME=$work XDG_RUNTIME_DIR=$work/run XDG_CACHE_HOME=$work/cache
export XDG_CONFIG_HOME=$work/config XDG_DATA_HOME=$work/data GSETTINGS_BACKEND=keyfile
export IBUS_ADDRESS="unix:path=$work/ibus" PUNTO_CONFIG=$work/preferences.txt
export IBUS_COMPONENT_PATH="/usr/share/ibus/component:$work/components"
export GTK_A11Y=none GSK_RENDERER=cairo GIO_USE_VFS=local
unset WAYLAND_DISPLAY DISPLAY
mkdir -p "$XDG_RUNTIME_DIR" "$work/components" "$XDG_CONFIG_HOME/autostart"
cp data/preferences.txt "$PUNTO_CONFIG"
sed "s|@BINARY@|$PWD/dist/punto-rs|" gnome/punto-rs.xml.in >"$work/components/punto-rs.xml"
schema=org.gnome.desktop.input-sources
base="[('xkb', 'us'), ('xkb', 'ru')]"
all="[('ibus', 'punto-rs'), ('xkb', 'us'), ('xkb', 'ru')]"
marker="$XDG_CONFIG_HOME/autostart/io.github.puntors.Settings.desktop"
gsettings set "$schema" sources "$all"
gsettings set "$schema" mru-sources "$base"
dist/punto-settings --prepare-login
[[ $(gsettings get "$schema" mru-sources) == "$base" ]]
touch "$marker"
gsettings set "$schema" sources "$base"
dist/punto-settings --prepare-login
[[ $(gsettings get "$schema" mru-sources) == "$base" ]]
gsettings set "$schema" sources "$all"
for first in us ru; do
    other=ru
    if [[ $first == ru ]]; then other=us; fi
    gsettings set "$schema" mru-sources "[('xkb', '$first'), ('ibus', 'punto-rs'), ('xkb', '$other')]"
    dist/punto-settings --prepare-login
    dist/punto-settings --prepare-login
    [[ $(gsettings get "$schema" mru-sources) == "[('ibus', 'punto-rs'), ('xkb', '$first'), ('xkb', '$other')]" ]]
    [[ $(gsettings get "$schema" sources) == "$all" ]]
done
echo "Login order, opt-out and removed source passed"
for engine in xkb:us::eng xkb:ru::rus; do
    export engine
    export IBUS_ADDRESS="unix:path=$HOME/ibus-${engine:4:2}"
    timeout 30 dbus-run-session -- xvfb-run -a bash -eu -c '
        dist/punto-settings --background &
        gui=$!
        trap "kill $gui 2>/dev/null || true" EXIT
        if [[ "$engine" == xkb:ru::rus ]]; then sleep 3; fi
        ibus-daemon --single --address="$IBUS_ADDRESS" --cache=none --panel=disable --config=disable --emoji-extension=disable &
        bus=$!
        trap "kill $gui $bus 2>/dev/null || true" EXIT
        for _ in {1..100}; do ibus list-engine --name-only 2>/dev/null | grep -qx punto-rs && break; sleep .03; done
        ibus engine "$engine"
        for _ in {1..80}; do
            if [[ $(ibus engine) == punto-rs ]]; then break; fi
            sleep .15
        done
        [[ $(ibus engine) == punto-rs ]]
        gdbus call --session --dest io.github.puntors.Engine --object-path /io/github/puntors/Engine --method org.gtk.Actions.DescribeAll | grep -q "<(true,"
        sleep .4
        ibus engine "$engine"
        dist/punto-settings
        sleep 3
        [[ $(ibus engine) == "$engine" ]]
        kill -0 "$gui"
        echo "$engine: startup, engine status and manual switching passed"
    '
done

# Exercise the same shortcut and exit actions as the single-indicator menu.
export IBUS_ADDRESS="unix:path=$HOME/ibus-single"
export schema base
export only="[('ibus', 'punto-rs')]"
export wm=org.gnome.desktop.wm.keybindings
export media=org.gnome.settings-daemon.plugins.media-keys
export custom=/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/punto-rs/
export binding="$media.custom-keybinding:$custom"
printf '\nsingle_indicator on\n' >> "$PUNTO_CONFIG"
gsettings set "$wm" switch-input-source "['<Alt>z']"
gsettings set "$media" custom-keybindings "['/other/']"
timeout 35 dbus-run-session -- xvfb-run -a bash -eu -c '
    ibus-daemon --single --address="$IBUS_ADDRESS" --cache=none --panel=disable --config=disable --emoji-extension=disable &
    bus=$!
    trap "kill $bus 2>/dev/null || true" EXIT
    for run in 1 2; do
        dist/punto-settings --background &
        gui=$!
        for _ in {1..80}; do
            if [[ $(ibus engine 2>/dev/null || true) == punto-rs && $(gsettings get "$schema" sources) == "$only" ]]; then break; fi
            sleep .15
        done
        [[ $(gsettings get "$schema" sources) == "$only" ]]
        [[ $(ibus engine) == punto-rs ]]
        [[ $(gsettings get "$wm" switch-input-source) == "@as []" ]]
        [[ $(gsettings get "$media" custom-keybindings) == *"$custom"* ]]
        [[ $(gsettings get "$binding" binding) == *"<Alt>z"* ]]
        /usr/bin/python3 -c "from gi.repository import Gio; import shlex,subprocess,os; subprocess.run(shlex.split(Gio.Settings.new_with_path(os.environ[\"media\"]+\".custom-keybinding\",os.environ[\"custom\"]).get_string(\"command\")), check=True)"
        gdbus call --session --dest io.github.puntors.Engine --object-path /io/github/puntors/Engine --method org.gtk.Actions.Describe status | grep -q RU
        gdbus call --session --dest io.github.puntors.Engine --object-path /io/github/puntors/Engine --method org.gtk.Actions.Activate english "[]" "{}"
        gapplication action io.github.puntors.Settings quit
        wait "$gui"
        [[ $(gsettings get "$schema" sources) == "$base" ]]
        [[ $(gsettings get "$wm" switch-input-source) == *"<Alt>z"* ]]
        [[ $(gsettings get "$media" custom-keybindings) != *"$custom"* ]]
        [[ $(gsettings get "$media" custom-keybindings) == *"/other/"* ]]
    done
    echo "Single indicator, Alt+Z, quit and restart passed"
'
