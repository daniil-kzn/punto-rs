// The engine and the monitor dispatch on the IBus main context. Only the
// layout and two booleans are exported. There is no input or file API.
use super::{Content, Field, Output};
use gio::{glib, prelude::*};
use punto_rs::{
    Detector, Layout, Learning, Preferences,
    settings::{BUS, OBJECT, config_path},
};
use std::cell::{OnceCell, RefCell};

thread_local! {static SESSION:OnceCell<RefCell<Runtime>>=const{OnceCell::new()};}

struct Runtime {
    detector: Detector,
    active: bool,
    paused: bool,
    layout: Layout,
    status: gio::SimpleAction,
    _monitor: Option<gio::FileMonitor>,
    connection: Option<gio::DBusConnection>,
    learning: Learning,
    suggestions: Option<(String, gio::DBusActionGroup)>,
}

impl Runtime {
    fn publish(&self) {
        let lang = if self.layout == Layout::En {
            "EN"
        } else {
            "RU"
        };
        let state = (self.active, self.paused, lang).to_variant();
        if self.status.state().as_ref() != Some(&state) {
            self.status.set_state(&state);
        }
    }
}

fn update(f: impl FnOnce(&mut Runtime)) {
    SESSION.with(|s| {
        if let Some(cell) = s.get()
            && let Ok(mut r) = cell.try_borrow_mut()
        {
            f(&mut r);
            r.publish();
        }
    })
}

pub fn start(detector: Detector) -> Result<(), String> {
    let status =
        gio::SimpleAction::new_stateful("status", None, &(false, false, "EN").to_variant());
    status.set_enabled(false);
    let actions = gio::SimpleActionGroup::new();
    actions.add_action(&status);
    for (name, requested) in [
        ("english", Some(Layout::En)),
        ("russian", Some(Layout::Ru)),
        ("toggle-layout", None),
    ] {
        let action = gio::SimpleAction::new(name, None);
        action.connect_activate(move |_, _| {
            update(|r| {
                if r.active {
                    r.layout = requested.unwrap_or_else(|| r.layout.opposite());
                    r.paused = false;
                }
            })
        });
        actions.add_action(&action);
    }
    let pause = gio::SimpleAction::new("pause", None);
    pause.connect_activate(|_, _| update(|r| r.paused = !r.paused));
    actions.add_action(&pause);
    let clear = gio::SimpleAction::new("clear-learning", None);
    clear.connect_activate(|_, _| update(|r| r.learning = Learning::default()));
    actions.add_action(&clear);
    let connection = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok();
    if let Some(bus) = &connection
        && bus.export_action_group(OBJECT, &actions).is_ok()
    {
        gio::bus_watch_name_on_connection(
            bus,
            "io.github.puntors.Settings",
            gio::BusNameWatcherFlags::NONE,
            |conn, _, owner| {
                let group =
                    gio::DBusActionGroup::get(&conn, Some(owner), "/io/github/puntors/Settings");
                group.list_actions();
                update(|r| r.suggestions = Some((owner.to_owned(), group)));
            },
            |_, _| update(|r| r.suggestions = None),
        );
        gio::bus_own_name_on_connection(
            bus,
            BUS,
            gio::BusNameOwnerFlags::NONE,
            |_, _| {},
            |_, _| {},
        );
    }
    let monitor = config_path().and_then(|path| {
        let monitor = gio::File::for_path(&path)
            .monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE)
            .ok()?;
        monitor.connect_changed(move |_, _, _, _| {
            if let Ok(p) = Preferences::load(&path) {
                update(|r| {
                    if p.settings.enabled != r.detector.settings().enabled {
                        r.paused = !p.settings.enabled;
                    }
                    if r.detector.learned_changed(&p)
                        || p.settings.learning != r.detector.settings().learning
                        || p.settings.repetitions != r.detector.settings().repetitions
                    {
                        r.learning = Learning::default();
                    }
                    r.detector.update_preferences(p);
                });
            }
        });
        Some(monitor)
    });
    let runtime = Runtime {
        active: false,
        paused: !detector.settings().enabled,
        layout: Layout::En,
        detector,
        status,
        _monitor: monitor,
        connection,
        learning: Learning::default(),
        suggestions: None,
    };
    runtime.publish();
    SESSION.with(|s| {
        s.set(RefCell::new(runtime))
            .map_err(|_| "Already running".into())
    })
}

pub fn active(active: bool) {
    update(|r| {
        r.active = active;
    })
}

pub fn key(field: &mut Field, content: Content, key: u32, state: u32) -> Output {
    SESSION.with(|s| {
        let Some(cell) = s.get() else {
            return Output::Pass;
        };
        let Ok(mut r) = cell.try_borrow_mut() else {
            return Output::Pass;
        };
        field.bypass = r.paused;
        let r = &mut *r;
        // Only a completed explicit correction in an ordinary field counts.
        // Suggestions are sent once to the settings app, never in status or logs.
        if key == 0x20
            && state & !(2 | 16) == 0
            && !r.paused
            && field.focused
            && content.purpose == Content::TEXT
            && content.allowed(false) // Never learn from PRIVATE, even with correction enabled.
            && let Some(bus) = &r.connection
            && let Some((word, switch)) = r.learning.observe(&field.buffer, &r.detector)
        {
            let token = r.learning.offer_key(&word, switch);
            if let Some((owner, group)) = &r.suggestions
                && group.is_action_enabled("suggest")
            {
                let data = (word.as_str(), switch).to_variant();
                let args = (
                    "suggest",
                    vec![data],
                    std::collections::HashMap::<String, glib::Variant>::new(),
                )
                    .to_variant();
                bus.call(
                    Some(owner),
                    "/io/github/puntors/Settings",
                    "org.gtk.Actions",
                    "Activate",
                    Some(&args),
                    None,
                    gio::DBusCallFlags::NO_AUTO_START,
                    1000,
                    gio::Cancellable::NONE,
                    move |result| {
                        if result.is_err() {
                            update(|r| r.learning.undelivered(token));
                        }
                    },
                );
            } else {
                r.learning.undelivered(token);
            }
        }
        // The tray selects the layout of the next word. Never rewrite a
        // pending composition or inspect the contents of protected fields.
        let pending = r.layout != field.buffer.layout() && !field.buffer.is_empty();
        if !pending && field.buffer.layout() != r.layout {
            field.buffer.toggle(&r.detector);
        }
        let output = field.key(&r.detector, content, key, state);
        let layout = if pending {
            r.layout
        } else {
            field.buffer.layout()
        };
        if field.bypass != r.paused || layout != r.layout {
            r.paused = field.bypass;
            r.layout = layout;
            r.publish();
        }
        output
    })
}
