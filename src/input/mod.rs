mod direct;
mod ffi;
mod runtime;
use punto_rs::{Buffer, Detector};
use zeroize::Zeroizing;

pub use ffi::run;

#[derive(Default)]
struct Field {
    buffer: Buffer,
    direct: direct::Direct,
    focused: bool,
    bypass: bool,
    chord_pending: bool,
    address_literal: bool,
    literal_len: usize,
    search: bool,
}

#[derive(Default, Debug, Copy, Clone, PartialEq, Eq)]
struct Content {
    purpose: u32,
    hints: u32,
}

impl Content {
    const TEXT: u32 = 0;
    const ALPHA: u32 = 1;
    const URL: u32 = 5;
    const NAME: u32 = 7;
    const PRIVATE: u32 = 1 << 11;

    fn allowed(self, private_fields: bool) -> bool {
        // HIDDEN_TEXT, LATIN and unknown hints always bypass the engine.
        const HIDDEN_TEXT: u32 = 1 << 12;
        const LATIN: u32 = 1 << 13;
        const UNSAFE_HINTS: u32 = HIDDEN_TEXT | LATIN;
        const KNOWN_HINTS: u32 = (1 << 15) - 1;
        if self.hints & (UNSAFE_HINTS | !KNOWN_HINTS) != 0 {
            return false;
        }
        if self.hints & Self::PRIVATE != 0 {
            // Only FREE_FORM and URL are needed for search and the omnibox.
            return private_fields && matches!(self.purpose, Self::TEXT | Self::URL);
        }
        // FREE_FORM is valid without hints (e.g. Electron). Other purposes
        // including passwords, PIN, email and terminals pass through.
        matches!(
            self.purpose,
            Self::TEXT | Self::ALPHA | Self::URL | Self::NAME
        )
    }
}

enum Output {
    Pass,
    ClearAndPass,
    Handled,
    Preview(Zeroizing<String>),
    Commit(Zeroizing<String>, bool),
}

impl Field {
    fn reset(&mut self) {
        self.direct.reset();
        self.chord_pending = false;
        self.address_literal = false;
        self.search = false;
        self.literal_len = 0;
        self.buffer.clear();
    }
    fn focus(&mut self, focused: bool) {
        self.reset();
        self.focused = focused;
    }
    fn finish(&mut self, det: &Detector, handled: bool) -> Output {
        let text = self.buffer.complete(det, false);
        self.buffer.clear();
        if text.is_empty() {
            if handled {
                Output::Handled
            } else {
                Output::Pass
            }
        } else {
            Output::Commit(text, handled)
        }
    }
    fn toggle(&mut self, det: &Detector, content: Content) {
        if content.purpose == Content::URL && !self.buffer.is_empty() {
            if !self.search && self.buffer.layout() == punto_rs::Layout::En {
                // In the first URL token the visible preview is literal.
                self.buffer.cancel();
            }
            self.search = true;
        }
        self.buffer.toggle(det);
    }
    fn key(&mut self, det: &Detector, content: Content, key: u32, state: u32) -> Output {
        const RELEASE: u32 = 1 << 30;
        const SHORTCUT: u32 = 4 | 8 | 32 | 64 | 128 | (7 << 26);
        if !self.focused || !content.allowed(det.settings().private_fields) {
            let visible = !self.buffer.is_empty();
            self.reset();
            return if visible {
                Output::ClearAndPass
            } else {
                Output::Pass
            };
        }

        let keys = det.settings().keys;
        // Modifier-only chords trigger on release and are cancelled by a third key.
        let shift = matches!(key, 0xffe1 | 0xffe2);
        let (modifier, mask) = match keys[0] {
            "Alt+Shift" => (matches!(key, 0xffe7..=0xffea), 8),
            "Ctrl+Shift" => (matches!(key, 0xffe3 | 0xffe4), 4),
            _ => (false, 0),
        };
        if state & RELEASE == 0 {
            self.chord_pending = !self.bypass
                && state & (SHORTCUT & !mask) == 0
                && ((shift && state & mask != 0) || (modifier && state & 1 != 0));
        } else if (shift || modifier)
            && std::mem::take(&mut self.chord_pending)
            && !self.bypass
            && mask != 0
        {
            self.toggle(det, content);
            return if self.buffer.is_empty() {
                Output::Handled
            } else {
                Output::Preview(self.buffer.preview(det))
            };
        }
        if state & RELEASE != 0 || matches!(key, 0xffe1..=0xffee | 0xfe03) {
            return Output::Pass;
        }
        // A leading slash or backslash starts a command or path. Let the client
        // see it immediately and track only the length for Backspace.
        if self.bypass || state & SHORTCUT != 0 {
            self.literal_len = 0;
        } else if self.literal_len > 0 {
            if key == 0xff08 {
                self.literal_len -= 1;
                return Output::Pass;
            }
            if ffi::character(key).is_some_and(|c| !c.is_whitespace()) {
                self.literal_len = self.literal_len.saturating_add(1);
                return Output::Pass;
            }
            self.literal_len = 0;
        } else if self.buffer.is_empty()
            && !self.address_literal
            && matches!(ffi::character(key), Some('/' | '\\'))
        {
            self.literal_len = 1;
            return Output::Pass;
        }
        let matches_key = |binding: &str| {
            let (mods, name) = match binding.split_once('+') {
                Some(("Ctrl", name)) => (4, name),
                Some(("Shift", name)) => (1, name),
                _ => (0, binding),
            };
            let code = match name {
                "Esc" => 0xff1b,
                _ => match name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
                    Some(n) => 0xffbd + n,
                    None => return false,
                },
            };
            code == key && state & (SHORTCUT | 1) == mods
        };
        if matches_key(keys[2]) {
            self.bypass = !self.bypass;
            return self.finish(det, true);
        }
        if self.bypass {
            return if self.buffer.is_empty() {
                Output::Pass
            } else {
                self.finish(det, false)
            };
        }
        // Some clients identify a combined search/address box as URL. Only
        // a space confirms a search word. A dot, slash, digit, etc. starts
        // literal passthrough for the rest of the address.
        if content.purpose == Content::URL {
            // The browser owns its inline completion. Committing the raw prefix
            // here can replace the selected suggestion before Chrome sees
            // Enter, Up/Down, Tab/Shift+Tab or Escape.
            if matches!(
                key,
                0xff0d | 0xff8d | 0xff52 | 0xff54 | 0xff09 | 0xfe20 | 0xff1b
            ) {
                self.reset();
                return Output::Pass;
            }
            if key == 0x20
                || ffi::character(key).is_some_and(|c| matches!(c,'а'..='я'|'А'..='Я'|'ё'|'Ё'))
            {
                self.search = true;
            }
            if self.address_literal {
                if key == 0x20
                    || state & SHORTCUT != 0
                    || ffi::character(key).is_none() && key != 0xff08
                {
                    self.address_literal = false;
                }
                return Output::Pass;
            }
            if !self.search
                && self.buffer.layout() == punto_rs::Layout::En
                && key != 0xff08
                && !matches_key(keys[1])
                && !matches_key(keys[3])
                && (state & SHORTCUT != 0
                    || self.buffer.len_chars() >= 64
                    || !ffi::character(key).is_some_and(|c| c.is_ascii_alphabetic()))
            {
                self.address_literal = state & SHORTCUT == 0 && ffi::character(key).is_some();
                if self.buffer.is_empty() {
                    return Output::Pass;
                }
                let raw = self.buffer.address_prefix();
                self.buffer.clear();
                return Output::Commit(raw, false);
            }
        }
        match key {
            _ if matches_key(keys[1]) => self.toggle(det, content),
            _ if matches_key(keys[3]) && !self.buffer.is_empty() => self.buffer.cancel(),
            _ if state & SHORTCUT != 0 => return self.finish(det, false),
            0xff0d | 0xff8d if content.purpose != Content::URL && !self.buffer.is_empty() => {
                let word = self.buffer.finish(det);
                self.buffer.clear();
                return Output::Commit(word, false);
            }
            0xff08 if !self.buffer.is_empty() => self.buffer.backspace(),
            0x20 => {
                let mut word = self.buffer.complete(det, content.purpose != Content::URL);
                self.buffer.delimiter(' ');
                if word.is_empty() {
                    return Output::Pass;
                }
                word.push(' ');
                return Output::Commit(word, true);
            }
            _ => {
                let Some(ch) = ffi::character(key) else {
                    return self.finish(det, false);
                };
                // Pass the rest of a long path or URL through after the buffer limit.
                if self.buffer.len_chars() >= 64
                    && ch.is_ascii_graphic()
                    && let Some(raw) = self.buffer.literal_keys()
                {
                    self.literal_len = raw.len() + 1;
                    self.buffer.clear();
                    return Output::Commit(raw, false);
                }
                if self.buffer.len_chars() >= 64
                    || !(ch.is_ascii_graphic() || matches!(ch,'а'..='я'|'А'..='Я'|'ё'|'Ё'))
                {
                    let text = self.buffer.finish(det);
                    self.buffer.delimiter(ch);
                    return if text.is_empty() {
                        Output::Pass
                    } else {
                        Output::Commit(text, false)
                    };
                }
                self.buffer.push(ch);
            }
        }
        if content.purpose == Content::URL
            && !self.search
            && self.buffer.layout() == punto_rs::Layout::En
        {
            Output::Preview(self.buffer.address_prefix())
        } else {
            Output::Preview(self.buffer.preview(det))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use punto_rs::Preferences;
    const PUBLIC: Content = Content {
        purpose: 0,
        hints: 1,
    };
    #[test]
    fn slash_commands_pass_through_without_changing_layout() {
        let d = Detector::new(Preferences::default());
        for purpose in [Content::TEXT, Content::URL] {
            let ct = Content { purpose, hints: 0 };
            let mut f = Field::default();
            f.focus(true);
            for _ in 0..2 {
                f.key(&d, ct, 0xffc5, 0);
                let layout = f.buffer.layout();
                for token in ["/plan ", "/help ", "/tmp/foo.txt ", "/ghbdtn "] {
                    for key in token.bytes() {
                        assert!(
                            matches!(f.key(&d, ct, key.into(), 0), Output::Pass),
                            "{token} {layout:?}"
                        );
                        assert!(matches!(f.key(&d, ct, key.into(), 1 << 30), Output::Pass));
                        assert!(f.buffer.is_empty());
                    }
                    assert_eq!(f.buffer.layout(), layout);
                }
            }
        }
    }

    #[test]
    fn slash_mode_ends_on_delete_navigation_or_focus_loss() {
        let d = Detector::new(Preferences::default());
        let mut f = Field::default();
        f.focus(true);
        for end in [0xff08, 0xff0d, 0xff09, 0xff1b, 0xff51, 0] {
            assert!(matches!(f.key(&d, PUBLIC, 47, 0), Output::Pass));
            if end == 0 {
                f.focus(false);
                f.focus(true);
            } else {
                assert!(matches!(f.key(&d, PUBLIC, end, 0), Output::Pass));
            }
            assert!(matches!(f.key(&d, PUBLIC, 97, 0), Output::Preview(_)));
            f.reset();
        }
    }

    #[test]
    fn technical_tokens_preserve_physical_keys_in_both_layouts() {
        let d = Detector::new(Preferences::default());
        for purpose in [Content::TEXT, Content::URL] {
            for ru in [true, false] {
                for token in [
                    "/plan",
                    r"\server\share",
                    "./scripts/run.sh",
                    "../dir/file",
                    "~/Downloads/file",
                    ".gitignore",
                    "--help",
                    "-v",
                    "@user",
                    "!help",
                    "?query",
                    "^start",
                    "&ref",
                    "%name",
                    "*args",
                    "~user",
                    "https://example.org/a/very/long/path/that/continues/past/the/buffer/limit?foo=bar",
                    "#issue",
                    "$HOME",
                    "${USER}",
                    "$1",
                    "https://example.org/a?x=1&y=2",
                    "github.com",
                    "user@example.org",
                    "localhost:8080",
                    "src/main.rs",
                    "C:\\work\\file",
                    "user_name",
                    "a=b",
                    "a&&b",
                    "foo::bar",
                    "a|b",
                    "x=>y",
                    "x!=y",
                    "foo()",
                    "foo(bar)",
                    "arr[0]",
                    "`code`",
                    "a<b",
                    "{key:value}",
                    "[abc]",
                    ":help",
                ] {
                    let mut f = Field::default();
                    f.focus(true);
                    let ct = Content { purpose, hints: 0 };
                    if ru {
                        f.key(&d, ct, 0xffc5, 0);
                    }
                    let layout = f.buffer.layout();
                    let mut out = String::new();
                    for c in token.chars().chain([' ']) {
                        match f.key(&d, ct, c as u32, 0) {
                            Output::Pass => out.push(c),
                            Output::Commit(text, handled) => {
                                out.push_str(&text);
                                if !handled {
                                    out.push(c);
                                }
                            }
                            _ => {}
                        }
                    }
                    assert_eq!(
                        out,
                        format!("{token} "),
                        "layout {layout:?}, purpose {purpose}"
                    );
                    assert_eq!(f.buffer.layout(), layout, "{token}");
                }
            }
        }
    }

    #[test]
    fn russian_keys_still_produce_letters_and_punctuation() {
        let d = Detector::new(Preferences::default());
        for (physical, expected) in [
            ("ghbdtn/", "привет."),
            ("ghbdtn?", "привет,"),
            ("rfr&", "как?"),
            ("ghbdtn^", "привет:"),
            ("ghbdtn$", "привет;"),
            ("@ghbdtn@", r#""привет""#),
            ("#123", "№123"),
            ("k.lb", "люди"),
            ("k.lb/", "люди."),
            ("k.lb?", "люди,"),
            ("@ghbdtn@/", "\"привет\"."),
            ("@rfr&@", "\"как?\""),
            ("|", "/"),
            ("ghbdtn///", "привет..."),
            ("~krf", "Ёлка"),
            (".hbq", "юрий"),
            ("vj;yj", "можно"),
            ("[jxe", "хочу"),
            (",elen", "будут"),
            (":bpym", "Жизнь"),
            ("{jhjij", "Хорошо"),
            (r#""njn"#, "Этот"),
        ] {
            let mut f = Field::default();
            f.focus(true);
            f.key(&d, PUBLIC, 0xffc5, 0);
            for c in physical.chars() {
                f.key(&d, PUBLIC, c as u32, 0);
            }
            let Output::Commit(s, true) = f.key(&d, PUBLIC, 32, 0) else {
                panic!("{physical}")
            };
            assert_eq!(s.as_str(), format!("{expected} "), "{physical}");
        }
    }

    #[test]
    fn unknown_private_pin_and_password_pass_without_buffering() {
        let detector = Detector::new(Preferences::default());
        let mut f = Field::default();
        f.focus(true);
        for (purpose, hints) in [
            (0, 1 << 31),
            (8, 1),
            (9, 1),
            (10, 1),
            (5, 1 << 11),
            (6, 0),
            (99, 0),
            (1, 1 << 11),
            (7, 1 << 12),
            (0, 1 << 13),
        ] {
            let ct = Content { purpose, hints };
            for k in (33..=126).chain([0xffc5, 0xffc6, 0x20]) {
                assert!(matches!(f.key(&detector, ct, k, 0), Output::Pass));
                assert!(f.buffer.is_empty() && !f.bypass);
            }
        }
    }
    #[test]
    fn focus_and_content_transitions_discard_uncommitted_text() {
        let detector = Detector::new(Preferences::default());
        let mut f = Field::default();
        let press = |f: &mut Field, c| f.key(&detector, c, 0x61, 0);
        assert!(matches!(press(&mut f, PUBLIC), Output::Pass));
        f.focus(true);
        assert!(matches!(press(&mut f, PUBLIC), Output::Preview(_)));
        f.focus(false);
        assert!(f.buffer.is_empty());
        assert!(matches!(press(&mut f, PUBLIC), Output::Pass));
        f.focus(true);
        assert!(matches!(
            press(&mut f, Content::default()),
            Output::Preview(_)
        ));
        assert!(matches!(press(&mut f, PUBLIC), Output::Preview(_)));
        assert!(matches!(
            press(
                &mut f,
                Content {
                    purpose: 8,
                    hints: 0
                }
            ),
            Output::ClearAndPass
        ));
        assert!(f.buffer.is_empty());
        assert!(matches!(f.key(&detector, PUBLIC, 0x20, 0), Output::Pass));
    }

    #[test]
    fn plain_text_and_modifier_chords() {
        use punto_rs::Layout;
        let det = Detector::new(Preferences::default());
        let mut f = Field::default();
        let plain = Content::default();
        let release = 1 << 30;
        f.focus(true);
        for key in b"ghbdtn" {
            f.key(&det, plain, *key as u32, 0);
        }
        assert!(
            matches!(f.key(&det,plain,32,0),Output::Commit(text,true) if text.as_str()=="привет ")
        );
        assert_eq!(f.buffer.layout(), Layout::Ru);
        for (first, second, mask, want) in [
            (0xffe9, 0xffe1, 8, Layout::En),
            (0xffe2, 0xffe8, 1, Layout::Ru),
        ] {
            f.key(&det, plain, first, 0);
            f.key(&det, plain, second, mask);
            f.key(&det, plain, second, release | 9);
            f.key(&det, plain, first, release | mask);
            assert_eq!(f.buffer.layout(), want);
        }
        // A third key, focus loss or a switch to a private field cancels the chord.
        for cancel in 0..3 {
            f.key(&det, plain, 0xffe1, 8);
            match cancel {
                0 => {
                    f.key(&det, plain, 0x7a, 9);
                }
                1 => {
                    f.focus(false);
                    f.focus(true);
                }
                _ => {
                    f.key(
                        &det,
                        Content {
                            purpose: 8,
                            hints: 0,
                        },
                        0xffe9,
                        release,
                    );
                }
            }
            f.key(&det, plain, 0xffe1, release);
            assert_eq!(f.buffer.layout(), Layout::Ru);
        }
    }

    #[test]
    fn remapped_actions_and_private_fields() {
        use punto_rs::Layout;
        let mut p = Preferences::default();
        p.settings.keys = ["Ctrl+Shift", "Ctrl+F8", "F10", "F7"];
        let d = Detector::new(p);
        let mut f = Field::default();
        f.focus(true);
        for ct in [
            Content {
                purpose: 8,
                hints: 0,
            },
            Content {
                purpose: 9,
                hints: 0,
            },
            Content {
                purpose: 0,
                hints: 1 << 11,
            },
        ] {
            for (key, mask) in [(0xffc7, 0), (0xffc5, 4), (0xffe1, 4), (0xffe1, 1 << 30)] {
                assert!(matches!(f.key(&d, ct, key, mask), Output::Pass));
            }
            assert!(!f.bypass && f.buffer.is_empty());
            assert_eq!(f.buffer.layout(), Layout::En);
        }
        assert!(matches!(f.key(&d, PUBLIC, 0xffc6, 0), Output::Pass));
        f.key(&d, PUBLIC, 0xffc7, 0);
        assert!(f.bypass);
        f.key(&d, PUBLIC, 0xffc7, 0);
        f.key(&d, PUBLIC, 0xffc5, 4);
        assert_eq!(f.buffer.layout(), Layout::Ru);
        f.key(&d, PUBLIC, 0xffe1, 4);
        f.key(&d, PUBLIC, 0xffe1, 1 << 30);
        assert_eq!(f.buffer.layout(), Layout::En);
        for key in b"ghbdtn" {
            f.key(&d, PUBLIC, *key as u32, 0);
        }
        assert!(matches!(f.key(&d,PUBLIC,0xffc4,0),Output::Preview(s) if *s=="ghbdtn"));
    }

    #[test]
    fn address_navigation_leaves_the_completion_to_the_browser() {
        let d = Detector::new(Preferences::default());
        let url = Content {
            purpose: 5,
            hints: 0,
        };
        let mut f = Field::default();
        f.focus(true);
        for key in [0xff0d, 0xff8d, 0xff52, 0xff54, 0xff09, 0xfe20, 0xff1b] {
            for c in b"git" {
                assert!(matches!(f.key(&d, url, *c as u32, 0), Output::Preview(_)));
            }
            assert!(matches!(f.key(&d, url, key, 0), Output::Pass));
            assert!(f.buffer.is_empty());
            assert!(matches!(f.key(&d, url, key, 1 << 30), Output::Pass));
        }
    }

    #[test]
    fn address_search_keeps_russian_letters_and_manual_preview() {
        let d = Detector::new(Preferences::default());
        let url = Content {
            purpose: Content::URL,
            hints: 0,
        };
        let mut f = Field::default();
        f.focus(true);
        for (keys, word) in [
            ("ghbdtn", "привет"),
            ("vbh", "мир"),
            ("vj;yj", "можно"),
            ("[jxe", "хочу"),
            ("k.lb", "люди"),
        ] {
            let mut last = Output::Pass;
            for k in keys.bytes() {
                last = f.key(&d, url, k.into(), 0);
            }
            if keys != "ghbdtn" {
                assert!(
                    matches!(last,Output::Preview(ref s) if **s==*word),
                    "{keys}"
                );
            }
            assert!(
                matches!(f.key(&d,url,32,0),Output::Commit(s,true) if *s==format!("{word} ")),
                "{keys}"
            );
        }
        f.focus(true);
        for k in b"[jxe" {
            f.key(&d, url, (*k).into(), 0);
        }
        assert!(matches!(f.key(&d,url,32,0),Output::Commit(s,true) if *s=="хочу "));
        f.focus(true);
        f.key(&d, url, 0xffc5, 0);
        for k in b"ghbdt" {
            f.key(&d, url, (*k).into(), 0);
        }
        f.key(&d, url, 0xffc5, 0);
        assert!(matches!(f.key(&d,url,110,0),Output::Preview(s) if *s=="привет"));
    }
    #[test]
    fn address_search_only_on_space_preserves_hosts() {
        let d = Detector::new(Preferences::default());
        let url = Content {
            purpose: 5,
            hints: 0,
        };
        let mut f = Field::default();
        f.focus(true);
        for (typed, expected) in [
            ("ghbdtn ", "привет "),
            ("ghbdtn.com ", "ghbdtn.com "),
            ("https://ghbdtn.ru/test ", "https://ghbdtn.ru/test "),
            ("localhost:9000 ", "localhost:9000 "),
        ] {
            let mut f = Field::default();
            f.focus(true);
            let mut out = String::new();
            for c in typed.chars() {
                match f.key(&d, url, c as u32, 0) {
                    Output::Commit(text, handled) => {
                        out.push_str(&text);
                        if !handled {
                            out.push(c)
                        }
                    }
                    Output::Pass => out.push(c),
                    _ => {}
                }
            }
            assert_eq!(out, expected);
        }
        for hints in [1 << 11, 1 << 12, 1 << 13] {
            assert!(matches!(
                f.key(&d, Content { purpose: 5, hints }, 103, 0),
                Output::Pass
            ));
            assert!(f.buffer.is_empty());
        }
    }
}
