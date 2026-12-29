use adw::prelude::*;
use gio::glib;
use std::{cell::Cell, rc::Rc, time::Duration};

pub(super) fn settings(id: &str) -> Option<gio::Settings> {
    let schema = gio::SettingsSchemaSource::default()?.lookup(id, true)?;
    Some(gio::Settings::new_full(
        &schema,
        None::<&gio::SettingsBackend>,
        None,
    ))
}

type Source = (String, String);

fn punto() -> Source {
    ("ibus".into(), "punto-rs".into())
}

fn sources(settings: &gio::Settings, key: &str) -> Vec<Source> {
    settings.value(key).get().unwrap_or_default()
}

// GNOME Shell reads this list on IBus readiness, before XDG autostart.
pub fn prepare() -> Result<(), glib::BoolError> {
    if !super::window::autostart_path().is_file() {
        return Ok(());
    }
    let Some(settings) = settings("org.gnome.desktop.input-sources") else {
        return Ok(());
    };
    let target = punto();
    if !sources(&settings, "sources").contains(&target) {
        return Ok(());
    }
    let mut order = sources(&settings, "mru-sources");
    if order.first() != Some(&target) {
        order.retain(|s| s != &target);
        order.insert(0, target);
        settings.set_value("mru-sources", &order.to_variant())?;
        gio::Settings::sync();
    }
    Ok(())
}

// Rely on the engine's own enable signal, not just the CLI exit status.
// Stop permanently on first success so later manual switches stay in effect.
pub async fn verify(app: adw::Application, activated: Rc<Cell<bool>>, managed: bool) {
    let Some(settings) = settings("org.gnome.desktop.input-sources") else {
        return;
    };
    for delay in [2, 2, 3, 5, 8, 10] {
        glib::timeout_future(Duration::from_secs(delay)).await;
        if activated.get() || !sources(&settings, "sources").contains(&punto()) {
            return;
        }
        let args = [
            "/usr/bin/timeout",
            "-k",
            "1",
            "3",
            "/usr/bin/ibus",
            "engine",
            "punto-rs",
        ];
        if let Ok(process) = gio::Subprocess::newv(
            &args.map(|s| s.as_ref()),
            gio::SubprocessFlags::STDERR_SILENCE | gio::SubprocessFlags::STDOUT_SILENCE,
        ) {
            let _ = process.wait_check_future().await;
        }
    }
    glib::timeout_future(Duration::from_secs(2)).await;
    if !activated.get() {
        if managed {
            let _ = single(false);
        }
        let note = gio::Notification::new("Punto RS");
        note.set_body(Some(
            "Не удалось активировать источник ввода. Выберите Punto RS в меню раскладок GNOME.",
        ));
        app.send_notification(Some("startup"), &note);
    }
}

// A single, property-free IBus source hides GNOME's duplicate indicator.
// Only manage the EN/RU pair. Leave other layouts and shortcuts untouched.
const CUSTOM: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/punto-rs/";
const COMMAND: &str = "/usr/bin/gdbus call --session --dest io.github.puntors.Engine --object-path /io/github/puntors/Engine --method org.gtk.Actions.Activate toggle-layout [] {}";

fn native() -> Vec<Source> {
    ["us", "ru"]
        .map(|lang| ("xkb".into(), lang.into()))
        .to_vec()
}

fn shortcut(on: bool) -> Result<(), glib::BoolError> {
    let Some(wm) = settings("org.gnome.desktop.wm.keybindings") else {
        return Ok(());
    };
    let Some(media) = settings("org.gnome.settings-daemon.plugins.media-keys") else {
        return Ok(());
    };
    let Some(schema) = gio::SettingsSchemaSource::default().and_then(|s| {
        s.lookup(
            "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding",
            true,
        )
    }) else {
        return Ok(());
    };
    let binding = gio::Settings::new_full(&schema, None::<&gio::SettingsBackend>, Some(CUSTOM));
    let mut list = media
        .value("custom-keybindings")
        .get::<Vec<String>>()
        .unwrap_or_default();
    let keys = wm.strv("switch-input-source");
    let registered = list.iter().any(|path| path == CUSTOM);
    if on {
        if registered
            || keys.len() != 1
            || keys[0] != "<Alt>z"
            || !binding.string("command").is_empty() && binding.string("command") != COMMAND
        {
            return Ok(());
        }
        binding.set_string("name", "Punto RS EN / RU")?;
        binding.set_string("command", COMMAND)?;
        binding.set_string("binding", "<Alt>z")?;
        wm.set_strv("switch-input-source", Vec::<String>::new())?;
        list.push(CUSTOM.into());
        if let Err(err) = media.set_value("custom-keybindings", &list.to_variant()) {
            wm.set_strv("switch-input-source", ["<Alt>z"])?;
            return Err(err);
        }
    } else if registered && binding.string("command") == COMMAND {
        list.retain(|path| path != CUSTOM);
        media.set_value("custom-keybindings", &list.to_variant())?;
        if keys.is_empty() {
            wm.set_strv("switch-input-source", ["<Alt>z"])?;
        }
        for key in ["name", "command", "binding"] {
            binding.reset(key);
        }
    }
    Ok(())
}

pub(super) fn single(on: bool) -> Result<bool, glib::BoolError> {
    let Some(input) = settings("org.gnome.desktop.input-sources") else {
        return Ok(false);
    };
    let current = sources(&input, "sources");
    let only = vec![punto()];
    let pair = native();
    if on {
        if current != only
            && current
                .iter()
                .filter(|s| **s != punto())
                .cloned()
                .collect::<Vec<_>>()
                != pair
        {
            return Ok(false);
        }
        shortcut(true)?;
        if let Err(err) = input.set_value("sources", &only.to_variant()) {
            shortcut(false)?;
            return Err(err);
        }
    } else {
        shortcut(false)?;
        if current == only {
            input.set_value("sources", &pair.to_variant())?;
            input.set_value("mru-sources", &pair.to_variant())?;
        }
    }
    gio::Settings::sync();
    Ok(on)
}
