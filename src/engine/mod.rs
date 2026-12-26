mod buffer;
mod dictionary;
mod keyboard;
mod language;
mod learning;
pub use learning::Learning;
mod typo;
use crate::{Preferences, settings::Mode};
pub use buffer::Buffer;
use dictionary::{Action, Dictionary};
pub use keyboard::{Layout, convert};
use language::{frequency, plausibility};
use zeroize::Zeroizing;

pub struct Detector {
    dictionary: Dictionary,
    preferences: Preferences,
}

impl Detector {
    pub fn new(preferences: Preferences) -> Self {
        language::prepare();
        Self {
            dictionary: Dictionary::load(),
            preferences,
        }
    }

    pub fn settings(&self) -> crate::settings::Settings {
        self.preferences.settings
    }

    pub fn update_preferences(&mut self, preferences: Preferences) {
        self.preferences = preferences;
    }

    pub fn correct(&self, word: &str) -> String {
        self.recognize(word).0
    }

    pub fn recognize(&self, word: &str) -> (String, &'static str) {
        if let Some(source) = Layout::from_word(word)
            && let Some((text, sw)) = self.repair(word, source)
        {
            return (
                text,
                if sw {
                    "Раскладка и опечатка"
                } else {
                    "Опечатка"
                },
            );
        }
        let d = self.decide(word, true);
        let text = match Layout::from_word(word) {
            Some(layout) if d.switch => d.convert(word, layout),
            _ => word.to_owned(),
        };
        (text, d.reason)
    }

    fn decide(&self, word: &str, finished: bool) -> Decision {
        let whole = Decision {
            start: 0,
            end: word.len(),
            switch: false,
            comma: None,
            reason: "Нет однозначной раскладки",
        };
        let Some(source) = Layout::from_word(word) else {
            return whole;
        };
        if word.len() > 256 || word.chars().any(char::is_whitespace) {
            return whole;
        }
        let full = Zeroizing::new(word.to_lowercase());
        if let Some(&v) = self.preferences.exact.get(full.as_str()) {
            return whole.result(v, "Правило пользователя");
        }
        let mode = self.settings().mode;
        let minus = word.starts_with('-') && !word.starts_with("--");
        let (start, end) = if mode == Mode::Original {
            (usize::from(minus), word.trim_end_matches(['!', '?']).len())
        } else {
            bounds(word, source)
        };
        let d = Decision {
            start,
            end,
            ..whole
        };
        let base = &word[start..end];
        let lower = Zeroizing::new(base.to_lowercase());
        if let Some(&v) = self.preferences.exact.get(lower.as_str()) {
            return d.result(v, "Правило пользователя");
        }
        if self
            .preferences
            .prefixes
            .iter()
            .any(|p| lower.starts_with(p))
        {
            return d.result(false, "Исключение по префиксу");
        }
        if let Some(&sw) = self.preferences.learned.get(lower.as_str()) {
            return d.result(sw, "Подтверждённое правило");
        }
        let settings = self.settings();
        let length = base.chars().count();
        if mode == Mode::Original {
            if protected(base, &lower) {
                return d.result(false, "Защищённый формат или команда");
            }
            if !finished && !self.dictionary.triggered(&lower) {
                return d.result(false, "Ожидание конца слова");
            }
            let translated = Zeroizing::new(convert(base, source));
            let alt = Zeroizing::new(translated.to_lowercase());
            if self.preferences.exact.get(alt.as_str()) == Some(&false)
                || self.preferences.learned.get(alt.as_str()) == Some(&false)
            {
                return d.result(true, "Пользовательское исключение в другой раскладке");
            }
            return d.result(
                self.dictionary.original(base, &translated, minus),
                "Original · решение словаря",
            );
        }
        if length < usize::from(settings.min_length) {
            return d.result(false, "Короче минимальной длины");
        }
        if protected(base, &lower) {
            return d.result(false, "Защищённый формат или команда");
        }
        if !finished && !self.dictionary.triggered(&lower) {
            return d.result(false, "Ожидание конца слова");
        }

        let other = Zeroizing::new(convert(base, source));
        let mapped = Zeroizing::new(other.to_lowercase());
        let target = mapped.trim_end_matches([',', '.', ';']);
        if target != mapped.as_str()
            && (source != Layout::Ru || frequency(target) == 0 || frequency(&lower) > 0)
        {
            return d.result(false, "Неоднозначная пунктуация");
        }
        if self.preferences.exact.get(target) == Some(&false) {
            return d.result(true, "В другой раскладке слово из исключений");
        }
        if !target.chars().all(|c| matches!(c,'а'..='я'|'ё'|'a'..='z')) {
            return d.result(false, "Смешанный формат");
        }
        let a = frequency(&lower);
        let b = frequency(target);
        // An internal comma can mean б or a separator between two words.
        // Require independent evidence for both words before preserving it.
        if source == Layout::En
            && b == 0
            && let Some((left, right)) = base.split_once(',')
            && left.chars().count() >= 3
            && right.chars().count() >= 3
            && !right.contains(',')
        {
            if let Some((first, last)) = target.split_once('б')
                && frequency(first) > 0
                && frequency(last) > 0
                && self.decide(left, finished).switch
                && self.decide(right, finished).switch
            {
                return Decision {
                    comma: Some(start + left.len()),
                    ..d
                }
                .result(true, "Два слова в другой раскладке");
            }
            if frequency(&Zeroizing::new(left.to_lowercase())) > 0
                && frequency(&Zeroizing::new(right.to_lowercase())) > 0
            {
                return d.result(false, "Возможный список слов");
            }
        }
        let current = self.dictionary.find(base, &lower);
        let alternative = self.dictionary.find(&other, target);
        let rule = match (current, alternative) {
            (Some(Action::Force), _) => 28,
            (Some(Action::Keep), _) => -30,
            (Some(Action::Switch), None | Some(Action::Keep)) => 25,
            (_, Some(Action::Force | Action::Switch)) => -20,
            _ => 0,
        };
        let caps = base
            .chars()
            .filter(|c| c.is_alphabetic())
            .all(|c| c.is_uppercase());
        if caps && (length < 5 || b == 0) {
            return d.result(false, "Возможная аббревиатура");
        }
        if a > 0 && (b == 0 || b < a + 5) {
            return d.result(false, "Исходное слово есть в словаре");
        }
        if length <= 3 && (b < 8 || a > 0 && b < a + 8) {
            return d.result(false, "Недостаточно данных для короткого слова");
        }
        let weight = |n: i32| if n > 0 { 36 + 2 * n } else { 0 };
        let letters = if settings.ngrams {
            plausibility(target) - plausibility(&lower)
        } else {
            0
        };
        let mut score = weight(b) - weight(a) + letters + rule;
        if mode == Mode::Hybrid {
            if current == Some(Action::Keep) {
                return d.result(false, "Hybrid · словарное исключение");
            }
            if self.dictionary.original(base, &other, false) {
                score += 18
            } else if current.is_some() || alternative.is_some() {
                score -= 18
            }
        }
        // Long words contain more evidence than short abbreviations.
        let margin = match length {
            0..=3 => 24,
            4 => 8,
            5 => 0,
            _ => -6,
        };
        if score < settings.sensitivity.threshold() + margin {
            return d.result(false, "Недостаточная уверенность");
        }
        if b > 0 {
            d.result(true, "Частотное слово в другой раскладке")
        } else {
            d.result(true, "Сочетания букв и словарные правила")
        }
    }
}

struct Decision {
    start: usize,
    end: usize,
    switch: bool,
    comma: Option<usize>,
    reason: &'static str,
}

impl Decision {
    fn result(self, switch: bool, reason: &'static str) -> Self {
        Self {
            switch,
            reason,
            ..self
        }
    }
    fn convert(&self, word: &str, layout: Layout) -> String {
        let mut text = String::with_capacity(word.len() * 3 + 2);
        text.push_str(&word[..self.start]);
        text.extend(word[self.start..self.end].char_indices().map(|(i, ch)| {
            if self.comma == Some(self.start + i) {
                ch
            } else {
                layout.map(ch)
            }
        }));
        text.push_str(&word[self.end..]);
        text
    }
}

// Comma, period, brackets and quotes can also be Russian letters.
// Prefer a complete known translation before detaching ambiguous punctuation.
fn bounds(word: &str, layout: Layout) -> (usize, usize) {
    let paired = |c: char| "!?…()«»“”\"".contains(c);
    let inside = word.trim_matches(paired);
    let left = word.len() - word.trim_start_matches(paired).len();
    let ambiguous = |c: char| ".,;:'[]`".contains(c);
    let bare = inside.trim_matches(ambiguous);
    if bare.is_empty() {
        return (0, word.len());
    }
    let mut start = left + inside.len() - inside.trim_start_matches(ambiguous).len();
    let mut end = start + bare.len();
    if layout != Layout::En || inside == bare || frequency(&Zeroizing::new(bare.to_lowercase())) > 0
    {
        return (start, end);
    }
    // A leading б, ж or х and an ending х are common. Paired brackets
    // and quotes, however, enclose the word and must stay in place.
    let quoted = inside.starts_with('[') && inside.ends_with(']')
        || inside.starts_with('\'') && inside.ends_with('\'')
        || inside.starts_with('`') && inside.ends_with('`');
    if !quoted && inside.starts_with([',', ';', '[', '\'', '`']) {
        start = left;
    }
    if inside.ends_with(['[', '`']) {
        end = left + inside.len();
    }
    let translate = |span: &str| Zeroizing::new(convert(span, layout));
    let stem = translate(&word[start..end]);
    let mut score = frequency(&Zeroizing::new(stem.to_lowercase()));
    let mut best = (start, end);
    // Compare the remaining ambiguous keys against the punctuation-free
    // spelling. A period can also complete common endings like ую and ью.
    for (a, b) in [
        (left, end),
        (start, left + inside.len()),
        (left, left + inside.len()),
    ] {
        if (a, b) == (start, end) {
            continue;
        }
        let mapped = translate(&word[a..b]);
        let lower = Zeroizing::new(mapped.to_lowercase());
        let value = frequency(&lower);
        if value > score || (value > 0 && lower.ends_with('ю') && value + 3 >= score) {
            score = value;
            best = (a, b);
        }
    }
    if score == 0 && inside.ends_with('.') && !inside.ends_with("..") {
        best.1 = left + inside.len();
    }
    best
}

fn command(word: &str) -> bool {
    const KEYWORDS: &[&str] = &[
        "select", "insert", "update", "delete", "drop", "alter", "create", "git", "cargo",
        "docker", "sudo", "cd", "ls", "echo", "export", "curl", "ssh", "npm", "kubectl", "make",
        "fn", "let", "const", "var", "def", "import",
    ];
    KEYWORDS.contains(&word)
}

fn protected(word: &str, lower: &str) -> bool {
    let host = word.trim_end_matches('.');
    (word.chars().any(char::is_lowercase)
        && word
            .chars()
            .filter(|c| c.is_alphabetic())
            .skip(1)
            .any(char::is_uppercase))
        || word
            .chars()
            .any(|c| c.is_ascii_digit() || "_@:/\\=+#$%&*<>|(){}".contains(c))
        || (host.contains('.')
            && host.split('.').all(|part| {
                !part.is_empty() && part.chars().all(|c| c.is_alphabetic() || c == '-')
            }))
        || word.contains("--")
        || word.starts_with('-')
        || lower.starts_with("www.")
        || command(lower)
        || matches!(lower, "where" | "join" | "with" | "from" | "go")
}
