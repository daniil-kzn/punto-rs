mod login;
mod tray;
mod window;
use adw::prelude::*;
use gio::glib;
use ksni::blocking::TrayMethods;
use punto_rs::{
    Preferences,
    settings::{BUS, OBJECT, config_path},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

const ID: &str = "io.github.puntors.Settings";
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    #[default]
    Offline,
    Inactive,
    Paused,
    En,
    Ru,
}
impl Status {
    fn from_variant(state: &glib::Variant) -> Self {
        match state.get::<(bool, bool, String)>() {
            Some((false, _, _)) => Self::Inactive,
            Some((true, true, _)) => Self::Paused,
            Some((true, false, s)) if s == "EN" => Self::En,
            Some((true, false, s)) if s == "RU" => Self::Ru,
            _ => Self::Offline,
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Offline => "Движок не запущен",
            Self::Inactive => "Выбран другой источник",
            Self::Paused => "На паузе",
            Self::En => "Английская раскладка",
            Self::Ru => "Русская раскладка",
        }
    }
    fn code(self) -> &'static str {
        match self {
            Self::Ru => "RU",
            Self::En => "EN",
            Self::Paused => "EN",
            _ => "–",
        }
    }
    fn active(self) -> bool {
        matches!(self, Self::Paused | Self::En | Self::Ru)
    }
    fn button(self) -> &'static str {
        if self == Self::Paused {
            "Продолжить"
        } else {
            "Приостановить"
        }
    }
}

enum Event {
    Show(Option<String>),
    Select(&'static str),
    Pause,
    ClearLearning,
    Quit,
    Status(Status),
}

fn watch(tx: async_channel::Sender<Event>) -> Rc<RefCell<Option<gio::DBusActionGroup>>> {
    let group = Rc::new(RefCell::new(None));
    let online = group.clone();
    let offline = group.clone();
    let lost = tx.clone();
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return group;
    };
    gio::bus_watch_name_on_connection(
        &bus,
        BUS,
        gio::BusNameWatcherFlags::NONE,
        move |conn, _, owner| {
            let proxy = gio::DBusActionGroup::get(&conn, Some(owner), OBJECT);
            let change = tx.clone();
            proxy.connect_action_state_changed(Some("status"), move |_, _, v| {
                let _ = change.try_send(Event::Status(Status::from_variant(v)));
            });
            let first = tx.clone();
            proxy.connect_action_added(Some("status"), move |group, _| {
                if let Some(v) = group.action_state("status") {
                    let _ = first.try_send(Event::Status(Status::from_variant(&v)));
                }
            });
            proxy.list_actions();
            online.replace(Some(proxy));
        },
        move |_, _| {
            offline.replace(None);
            let _ = lost.try_send(Event::Status(Status::Offline));
        },
    );
    group
}

fn start(app: &adw::Application, background: bool) {
    let activated = Rc::new(Cell::new(false));
    let (tx, rx) = async_channel::unbounded();
    let remote = watch(tx.clone());
    let tray = tray::Indicator {
        state: Status::Offline,
        sender: tx.clone(),
    }
    .assume_sni_available(true)
    .spawn();
    let requested = config_path()
        .and_then(|path| Preferences::load(&path).ok())
        .is_some_and(|p| p.settings.single_indicator);
    let managed = requested
        && tray.is_ok()
        && login::single(true).unwrap_or_else(|e| {
            eprintln!("Punto RS: {e}");
            false
        });
    if managed {
        app.connect_shutdown(|_| {
            if let Err(e) = login::single(false) {
                eprintln!("Punto RS: {e}");
            }
        });
        let quit = gio::SimpleAction::new("quit", None);
        let sender = tx.clone();
        quit.connect_activate(move |_, _| {
            let _ = sender.try_send(Event::Quit);
        });
        app.add_action(&quit);
    }
    if background || managed {
        glib::spawn_future_local(login::verify(app.clone(), activated.clone(), managed));
    }
    let ui = window::Window::new(app, tx, tray.is_ok());
    let app = app.clone();
    glib::spawn_future_local(async move {
        let mut last = Status::Offline;
        while let Ok(event) = rx.recv().await {
            match event {
                Event::Show(token) => {
                    if let Some(id) = token {
                        ui.win.set_startup_id(&id);
                    }
                    ui.win.present();
                }
                Event::Quit => {
                    app.quit();
                    break;
                }
                Event::ClearLearning => {
                    if let Some(group) = remote.borrow().as_ref() {
                        group.activate_action("clear-learning", None);
                    }
                }
                Event::Select(action) => {
                    if let Some(group) = remote.borrow().as_ref() {
                        group.activate_action(action, None);
                    }
                }
                Event::Pause => {
                    if let Some(group) = remote.borrow().as_ref() {
                        group.activate_action("pause", None);
                    }
                }
                Event::Status(state) => {
                    if state.active() {
                        activated.set(true);
                    }
                    ui.set_status(state);
                    if let Ok(handle) = &tray {
                        handle.update(|t| t.state = state);
                    }
                    if matches!(
                        (last, state),
                        (Status::En, Status::Ru) | (Status::Ru, Status::En)
                    ) {
                        alert(&app, state);
                    }
                    last = state;
                }
            }
        }
    });
}

fn alert(app: &adw::Application, state: Status) {
    let Some(prefs) = config_path().and_then(|path| Preferences::load(&path).ok()) else {
        return;
    };
    if prefs.settings.notify {
        let note = gio::Notification::new("Punto RS");
        note.set_body(Some(state.title()));
        app.send_notification(Some("layout"), &note);
    }
    if prefs.settings.sound {
        let _ = gio::Subprocess::newv(
            &[
                "/usr/bin/canberra-gtk-play".as_ref(),
                "-i".as_ref(),
                "audio-volume-change".as_ref(),
            ],
            gio::SubprocessFlags::STDERR_SILENCE,
        );
    }
}

fn main() -> glib::ExitCode {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--prepare-login")
    {
        return match login::prepare() {
            Ok(()) => glib::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("Punto RS: {e}");
                glib::ExitCode::FAILURE
            }
        };
    }
    let background = std::env::args_os().any(|a| a == "--background");
    glib::set_application_name("Punto RS");
    let app = adw::Application::builder()
        .application_id(ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    app.connect_startup(move |app| start(app, background));
    app.connect_activate(|app| {
        if let Some(w) = app.windows().first() {
            w.present()
        }
    });
    app.connect_command_line(|app, line| {
        if !line.arguments().iter().any(|a| a == "--background") {
            app.activate();
        }
        glib::ExitCode::SUCCESS
    });
    app.run()
}

#[test]
fn indicator_follows_engine_state() {
    for (enabled, paused, lang, expected) in [
        (false, false, "EN", Status::Inactive),
        (true, true, "RU", Status::Paused),
        (true, false, "EN", Status::En),
        (true, false, "RU", Status::Ru),
        (true, false, "?", Status::Offline),
    ] {
        assert_eq!(
            Status::from_variant(&(enabled, paused, lang).to_variant()),
            expected
        );
    }
}
