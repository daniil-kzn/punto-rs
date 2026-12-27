use super::{Detector, Layout, convert, frequency, plausibility, protected};
use crate::settings::{Sensitivity, Settings};
use zeroize::Zeroizing;

fn position(c: char) -> (i32, i32) {
    if c == '`' {
        return (0, -2);
    }
    for (row, keys) in ["qwertyuiop[]", "asdfghjkl;'", "zxcvbnm,."]
        .iter()
        .enumerate()
    {
        if let Some(col) = keys.find(c) {
            return (row as i32, 2 * col as i32 + row as i32);
        }
    }
    (-10, -10)
}

#[derive(Default)]
struct Candidates {
    best: Option<&'static str>,
    score: i32,
    second: i32,
}
impl Candidates {
    fn consider(&mut self, word: &str, bonus: i32) {
        let Some((&candidate, &count)) = super::language::FREQUENCY.get_key_value(word) else {
            return;
        };
        let score = i32::from(count) + bonus;
        if self.best == Some(candidate) {
            self.score = self.score.max(score);
            return;
        }
        if score > self.score {
            self.second = self.score;
            self.score = score;
            self.best = Some(candidate);
        } else {
            self.second = self.second.max(score)
        }
    }
}

// Enumerate the radius-one Damerau–Levenshtein neighborhood. Reuse a
// bounded scratch buffer and keep only references to dictionary words.
fn nearest(word: &str, layout: Layout, s: Settings) -> Option<&'static str> {
    let original = frequency(word);
    if original > 10 {
        return None;
    }
    let alphabet = if layout == Layout::En {
        "abcdefghijklmnopqrstuvwxyz"
    } else {
        "абвгдежзийклмнопрстуфхцчшщъыьэюяё"
    };
    let physical = |c| {
        if layout == Layout::En {
            c
        } else {
            Layout::Ru.map(c)
        }
    };
    let mut best = Candidates::default();
    let mut tmp = Zeroizing::new(String::with_capacity(word.len() + 4));
    let mut visit = |left: &str, a: Option<char>, b: Option<char>, right: &str, bonus: i32| {
        zeroize::Zeroize::zeroize(&mut *tmp);
        tmp.push_str(left);
        tmp.extend(a);
        tmp.extend(b);
        tmp.push_str(right);
        best.consider(&tmp, bonus)
    };
    for (i, c) in word.char_indices() {
        let left = &word[..i];
        let right = &word[i + c.len_utf8()..];
        let repeated = left.ends_with(c) || right.starts_with(c);
        if s.transpose
            && let Some(n) = right.chars().next()
            && n != c
        {
            visit(left, Some(n), Some(c), &right[n.len_utf8()..], 4);
        }
        if s.extra {
            visit(left, None, None, right, if repeated { 5 } else { 0 });
        }
        let (row, col) = position(physical(c));
        for n in alphabet.chars() {
            if s.missing {
                visit(
                    left,
                    Some(n),
                    Some(c),
                    right,
                    if n == c || left.ends_with(n) { 6 } else { 0 },
                );
            }
            if s.substitute && n != c {
                let (r, x) = position(physical(n));
                if (r - row).abs() <= 1 && (x - col).abs() <= 2 {
                    visit(left, Some(n), None, right, if repeated { 3 } else { 0 });
                }
            }
        }
    }
    if s.missing {
        for n in alphabet.chars() {
            visit(
                word,
                Some(n),
                None,
                "",
                if word.ends_with(n) { 6 } else { 0 },
            );
        }
    }
    let candidate = best.best?;
    let min = match s.typo_level {
        Sensitivity::Low => 20,
        Sensitivity::Normal => 18,
        Sensitivity::High => 16,
    };
    let freq = frequency(candidate);
    if original >= 8
        && candidate.chars().count() < word.chars().count()
        && s.typo_level != Sensitivity::High
    {
        return None;
    }
    let len = word.chars().count();
    let bonus = best.score - freq;
    if s.typo_level != Sensitivity::High {
        let target_len = candidate.chars().count();
        if len == 4 && bonus < 4 || bonus == 0 && (target_len < len || len < 6 && target_len == len)
        {
            return None;
        }
    }
    // Give extra weight to distinctive errors on longer words. The two
    // corpora differ in size, so equivalent Russian counts are lower.
    let adjustment = if len >= 5 && layout == Layout::Ru {
        2
    } else {
        0
    };
    let evidence = if len >= 5 && bonus >= 4 { 3 } else { 0 };
    if freq < min - adjustment - evidence
        || best.score < best.second + 3
        || original > 0 && (best.score < freq + 5 || freq < original + 9)
    {
        return None;
    }
    Some(candidate)
}

pub(super) fn eligible(word: &str) -> bool {
    word.chars().all(|c| matches!(c,'a'..='z'|'а'..='я'|'ё'))
        && Layout::from_word(word).is_some()
        && !protected(word, word)
        && !matches!(
            word,
            "async"
                | "await"
                | "return"
                | "true"
                | "false"
                | "null"
                | "enum"
                | "struct"
                | "class"
                | "public"
                | "interface"
                | "package"
                | "match"
                | "while"
                | "else"
                | "break"
                | "continue"
                | "printf"
                | "println"
                | "localhost"
                | "http"
                | "https"
                | "json"
                | "yaml"
                | "html"
                | "grpc"
                | "postgres"
                | "nginx"
                | "redis"
                | "mysql"
                | "linux"
                | "rust"
                | "python"
                | "github"
                | "gitlab"
                | "docker"
                | "kubernetes"
                | "codex"
                | "chrome"
        )
}

impl Detector {
    pub(super) fn repair(&self, word: &str, source: Layout) -> Option<(String, bool)> {
        let s = self.settings();
        if s.mode == crate::settings::Mode::Original || !s.typos || word.len() > 128 {
            return None;
        }
        let base = word.trim_end_matches(['.', ',', '!', '?', ':', ';', '…']);
        if !(usize::from(s.typo_min.max(s.min_length))..=24).contains(&base.chars().count())
            || base.chars().skip(1).any(char::is_uppercase)
        {
            return None;
        }
        let lower = Zeroizing::new(base.to_lowercase());
        if (base != word && source == Layout::En && super::known_key_word(word))
            || (s.mode == crate::settings::Mode::Hybrid
                && self.dictionary.find(base, &lower) == Some(super::Action::Keep))
            || !eligible(&lower)
            || self.has_rule(&lower)
            || self.has_rule(&Zeroizing::new(word.to_lowercase()))
        {
            return None;
        }
        let mapped = Zeroizing::new(convert(&lower, source));
        if self.has_rule(&mapped) || frequency(&mapped) > 0 {
            return None;
        }
        let (candidate, switch) = if let Some(c) = nearest(&lower, source, s) {
            (c, false)
        } else {
            if frequency(&lower) > 0
                || !eligible(&mapped)
                || plausibility(&mapped) < plausibility(&lower) + 25
            {
                return None;
            }
            (nearest(&mapped, source.opposite(), s)?, true)
        };
        if !eligible(candidate) {
            return None;
        }
        let mut text = String::with_capacity(candidate.len() + word.len() + 4);
        let mut letters = candidate.chars();
        if base.starts_with(char::is_uppercase) {
            text.extend(letters.next()?.to_uppercase());
        }
        text.extend(letters);
        text.push_str(&word[base.len()..]);
        Some((text, switch))
    }

    pub(super) fn has_rule(&self, lower: &str) -> bool {
        self.preferences.exact.contains_key(lower)
            || self.preferences.learned.contains_key(lower)
            || self
                .preferences
                .prefixes
                .iter()
                .any(|p| lower.starts_with(p))
    }
}
