use punto_rs::{Buffer, Detector, Layout, Preferences, settings::Sensitivity};

#[test]
fn punctuation_case_and_dual_use_keys() {
    let d = Detector::new(Preferences::default());
    for (input, expected) in [
        ("k.lb", "люди"),
        ("rk.x", "ключ"),
        ("gk.c", "плюс"),
        ("rjvgm.nth", "компьютер"),
        ("drk.xbnm", "включить"),
        ("<eltn", "Будет"),
        ("{jhjij", "Хорошо"),
        (":bpym", "Жизнь"),
        (r#""njn"#, "Этот"),
        (r#""ghbdtn""#, r#""привет""#),
        ("руддщбцщкдв", "hello,world"),
        ("РУДДЩБЦЩКДВ", "HELLO,WORLD"),
        (r#""njn!"#, "Этот!"),
        (r#""njn,"#, "Этот,"),
        ("ghbdtn,", "привет,"),
        ("ghbdtn.", "привет."),
        ("ghbdtn...", "привет..."),
        ("ghbdtn,vbh", "привет,мир"),
        ("ghbdtn;", "привет;"),
        ("Ghbdtn!", "Привет!"),
        ("(ghbdtn)", "(привет)"),
        ("«ghbdtn»", "«привет»"),
        ("GHBDTN,", "ПРИВЕТ,"),
        ("руддщ,", "hello,"),
        ("РУДДЩ.", "HELLO."),
        ("руддщб", "hello,"),
        ("k.,k.", "люблю"),
        ("[jxe,", "хочу,"),
        ("vj;yj", "можно"),
        ("hjccb.", "россию"),
    ] {
        assert_eq!(d.correct(input), expected, "{input}");
    }
}

#[test]
fn correct_words_code_and_hosts_are_preserved() {
    let d = Detector::new(Preferences::default());
    for word in [
        "я",
        "b",
        "да",
        "at.",
        "hello.",
        "мир,",
        "ПРИВЕТ",
        "hello",
        "фыва",
        "asdf",
        "язык",
        "qwerty",
        "api",
        "GitHub",
        "HTTP",
        "JSON",
        "SQL",
        "UID",
        "foo,bar",
        "GhBdTn",
        "getUserId",
        "user_name",
        "git",
        "a<b",
        "github.com",
        "example.org",
        "foo.local",
        "ghbdtn.com",
        "ghbdtn.com.",
        "https://ghbdtn.ru/test",
        "localhost:8080",
        "ghbdtn@host.ru",
        "ghbdtn-123",
        "порт80",
        "ghbdtnмир",
        "192.168.0.1",
        "--help",
        "ghbdtn ghbdtn",
    ] {
        assert_eq!(d.correct(word), word, "{word}");
    }
}

#[test]
fn unknown_words_threshold_and_min_length() {
    let mut p = Preferences::default();
    p.settings.ngrams = false;
    let mut d = Detector::new(p);
    assert_eq!(d.correct("vbrhjcthdbcs"), "vbrhjcthdbcs");
    assert_eq!(d.correct("ghbdtn"), "привет");
    d.update_preferences(Preferences::default());
    assert_eq!(d.correct("vbrhjcthdbcs"), "микросервисы");
    let mut p = Preferences::default();
    p.settings.min_length = 7;
    p.settings.sensitivity = Sensitivity::High;
    d.update_preferences(p);
    assert_eq!(d.correct("ghbdtn,"), "ghbdtn,");
}

#[test]
fn buffer_switches_once_and_cancel_preserves_original() {
    let d = Detector::new(Preferences::default());
    let mut b = Buffer::default();
    for c in "GHBDTN,".chars() {
        b.push(c);
    }
    assert_eq!(&*b.preview(&d), "ПРИВЕТ,");
    b.cancel();
    assert_eq!(&*b.finish(&d), "GHBDTN,");
    assert_eq!(b.layout(), Layout::En);
    for (input, expected, layout) in [
        ("ghbdtn,", "привет,", Layout::Ru),
        ("hello.", "hello.", Layout::En),
    ] {
        for c in input.chars() {
            b.push(c);
        }
        assert_eq!(&*b.finish(&d), expected);
        assert_eq!(b.layout(), layout);
    }
}

#[test]
fn sensitivity_changes_ambiguous_decisions() {
    let mut p = Preferences::default();
    p.settings.sensitivity = Sensitivity::Low;
    let mut detector = Detector::new(p);
    assert_eq!(detector.correct("drecty"), "drecty");
    let mut p = Preferences::default();
    p.settings.sensitivity = Sensitivity::High;
    detector.update_preferences(p);
    assert_eq!(detector.correct("drecty"), "вкусен");
    assert_eq!(detector.correct("at."), "at.");
    assert_eq!(detector.correct("github.com"), "github.com");
}

#[test]
fn original_and_hybrid_respect_dictionary_and_manual_rules() {
    use punto_rs::settings::Mode;
    for mode in [Mode::Original, Mode::Enhanced, Mode::Hybrid] {
        let mut p = Preferences::default();
        p.settings.mode = mode;
        let d = Detector::new(p);
        assert_eq!(d.correct("ghbdtn"), "привет");
        assert_eq!(d.correct("руддщ"), "hello");
        assert_eq!(d.correct("ghbdtn.com"), "ghbdtn.com");
        assert_eq!(d.correct("-f"), "-f");
        assert_eq!(
            d.correct("f"),
            if mode == Mode::Original { "а" } else { "f" }
        );
        assert_eq!(
            d.correct("helo"),
            if mode == Mode::Original {
                "helo"
            } else {
                "hello"
            }
        );
    }
}

#[test]
fn exact_translation_beats_typo_repair() {
    let mut prefs = Preferences::default();
    prefs.settings.typo_level = Sensitivity::High;
    assert_eq!(Detector::new(prefs).correct("gjplhfdkz."), "поздравляю");
    let d = Detector::new(Preferences::default());
    for name in ["Mooney", "Haas", "putt"] {
        assert_eq!(d.correct(name), name);
    }
}

#[test]
fn hybrid_keeps_dictionary_exclusions_before_spelling() {
    let mut prefs = Preferences::default();
    prefs.settings.mode = punto_rs::settings::Mode::Hybrid;
    prefs.settings.typo_level = Sensitivity::High;
    assert_eq!(Detector::new(prefs).correct("gfor"), "gfor");
}
