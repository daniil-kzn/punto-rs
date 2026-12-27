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
pub async fn verify(app: adw::Application, activated: Rc<Cell<bool>>) {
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
        let note = gio::Notification::new("Punto RS");
        note.set_body(Some(
            "Не удалось активировать источник ввода. Выберите Punto RS в меню раскладок GNOME.",
        ));
        app.send_notification(Some("startup"), &note);
    }
}
