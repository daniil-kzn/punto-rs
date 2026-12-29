// Only the current word is retained. The client must confirm each edit at
// the expected caret before a subsequent key can change any committed text.
use zeroize::Zeroizing;

#[derive(Default)]
pub(super) struct Direct {
    pub capable: bool,
    caret: Option<usize>,
    expected: Option<usize>,
    shown: Zeroizing<String>,
}

impl Direct {
    pub fn reset(&mut self) {
        self.caret = None;
        self.expected = None;
        self.shown = Zeroizing::default();
    }

    pub fn pending(&self) -> bool {
        !self.shown.is_empty()
    }

    pub fn ready(&self) -> bool {
        self.caret.is_some()
    }

    pub fn confirm(&mut self, text: &str, cursor: usize, anchor: usize) {
        self.caret = None;
        if !self.capable || cursor != anchor || cursor != text.chars().count() {
            return;
        }
        if self.pending() {
            if self.expected != Some(cursor) || !text.ends_with(self.shown.as_str()) {
                return;
            }
        } else if !text.is_empty() && !text.ends_with(char::is_whitespace) {
            return;
        }
        self.caret = Some(cursor);
    }

    // Return a deletion count in characters and a byte offset into the new
    // text. Never delete more than the verified portion of our own word.
    pub fn change(&mut self, next: &str, finished: bool) -> (u32, usize) {
        let common = self
            .shown
            .chars()
            .zip(next.chars())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum::<usize>();
        let remove = self.shown[common..].chars().count();
        if finished || next.is_empty() {
            self.reset();
        } else if remove != 0 || common != next.len() {
            self.expected = self
                .caret
                .take()
                .map(|pos| pos - remove + next[common..].chars().count());
            self.shown = Zeroizing::new(next.to_owned());
        }
        (remove as u32, common)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_fresh_matching_caret_allows_replacement() {
        let mut d = Direct {
            capable: true,
            ..Default::default()
        };
        d.confirm("🙂 ", 2, 2);
        assert!(d.ready());
        assert_eq!(d.change("ф", false), (0, 0));
        assert!(!d.ready());
        for (text, cursor, anchor) in [
            ("🙂 ф", 3, 2),
            ("🙂 х", 3, 3),
            (" ф", 2, 2),
            ("🙂 ф!", 3, 3),
        ] {
            d.confirm(text, cursor, anchor);
            assert!(!d.ready());
        }
        d.confirm("🙂 ф", 3, 3);
        assert!(d.ready());
        assert_eq!(d.change("фа", false), (0, 2));
        d.confirm("🙂 фа", 4, 4);
        assert_eq!(d.change("fa ", true), (2, 0));
        assert!(!d.pending() && !d.ready());
    }
}
