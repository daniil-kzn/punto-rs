# Punto RS

Automatic English ↔ Russian keyboard layout correction for GNOME.

## System requirements

- Tested on Ubuntu 26.04 LTS (x86-64) with GNOME, Wayland, IBus and systemd user services.
- Building the settings app requires GTK 4 and libadwaita 1.6 or newer. Ubuntu 24.04 ships libadwaita 1.5.
- Install [Rust and Cargo](https://rustup.rs/) using the stable toolchain. Tested with Rust 1.101.

## Installation

Run these commands as your desktop user. Only package installation needs sudo. If you already set `IBUS_COMPONENT_PATH`, merge your paths into `gnome/50-punto-rs.conf` before installing.

```bash
sudo apt install git build-essential pkg-config ibus libxkbcommon0 libgtk-4-dev libadwaita-1-dev gnome-session-canberra
git clone https://github.com/daniil-kzn/punto-rs.git
cd punto-rs
cargo build --locked --release --features desktop

(
set -eu
case "$HOME" in *[!a-zA-Z0-9_./-]*) echo "Use a standard home path for these templates"; exit 1 ;; esac
share="$HOME/.local/share"
app="$share/punto-rs"
units="$HOME/.config/systemd/user"
id=io.github.puntors.Settings
install -dm700 "$app" "$app/component"
mkdir -p "$share/applications"
install -m700 target/release/punto-rs target/release/punto-settings "$app/"
test -e "$app/preferences.txt" || install -m600 data/preferences.txt "$app/"
install -m644 data/NOTICE.md "$app/"
sed "s|@BINARY@|$app/punto-rs|" gnome/punto-rs.xml.in > "$app/component/punto-rs.xml"
sed "s|@BINARY@|$app/punto-settings|" "gnome/$id.desktop.in" > "$share/applications/$id.desktop"
install -Dm644 "gnome/$id.svg" "$share/icons/hicolor/scalable/apps/$id.svg"
install -Dm644 gnome/50-punto-rs.conf "$units/org.freedesktop.IBus.session.GNOME.service.d/50-punto-rs.conf"
install -Dm644 gnome/punto-rs-login.service "$units/punto-rs-login.service"
systemctl --user daemon-reload
systemctl --user enable punto-rs-login.service
)
```

1. Log out and back in. Open **Settings → Keyboard → Input Sources**, add **Punto RS (EN / RU)** under English and select **PS**.
2. Run `ibus engine` to verify that it returns `punto-rs`. Type `ghbdtn` followed by a space in a text editor. It should become `привет`.
3. Open **Punto RS** from the app launcher to configure shortcuts or enable automatic startup at login.
