use super::*;
use punto_rs::settings::Sensitivity;

pub(super) fn typos(page: &adw::PreferencesPage, o: &adw::ToastOverlay, p: &Preferences) {
    let s = p.settings;
    let g = group(page, "Проверка при завершении слова");
    toggle(
        &g,
        o,
        "Исправлять опечатки",
        "Для отмены нажмите назначенную клавишу до пробела",
        "typos",
        s.typos,
    );
    let level = match s.typo_level {
        Sensitivity::Low => 0,
        Sensitivity::Normal => 1,
        Sensitivity::High => 2,
    };
    choice(
        &g,
        o,
        "Чувствительность",
        "typo_level",
        &["low", "normal", "high"],
        &["Низкая", "Обычная", "Высокая"],
        level,
    );
    const LENGTHS: &[&str] = &["4", "5", "6", "7", "8", "9", "10"];
    choice(
        &g,
        o,
        "Минимум букв",
        "typo_min",
        LENGTHS,
        LENGTHS,
        (s.typo_min - 4) as u32,
    );
    let types = group(page, "Типы исправлений");
    for (name, example, key, on) in [
        (
            "Перестановка букв",
            "првиет → привет",
            "transpose",
            s.transpose,
        ),
        ("Пропущенная буква", "привт → привет", "missing", s.missing),
        ("Лишняя буква", "привеет → привет", "extra", s.extra),
        (
            "Соседняя клавиша",
            "ппивет → привет",
            "substitute",
            s.substitute,
        ),
    ] {
        toggle(&types, o, name, example, key, on);
    }
}

fn list(g: &adw::PreferencesGroup, empty: &str) -> gtk::ListBox {
    let l = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    let label = gtk::Label::builder()
        .label(empty)
        .margin_top(14)
        .margin_bottom(14)
        .css_classes(["dim-label"])
        .build();
    l.set_placeholder(Some(&label));
    g.add(&l);
    l
}

fn clear(l: &gtk::ListBox) {
    while let Some(row) = l.row_at_index(0) {
        l.remove(&row);
    }
}

fn render(l: &gtk::ListBox, o: &adw::ToastOverlay, p: &Preferences) {
    clear(l);
    for (key, title) in [
        ("learn-keep", "Оставлять без изменений"),
        ("learn-switch", "Переключать раскладку"),
    ] {
        for word in p.rules(key) {
            let row = adw::ActionRow::builder()
                .title(&word)
                .subtitle(title)
                .use_markup(false)
                .build();
            let delete = gtk::Button::builder()
                .icon_name("user-trash-symbolic")
                .tooltip_text("Удалить правило")
                .valign(gtk::Align::Center)
                .css_classes(["flat"])
                .build();
            let weak = l.downgrade();
            let overlay = o.downgrade();
            delete.connect_clicked(move |_| {
                let (Some(list), Some(o)) = (weak.upgrade(), overlay.upgrade()) else {
                    return;
                };
                match save(key, &word, true) {
                    Ok(p) => render(&list, &o, &p),
                    Err(e) => toast(&o, &e),
                }
            });
            row.add_suffix(&delete);
            l.append(&row);
        }
    }
}

pub(super) fn setup(
    page: &adw::PreferencesPage,
    o: &adw::ToastOverlay,
    p: &Preferences,
    app: &adw::Application,
    tx: async_channel::Sender<Event>,
) {
    let g = group(page, "Личные правила");
    let enabled = toggle(
        &g,
        o,
        "Предлагать правила",
        "Учитывать отмены и ручные переключения перед пробелом",
        "learning",
        p.settings.learning,
    );
    const COUNTS: &[&str] = &["2", "3", "4", "5", "6", "7", "8", "9", "10"];
    choice(
        &g,
        o,
        "Количество повторов",
        "repetitions",
        COUNTS,
        COUNTS,
        (p.settings.repetitions - 2) as u32,
    );
    let offers = group(page, "Предложения");
    offers.set_description(Some(
        "Слово сохраняется на диске только после подтверждения.",
    ));
    let pending = list(&offers, "Новых предложений нет");
    let rules = group(page, "Подтверждённые правила");
    let reset = gtk::Button::builder()
        .label("Сбросить")
        .css_classes(["flat", "destructive-action"])
        .build();
    rules.set_header_suffix(Some(&reset));
    let saved = list(&rules, "Правил пока нет");
    render(&saved, o, p);
    let action = gio::SimpleAction::new("suggest", Some(&<(String, bool)>::static_variant_type()));
    action.set_enabled(enabled.is_active());
    let availability = action.downgrade();
    let q = pending.clone();
    enabled.connect_active_notify(move |row| {
        if let Some(action) = availability.upgrade() {
            action.set_enabled(row.is_active());
        }
        if !row.is_active() {
            clear(&q)
        }
    });
    let queue = pending.clone();
    let capacity = action.clone();
    let target = saved.clone();
    let overlay = o.downgrade();
    reset.connect_clicked(move |b| {
        let dialog = adw::AlertDialog::builder()
            .heading("Сбросить самообучение?")
            .body("Удалить выученные правила и счётчики? Ручные правила сохранятся.")
            .build();
        dialog.add_response("cancel", "Отмена");
        dialog.add_response("reset", "Сбросить");
        dialog.set_response_appearance("reset", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let (q, l, o, tx) = (queue.clone(), target.clone(), overlay.clone(), tx.clone());
        let capacity = capacity.clone();
        dialog.connect_response(Some("reset"), move |_, _| {
            let Some(o) = o.upgrade() else { return };
            match save("clear-learned", "all", true) {
                Ok(p) => {
                    clear(&q);
                    capacity.set_enabled(p.settings.learning);
                    render(&l, &o, &p);
                    let _ = tx.try_send(Event::ClearLearning);
                }
                Err(e) => toast(&o, &e),
            }
        });
        dialog.present(Some(b));
    });
    let overlay = o.downgrade();
    let application = app.downgrade();
    action.connect_activate(move |action, v| {
        let Some((word, sw)) = v.and_then(|v| v.get::<(String, bool)>()) else {
            return;
        };
        if !enabled.is_active()
            || !(3..=24).contains(&word.chars().count())
            || !word.chars().all(|c| matches!(c,'a'..='z'|'а'..='я'|'ё'))
        {
            return;
        }
        let mut i = 0;
        while let Some(item) = pending.row_at_index(i) {
            if item
                .downcast_ref::<adw::ActionRow>()
                .is_some_and(|row| row.title() == word)
            {
                return;
            }
            i += 1;
        }
        if i >= 10 {
            return;
        }
        let row = adw::ActionRow::builder()
            .title(&word)
            .subtitle(if sw {
                "Всегда переключать?"
            } else {
                "Не исправлять это слово?"
            })
            .use_markup(false)
            .build();
        for (label, accept) in [("Отклонить", false), ("Принять", true)] {
            let b = gtk::Button::builder()
                .label(label)
                .valign(gtk::Align::Center)
                .build();
            let (q, r, o, l, w) = (
                pending.downgrade(),
                row.downgrade(),
                overlay.clone(),
                saved.clone(),
                word.clone(),
            );
            let capacity = action.downgrade();
            b.connect_clicked(move |_| {
                let (Some(q), Some(r), Some(o)) = (q.upgrade(), r.upgrade(), o.upgrade()) else {
                    return;
                };
                if accept {
                    match save(if sw { "learn-switch" } else { "learn-keep" }, &w, false) {
                        Ok(p) => render(&l, &o, &p),
                        Err(e) => {
                            toast(&o, &e);
                            return;
                        }
                    }
                }
                q.remove(&r);
                if let Some(action) = capacity.upgrade() {
                    action.set_enabled(true);
                }
            });
            row.add_suffix(&b);
        }
        pending.append(&row);
        if i + 1 >= 10 {
            action.set_enabled(false);
        }
        if let Some(app) = application.upgrade() {
            let note = gio::Notification::new("Punto RS");
            note.set_body(Some(
                "Новое правило ожидает подтверждения в разделе «Самообучение».",
            ));
            app.send_notification(Some("learning"), &note);
        }
    });
    app.add_action(&action);
}
