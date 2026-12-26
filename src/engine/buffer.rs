use super::{Decision, Detector, Layout, command};
use zeroize::{Zeroize, Zeroizing};

/// A preedit word belongs to one focused field. Nothing is written to disk.
#[derive(Default)]
pub struct Buffer {
    layout: Layout,
    word: Zeroizing<String>,
    override_switch: Option<bool>,
    manual_length: usize,
    literal_line: bool,
    literal_token: bool,
}

impl Buffer {
    pub fn is_empty(&self) -> bool {
        self.word.is_empty()
    }
    pub fn layout(&self) -> Layout {
        self.layout
    }
    pub fn len_chars(&self) -> usize {
        self.word.chars().count()
    }

    pub(super) fn feedback(&self, detector: &Detector) -> Option<(Zeroizing<String>, bool)> {
        let switch = self.override_switch?;
        if self.literal_line
            || self.literal_token
            || self.manual_length != self.word.len()
            || !(3..=24).contains(&self.len_chars())
            || self.word.chars().skip(1).any(char::is_uppercase)
        {
            return None;
        }
        let lower = Zeroizing::new(self.word.to_lowercase());
        if !super::typo::eligible(&lower) || detector.has_rule(&lower) {
            return None;
        }
        let auto = detector.decide(&self.word, true);
        if switch && auto.switch {
            return None;
        }
        if !switch && !auto.switch && detector.repair(&self.word, self.layout).is_none() {
            return None;
        }
        Some((lower, switch))
    }

    pub fn push(&mut self, key: char) {
        self.manual_length = 0;
        if self.word.is_empty() && matches!(key, 'а'..='я'|'А'..='Я'|'ё'|'Ё') {
            self.layout = Layout::Ru;
        }
        let c = if self.layout == Layout::Ru {
            Layout::En.map(key)
        } else {
            key
        };
        if self.len_chars() >= 64 {
            return;
        }
        // Never reallocate a partially typed word. Leave room for space and NUL.
        if self.word.capacity() == 0 {
            self.word.reserve_exact(64 * 4 + 2);
        }
        self.word.push(c);
    }

    pub fn backspace(&mut self) {
        self.manual_length = 0;
        if let Some((pos, _)) = self.word.char_indices().next_back() {
            self.word[pos..].zeroize();
            self.word.truncate(pos);
        }
        if self.is_empty() {
            self.override_switch = None;
        }
    }

    pub fn cancel(&mut self) {
        self.manual_length = self.word.len();
        self.override_switch = Some(false);
    }

    pub fn toggle(&mut self, detector: &Detector) {
        if self.word.is_empty() {
            self.layout = self.layout.opposite();
        } else {
            self.manual_length = self.word.len();
            self.override_switch = Some(!self.decision(detector, false).switch);
        }
    }

    fn decision(&self, detector: &Detector, finished: bool) -> Decision {
        let mut d = detector.decide(&self.word, finished);
        d.switch = self
            .override_switch
            .unwrap_or(!self.literal_line && !self.literal_token && d.switch);
        d
    }
    // Before the first non-letter in an address field, the buffer only
    // contains physical A-Z keys. Undo the internal layout for literal hosts.
    pub fn address_prefix(&self) -> Zeroizing<String> {
        let mut raw = Zeroizing::new(String::with_capacity(self.word.len() + 1));
        if self.layout == Layout::Ru {
            raw.extend(self.word.chars().map(|ch| Layout::Ru.map(ch)));
        } else {
            raw.push_str(&self.word);
        }
        raw
    }

    pub fn preview(&self, detector: &Detector) -> Zeroizing<String> {
        let d = self.decision(detector, false);
        if d.switch {
            Zeroizing::new(d.convert(&self.word, self.layout))
        } else {
            let mut preview = Zeroizing::new(String::with_capacity(self.word.len() + 1));
            preview.push_str(&self.word);
            preview
        }
    }

    pub fn finish(&mut self, detector: &Detector) -> Zeroizing<String> {
        self.complete(detector, true)
    }

    pub fn complete(&mut self, detector: &Detector, check_spelling: bool) -> Zeroizing<String> {
        if check_spelling
            && self.override_switch.is_none()
            && !self.literal_line
            && !self.literal_token
            && let Some((text, flip)) = detector.repair(&self.word, self.layout)
        {
            self.word.zeroize();
            if flip {
                self.layout = self.layout.opposite();
            }
            return Zeroizing::new(text);
        }
        let d = self.decision(detector, true);
        self.override_switch = None;
        let word = std::mem::take(&mut self.word);
        if d.switch {
            let from = self.layout;
            self.layout = from.opposite();
            return Zeroizing::new(d.convert(&word, from));
        }
        if command(&Zeroizing::new(word.to_ascii_lowercase())) {
            self.literal_line = true;
        }
        word
    }
    pub fn delimiter(&mut self, c: char) {
        self.literal_token = !c.is_whitespace();
        if c == '\n' {
            self.literal_line = false;
        }
    }
    pub fn clear(&mut self) {
        self.word.zeroize();
        self.literal_line = false;
        self.literal_token = false;
        self.override_switch = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Preferences;
    #[test]
    fn erase_removed_bytes_and_clear_allocation() {
        let mut b = Buffer::default();
        for c in "текст".chars() {
            b.push(c);
        }
        let before = b.word.len();
        b.backspace();
        assert_eq!(b.word.as_str(), "текс");
        let n = b.word.len();
        // SAFETY: this region belonged to the initialized string. No reallocation
        // or aliasing mutation occurs while the slice is used.
        unsafe {
            assert!(
                std::slice::from_raw_parts(b.word.as_ptr().add(n), before - n)
                    .iter()
                    .all(|x| *x == 0)
            );
        }
        b.clear();
        assert!(b.is_empty());
        // SAFETY: zeroize initializes all spare capacity, including the former text.
        unsafe {
            assert!(
                std::slice::from_raw_parts(b.word.as_ptr(), b.word.capacity())
                    .iter()
                    .all(|x| *x == 0)
            );
        }
    }

    #[test]
    fn bilingual_input_and_cancel() {
        let d = Detector::new(Preferences::default());
        let mut b = Buffer::default();
        for c in "ghbdtn".chars() {
            b.push(c);
        }
        assert_eq!(b.preview(&d).as_str(), "привет");
        b.cancel();
        assert_eq!(b.finish(&d).as_str(), "ghbdtn");
        for (src, want, layout) in [
            ("ghbdtn", "привет", Layout::Ru),
            ("hello", "hello", Layout::En),
        ] {
            for c in src.chars() {
                b.push(c);
            }
            assert_eq!(b.finish(&d).as_str(), want);
            assert_eq!(b.layout(), layout);
        }
        assert_eq!(d.correct("руддщ"), "hello");
        assert_eq!(d.correct("https://example.com"), "https://example.com");
    }
}
