use punto_rs::{Buffer, Detector, Layout, Learning, Preferences};

#[test]
fn feedback_requires_repeated_manual_action() {
    let d = Detector::new(Preferences::default());
    let mut learning = Learning::default();
    for (word, switch) in [("ghbdtn", false), ("helo", false), ("foobar", true)] {
        for i in 1..=4 {
            let mut b = Buffer::default();
            for c in word.chars() {
                b.push(c)
            }
            assert!(learning.observe(&b, &d).is_none());
            if switch {
                b.toggle(&d)
            } else {
                b.cancel()
            }
            let proposal = learning.observe(&b, &d);
            assert_eq!(proposal.is_some(), i == 3, "{word} {i}");
            if let Some((w, sw)) = proposal {
                assert_eq!(w.as_str(), word);
                assert_eq!(sw, switch);
            }
        }
    }
}

#[test]
fn no_learning_for_edits_protected_or_disabled() {
    let mut d = Detector::new(Preferences::default());
    let mut history = Learning::default();
    for word in [
        "x",
        "hello2",
        "git",
        "getUserId",
        "word.name",
        "hello@test",
        "foo_bar",
        "ghbdtn",
    ] {
        for _ in 0..4 {
            let mut b = Buffer::default();
            for c in word.chars() {
                b.push(c)
            }
            b.toggle(&d);
            if word == "ghbdtn" {
                b.push('a');
                b.backspace()
            }
            assert!(history.observe(&b, &d).is_none());
        }
    }
    let mut p = Preferences::default();
    p.settings.learning = false;
    d.update_preferences(p);
    for _ in 0..4 {
        let mut b = Buffer::default();
        for c in "ghbdtn".chars() {
            b.push(c)
        }
        b.cancel();
        assert!(history.observe(&b, &d).is_none());
    }
}

#[test]
fn repairs_with_case_punctuation_and_layout() {
    let d = Detector::new(Preferences::default());
    for (word, want) in [
        ("првиет", "привет"),
        ("Привт!", "Привет!"),
        ("привеет", "привет"),
        ("ппивет", "привет"),
        ("ghbdnt", "привет"),
        ("helo", "hello"),
        ("Helo,", "Hello,"),
    ] {
        assert_eq!(d.correct(word), want, "{word}");
    }
    let mut b = Buffer::default();
    for c in "ghbdnt".chars() {
        b.push(c)
    }
    assert_eq!(b.finish(&d).as_str(), "привет");
    assert_eq!(b.layout(), Layout::Ru);
    for c in "helo".chars() {
        b.push(c)
    }
    b.cancel();
    assert_eq!(b.finish(&d).as_str(), "рудщ");
    for word in [
        "hello",
        "привет",
        "приветб",
        "helo.local",
        "helo@example.org",
        "helo123",
        "myHelo",
        "HELO",
        "hello_world",
        "git",
        "docker",
        "localhost",
        "ghbdnt.com",
        "https://helo.dev",
    ] {
        assert_eq!(d.correct(word), word);
    }
}

#[test]
fn controls_disable_each_kind() {
    for (index, word) in ["првиет", "привт", "привеет", "ппивет", "helo", "ghbdnt"]
        .iter()
        .enumerate()
    {
        let mut p = Preferences::default();
        match index {
            0 => p.settings.transpose = false,
            1 => p.settings.missing = false,
            2 => p.settings.extra = false,
            3 => p.settings.substitute = false,
            4 => p.settings.typo_min = 5,
            _ => p.settings.typos = false,
        }
        assert_eq!(Detector::new(p).correct(word), *word);
    }
}

#[cfg(feature = "desktop")]
#[test]
fn confirmation_deletion_reset_and_manual_priority() {
    use punto_rs::settings::editor::{atomic_write, edit};
    let root = std::env::temp_dir().join(format!("ps-learning-{}", std::process::id()));
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&root)
        .unwrap();
    let path = root.join("preferences.txt");
    let initial = "keep rust\nswitch testword\nprefix xyz\n";
    atomic_write(&path, initial).unwrap();
    assert!(edit(&path, "learn-switch", "rust", false).is_err());
    assert!(edit(&path, "learn-switch", "xyzabc", false).is_err());
    assert!(edit(&path, "learn-switch", "Xyzabc", false).is_err());
    edit(&path, "learn-keep", "helo", false).unwrap();
    edit(&path, "learn-switch", "foobar", false).unwrap();
    let d = Detector::new(Preferences::load(&path).unwrap());
    assert_eq!(d.correct("helo"), "helo");
    assert_eq!(d.correct("foobar"), "ащщифк");
    let p = edit(&path, "learn-keep", "helo", true).unwrap();
    assert_eq!(Detector::new(p).correct("helo"), "hello");
    edit(&path, "clear-learned", "all", true).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), initial);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn empty_config_override_uses_default_path() {
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_punto-rs"))
        .env("PUNTO_CONFIG", "")
        .args(["--check", "ghbdtn"])
        .output()
        .unwrap();
    assert!(result.status.success());
    assert_eq!(result.stdout, "привет\n".as_bytes());
}
