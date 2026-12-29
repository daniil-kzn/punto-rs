use super::{Event, ID, Status};
#[path = "learning.rs"]
mod learning;
use adw::prelude::*;
use gio::glib;
use gtk::Orientation::{Horizontal, Vertical};
use punto_rs::{
    Preferences,
    settings::{CHORDS, KEYS, OPTIONS, config_path, editor},
};
use std::{cell::Cell, fs, path::PathBuf};

pub struct Window {
    pub win: adw::ApplicationWindow,
    state: adw::ActionRow,
    badge: gtk::Label,
    pause: gtk::Button,
    engine: adw::ActionRow,
    footer: gtk::Label,
}

fn group(page: &adw::PreferencesPage, title: &str) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::builder().title(title).build();
    page.add(&g);
    g
}
fn info(g: &adw::PreferencesGroup, title: &str, subtitle: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .use_markup(false)
        .title(title)
        .subtitle(subtitle)
        .build();
    g.add(&row);
    row
}
fn toast(overlay: &adw::ToastOverlay, error: &str) {
    overlay.add_toast(adw::Toast::builder().title(error).use_markup(false).build());
}
fn save(kind: &str, value: &str, remove: bool) -> Result<Preferences, String> {
    editor::edit(
        &config_path().ok_or("Нет файла настроек")?,
        kind,
        value,
        remove,
    )
}
pub(super) fn autostart_path() -> PathBuf {
    glib::user_config_dir()
        .join("autostart")
        .join(format!("{ID}.desktop"))
}
fn remove_autostart(path: &std::path::Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
#[test]
fn disabling_missing_autostart_is_idempotent() {
    let path = std::env::temp_dir().join(glib::uuid_string_random().as_str());
    remove_autostart(&path).unwrap();
    remove_autostart(&path).unwrap();
}

fn autostart(on: bool) -> Result<(), String> {
    let path = autostart_path();
    if !on {
        return remove_autostart(&path).map_err(|e| e.to_string());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_str().ok_or("Путь не поддерживается")?;
    if exe.contains(['"', '\n', '\r', '%', '\\', '$', '`']) {
        return Err("Путь не поддерживается".into());
    }
    fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    editor::atomic_write(
        &path,
        &format!("[Desktop Entry]\nType=Application\nName=Punto RS\nExec=\"{exe}\" --background\n"),
    )
    .map_err(|e| e.to_string())
}

fn toggle(
    g: &adw::PreferencesGroup,
    overlay: &adw::ToastOverlay,
    title: &str,
    subtitle: &str,
    key: &'static str,
    active: bool,
) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder()
        .title(title)
        .subtitle(subtitle)
        .active(active)
        .build();
    let overlay = overlay.downgrade();
    let saved = Cell::new(active);
    row.connect_active_notify(move |row| {
        let on = row.is_active();
        if saved.get() == on {
            return;
        }
        let result = if key == "startup" {
            autostart(on)
        } else {
            save(key, if on { "on" } else { "off" }, false).map(|_| ())
        };
        match result {
            Ok(()) => saved.set(on),
            Err(e) => {
                row.set_active(saved.get());
                if let Some(o) = overlay.upgrade() {
                    toast(&o, &e);
                }
            }
        }
    });
    g.add(&row);
    row
}

fn choice(
    g: &adw::PreferencesGroup,
    overlay: &adw::ToastOverlay,
    title: &str,
    key: &'static str,
    values: &'static [&'static str],
    labels: &[&str],
    initial: u32,
) {
    let row = adw::ComboRow::builder()
        .title(title)
        .model(&gtk::StringList::new(labels))
        .selected(initial)
        .build();
    let overlay = overlay.downgrade();
    let saved = Cell::new(initial);
    row.connect_selected_notify(move |row| {
        let index = row.selected();
        if saved.get() == index {
            return;
        }
        let Some(value) = values.get(index as usize) else {
            return;
        };
        match save(key, value, false) {
            Ok(_) => saved.set(index),
            Err(e) => {
                row.set_selected(saved.get());
                if let Some(o) = overlay.upgrade() {
                    toast(&o, &e);
                }
            }
        }
    });
    g.add(&row);
}

fn recognition(page: &adw::PreferencesPage, overlay: &adw::ToastOverlay, prefs: &Preferences) {
    use punto_rs::{Detector, settings::Sensitivity};
    let options = group(page, "Автоматическая коррекция");
    let s = prefs.settings;
    use punto_rs::settings::Mode;
    choice(
        &options,
        overlay,
        "Алгоритм",
        "mode",
        &["original", "enhanced", "hybrid"],
        &["Original (реконструкция)", "Enhanced", "Hybrid"],
        match s.mode {
            Mode::Original => 0,
            Mode::Enhanced => 1,
            Mode::Hybrid => 2,
        },
    );
    let selected = match s.sensitivity {
        Sensitivity::Low => 0,
        Sensitivity::Normal => 1,
        Sensitivity::High => 2,
    };
    choice(
        &options,
        overlay,
        "Чувствительность",
        "sensitivity",
        &["low", "normal", "high"],
        &["Низкая", "Обычная", "Высокая"],
        selected,
    );
    const LENGTHS: &[&str] = &["1", "2", "3", "4", "5", "6", "7", "8"];
    choice(
        &options,
        overlay,
        "Минимум символов",
        "min_length",
        LENGTHS,
        LENGTHS,
        u32::from(s.min_length - 1),
    );
    toggle(
        &options,
        overlay,
        "Сочетания букв",
        "Учитывать группы из 2–4 символов в обоих языках",
        "ngrams",
        s.ngrams,
    );
    options.set_description(Some("Original использует словарь без опечаток и N-грамм. Enhanced учитывает частоты, Hybrid дополнительно усиливает решение словаря."));
    let check = group(page, "Проверка слова");
    check.set_description(Some(
        "Введите одно слово в любой раскладке. Пример не сохраняется.",
    ));
    let entry = gtk::Entry::builder()
        .placeholder_text("ghbdtn,")
        .max_length(64)
        .input_purpose(gtk::InputPurpose::Terminal)
        .input_hints(gtk::InputHints::PRIVATE | gtk::InputHints::NO_SPELLCHECK)
        .hexpand(true)
        .build();
    let button = gtk::Button::with_label("Проверить");
    button.add_css_class("suggested-action");
    let line = gtk::Box::new(Horizontal, 8);
    line.append(&entry);
    line.append(&button);
    line.set_margin_bottom(10);
    check.add(&line);
    let result = adw::ActionRow::builder()
        .title("Результат")
        .subtitle("Нажмите Enter или «Проверить»")
        .use_markup(false)
        .build();
    let results = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    results.append(&result);
    check.add(&results);
    let weak = button.downgrade();
    entry.connect_activate(move |_| {
        if let Some(b) = weak.upgrade() {
            b.emit_clicked()
        }
    });
    // Keep example text local to this page.
    let clear_entry = entry.clone();
    let clear_result = result.clone();
    page.connect_unmap(move |_| {
        clear_entry.set_text("");
        clear_result.set_title("Результат");
        clear_result.set_subtitle("Нажмите Enter или «Проверить»");
    });
    button.connect_clicked(move |_| {
        let text = entry.text();
        let word = text.trim();
        if word.is_empty() || word.chars().any(char::is_whitespace) {
            result.set_title("Введите одно слово");
            result.set_subtitle("");
            return;
        }
        match config_path()
            .ok_or("Нет файла настроек".to_string())
            .and_then(|path| Preferences::load(&path))
        {
            Ok(p) => {
                let (output, reason) = Detector::new(p).recognize(word);
                result.set_title(&output);
                result.set_subtitle(reason);
            }
            Err(e) => {
                result.set_title("Ошибка настроек");
                result.set_subtitle(&e);
            }
        }
    });
}

fn source_shortcut() -> String {
    super::login::settings("org.gnome.desktop.wm.keybindings")
        .and_then(|s| {
            s.strv("switch-input-source")
                .iter()
                .find_map(|key| gtk::accelerator_parse(key.as_str()))
        })
        .map(|(key, mods)| gtk::accelerator_get_label(key, mods).to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Переключение источника ввода".into())
}

fn shortcuts(page: &adw::PreferencesPage, overlay: &adw::ToastOverlay, prefs: &Preferences) {
    let g = group(page, "Действия в Punto RS");
    for (i, title) in [
        "Переключить раскладку",
        "Изменить слово или раскладку",
        "Пауза и продолжение",
        "Отменить коррекцию слова",
    ]
    .iter()
    .enumerate()
    {
        let keys = if i == 0 { CHORDS } else { KEYS };
        let labels: Vec<_> = keys
            .iter()
            .map(|k| {
                if *k == "Off" {
                    "Отключено"
                } else {
                    *k
                }
            })
            .collect();
        let initial = keys
            .iter()
            .position(|k| *k == prefs.settings.keys[i])
            .unwrap_or_default() as u32;
        choice(&g, overlay, title, OPTIONS[i], keys, &labels, initial);
    }
    let note = group(page, "Системная комбинация");
    if prefs.settings.single_indicator {
        info(
            &note,
            "Alt+Z",
            "Переключает EN и RU внутри Punto RS. Для системных раскладок выберите «Выйти из Punto RS» в меню значка.",
        );
    } else {
        info(
            &note,
            &source_shortcut(),
            "Меняет источник ввода в GNOME. Настраивается в параметрах клавиатуры системы.",
        );
    }
}

fn fill_rules(
    list: &gtk::ListBox,
    overlay: &adw::ToastOverlay,
    prefs: &Preferences,
    kind: &'static str,
) {
    while let Some(row) = list.first_child() {
        list.remove(&row);
    }
    for word in prefs.rules(kind) {
        let row = adw::ActionRow::builder()
            .use_markup(false)
            .title(&word)
            .title_lines(1)
            .build();
        let del = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text("Удалить правило")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let overlay = overlay.downgrade();
        let weak = list.downgrade();
        del.connect_clicked(move |_| {
            let (Some(list), Some(o)) = (weak.upgrade(), overlay.upgrade()) else {
                return;
            };
            match save(kind, &word, true) {
                Ok(p) => fill_rules(&list, &o, &p, kind),
                Err(e) => toast(&o, &e),
            }
        });
        row.add_suffix(&del);
        list.append(&row);
    }
}

fn rules(
    page: &adw::PreferencesPage,
    overlay: &adw::ToastOverlay,
    prefs: &Preferences,
    kind: &'static str,
    title: &str,
    hint: &str,
) {
    let g = group(page, title);
    g.set_description(Some(hint));
    let entry = gtk::Entry::builder()
        .placeholder_text(if kind == "prefix" {
            "Начало слова"
        } else {
            "Слово"
        })
        .input_purpose(gtk::InputPurpose::Terminal)
        .input_hints(gtk::InputHints::PRIVATE | gtk::InputHints::NO_SPELLCHECK)
        .hexpand(true)
        .build();
    let add = gtk::Button::with_label("Добавить");
    add.add_css_class("suggested-action");
    let line = gtk::Box::new(Horizontal, 8);
    line.append(&entry);
    line.append(&add);
    line.set_margin_bottom(10);
    g.add(&line);
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    let empty = gtk::Label::new(Some("Правил пока нет"));
    empty.add_css_class("dim-label");
    empty.set_margin_top(16);
    empty.set_margin_bottom(16);
    list.set_placeholder(Some(&empty));
    g.add(&list);
    fill_rules(&list, overlay, prefs, kind);
    let overlay = overlay.downgrade();
    let weak = add.downgrade();
    entry.connect_activate(move |_| {
        if let Some(b) = weak.upgrade() {
            b.emit_clicked()
        }
    });
    add.connect_clicked(move |_| {
        let Some(o) = overlay.upgrade() else { return };
        match save(kind, entry.text().trim(), false) {
            Ok(p) => {
                entry.set_text("");
                fill_rules(&list, &o, &p, kind);
            }
            Err(e) => toast(&o, &e),
        }
    });
}

impl Window {
    pub fn new(app: &adw::Application, tx: async_channel::Sender<Event>, has_tray: bool) -> Self {
        let win = adw::ApplicationWindow::builder()
            .application(app)
            .title("Punto RS")
            .default_width(850)
            .default_height(610)
            .hide_on_close(has_tray)
            .build();
        let overlay = adw::ToastOverlay::new();
        win.set_content(Some(&overlay));
        let body = gtk::Box::new(Horizontal, 0);
        overlay.set_child(Some(&body));
        let side = gtk::Box::new(Vertical, 10);
        side.set_width_request(222);
        side.add_css_class("sidebar");
        body.append(&side);
        body.append(&gtk::Separator::new(Vertical));
        let bar = adw::HeaderBar::builder()
            .show_end_title_buttons(false)
            .build();
        let brand = gtk::Box::new(Horizontal, 9);
        let logo = gtk::Image::from_icon_name(ID);
        logo.set_pixel_size(28);
        brand.append(&logo);
        let label = gtk::Label::new(Some("Punto RS"));
        label.add_css_class("title-3");
        brand.append(&label);
        bar.pack_start(&brand);
        bar.set_title_widget(Some(&gtk::Box::new(Horizontal, 0)));
        side.append(&bar);
        let list = gtk::ListBox::builder()
            .css_classes(["navigation-sidebar"])
            .vexpand(true)
            .build();
        side.append(&list);
        let footer = gtk::Label::new(None);
        footer.add_css_class("caption");
        footer.set_margin_bottom(16);
        side.append(&footer);
        let content = adw::ToolbarView::new();
        content.set_hexpand(true);
        body.append(&content);
        let title = adw::WindowTitle::new("Основные", "");
        let top = adw::HeaderBar::builder()
            .show_start_title_buttons(false)
            .title_widget(&title)
            .build();
        content.add_top_bar(&top);
        let stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .hhomogeneous(false)
            .vhomogeneous(false)
            .build();
        content.set_content(Some(&stack));
        let sections = [
            ("Основные", "preferences-system-symbolic"),
            ("Распознавание", "edit-find-symbolic"),
            ("Горячие клавиши", "input-keyboard-symbolic"),
            ("Исключения", "list-remove-symbolic"),
            ("Словарь", "accessories-dictionary-symbolic"),
            ("Самообучение", "starred-symbolic"),
            ("Опечатки", "edit-select-all-symbolic"),
            ("О программе", "dialog-information-symbolic"),
        ];
        let pages = sections.map(|(name, icon)| {
            let row = gtk::Box::new(Horizontal, 12);
            row.set_margin_top(8);
            row.set_margin_bottom(8);
            row.set_margin_start(6);
            row.append(&gtk::Image::from_icon_name(icon));
            row.append(&gtk::Label::new(Some(name)));
            list.append(&row);
            let page = adw::PreferencesPage::new();
            stack.add_named(&page, Some(name));
            page
        });
        list.connect_row_selected(move |_, row| {
            if let Some(row) = row {
                let name = sections[row.index() as usize].0;
                title.set_title(name);
                stack.set_visible_child_name(name);
            }
        });
        list.select_row(list.row_at_index(0).as_ref());
        let prefs = config_path()
            .ok_or("Нет файла настроек".to_string())
            .and_then(|path| {
                Preferences::ensure_installed(&path)?;
                Preferences::load(&path)
            })
            .unwrap_or_else(|e| {
                toast(&overlay, &e);
                for p in &pages[..7] {
                    p.set_sensitive(false);
                }
                Preferences::default()
            });
        let g = group(&pages[0], "Состояние");
        let state = info(&g, "Punto RS", "");
        let badge = gtk::Label::new(None);
        badge.add_css_class("title-2");
        badge.set_width_chars(3);
        state.add_prefix(&badge);
        let pause = gtk::Button::builder().valign(gtk::Align::Center).build();
        let pause_tx = tx.clone();
        pause.connect_clicked(move |_| {
            let _ = pause_tx.try_send(Event::Pause);
        });
        state.add_suffix(&pause);
        let s = prefs.settings;
        let settings = group(&pages[0], "Запуск");
        toggle(
            &settings,
            &overlay,
            "Запускать Punto RS",
            "При входе в GNOME включать источник ввода и индикатор",
            "startup",
            autostart_path().is_file(),
        );
        toggle(
            &settings,
            &overlay,
            "Автопереключение",
            "Включать при запуске движка",
            "enabled",
            s.enabled,
        );
        let privacy = group(&pages[0], "Конфиденциальность");
        toggle(
            &privacy,
            &overlay,
            "Работать в приватных полях",
            "Исправлять текст и поисковые запросы без самообучения во всех приложениях, включая инкогнито в Chrome",
            "private_fields",
            s.private_fields,
        );
        let feedback = group(&pages[0], "Смена раскладки");
        toggle(
            &feedback,
            &overlay,
            "Уведомление",
            "Показывать выбранный язык",
            "notify",
            s.notify,
        );
        let sound = toggle(
            &feedback,
            &overlay,
            "Звук",
            "Проигрывать системный сигнал",
            "sound",
            s.sound,
        );
        if !std::path::Path::new("/usr/bin/canberra-gtk-play").is_file() {
            sound.set_sensitive(false);
            sound.set_subtitle("Установите gnome-session-canberra для звуковых уведомлений");
        }
        recognition(&pages[1], &overlay, &prefs);
        shortcuts(&pages[2], &overlay, &prefs);
        rules(
            &pages[3],
            &overlay,
            &prefs,
            "prefix",
            "Префиксы",
            "Оставлять все слова с указанным началом без изменений.",
        );
        rules(
            &pages[3],
            &overlay,
            &prefs,
            "keep",
            "Исключения",
            "Не исправлять эти слова. Регистр не учитывается.",
        );
        rules(
            &pages[4],
            &overlay,
            &prefs,
            "switch",
            "Всегда переключать",
            "Введите слово в ошибочной раскладке. Например, ghbdtn будет заменяться на привет.",
        );
        learning::setup(&pages[5], &overlay, &prefs, app, tx);
        learning::typos(&pages[6], &overlay, &prefs);
        let about = group(&pages[7], "Punto RS");
        info(&about, "Версия", env!("CARGO_PKG_VERSION"));
        let engine = info(&about, "Движок IBus", "");
        info(
            &about,
            "Индикатор GNOME",
            if has_tray {
                "Сервис индикатора запущен"
            } else {
                "Недоступен"
            },
        );
        info(
            &about,
            "Настройки",
            config_path().unwrap_or_default().to_string_lossy().as_ref(),
        )
        .set_subtitle_selectable(true);
        info(
            &about,
            "Конфиденциальность",
            "Пароли, PIN и скрытый текст всегда пропускаются. Для отключения обучения в приватных полях приложение должно передать флаг PRIVATE в IBus.",
        );
        let ui = Self {
            win,
            state,
            badge,
            pause,
            engine,
            footer,
        };
        ui.set_status(Status::Offline);
        ui
    }
    pub fn set_status(&self, s: Status) {
        self.badge.set_label(s.code());
        for name in ["success", "warning", "dim-label"] {
            self.badge.remove_css_class(name);
        }
        self.badge.add_css_class(match s {
            Status::En | Status::Ru => "success",
            Status::Paused => "warning",
            _ => "dim-label",
        });
        self.state.set_title(s.title());
        self.state.set_subtitle(if s == Status::Paused {
            "Прямой ввод без коррекции"
        } else if s.active() {
            "Автопереключение включено"
        } else {
            "Выберите Punto RS в меню раскладок GNOME"
        });
        self.pause.set_visible(s.active());
        self.pause.set_label(s.button());
        let message = match s {
            Status::Offline => "Нет связи с движком",
            Status::Inactive => "Движок запущен, не выбран",
            Status::Paused => "На паузе",
            _ => "Движок активен",
        };
        self.engine.set_subtitle(message);
        self.footer.set_label(message);
    }
}
