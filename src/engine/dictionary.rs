use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub(super) enum Action {
    Force,
    Keep,
    Switch,
}

#[derive(Clone, Copy)]
struct Rule {
    action: Action,
    mode: u8,
    case: bool,
    position: usize,
    after_minus: bool,
}

pub(super) struct Dictionary {
    rules: HashMap<&'static str, Vec<Rule>>,
    triggers: HashSet<String>,
    max_bytes: usize,
}

impl Dictionary {
    pub fn load() -> Self {
        let mut rules: HashMap<_, Vec<_>> = HashMap::new();
        let mut max_bytes = 0;
        for (position, line) in include_str!("../../data/rules.txt").lines().enumerate() {
            let (flags, key) = line
                .strip_prefix('_')
                .and_then(|s| s.split_once(' '))
                .unwrap_or(("", line));
            let action = if flags.contains('A') {
                Action::Force
            } else if flags.contains('E') {
                Action::Keep
            } else {
                Action::Switch
            };
            let mode = if flags.contains('P') {
                b'P'
            } else if flags.contains('B') {
                b'B'
            } else {
                0
            };
            let rule = Rule {
                action,
                mode,
                case: flags.contains('C'),
                position,
                after_minus: flags.contains('D'),
            };
            if !key.is_empty() {
                max_bytes = max_bytes.max(key.len());
                rules.entry(key).or_default().push(rule);
            }
        }
        let triggers = include_str!("../../data/triggers.txt")
            .lines()
            .map(str::to_lowercase)
            .collect();
        Self {
            rules,
            triggers,
            max_bytes,
        }
    }

    pub fn triggered(&self, lower: &str) -> bool {
        lower
            .char_indices()
            .take(6)
            .any(|(i, c)| self.triggers.contains(&lower[..i + c.len_utf8()]))
    }

    // Scan substrings up to the longest key. Preserve the file order within each priority.
    pub fn find(&self, word: &str, lower: &str) -> Option<Action> {
        self.first(word, lower).map(|r| r.action)
    }

    fn first(&self, word: &str, lower: &str) -> Option<&Rule> {
        let mut best: Option<&Rule> = None;
        for (text, case) in [(word, true), (lower, false)] {
            for (start, _) in text.char_indices() {
                for (offset, c) in text[start..].char_indices() {
                    let end = start + offset + c.len_utf8();
                    if end - start > self.max_bytes {
                        break;
                    }
                    if let Some(matches) = self.rules.get(&text[start..end]) {
                        for r in matches {
                            if case != r.case
                                || (r.mode != 0 && start != 0)
                                || (r.mode == b'P' && end != text.len())
                            {
                                continue;
                            }
                            let rank = (r.action, r.position);
                            if best.is_none_or(|old| rank < (old.action, old.position)) {
                                best = Some(r);
                            }
                        }
                    }
                }
            }
        }
        best
    }
}

// Decision at 0x41c6f5, restricted to system rules. Explicit user rules
// are resolved by the caller before entering this branch.
fn resolve(source: Option<&Rule>, target: Option<&Rule>, minus: bool) -> bool {
    let Some(rule) = source else { return false };
    if rule.action == Action::Keep || (minus && rule.after_minus) {
        return false;
    }
    rule.action == Action::Force || target.is_none_or(|r| r.action == Action::Keep)
}

impl Dictionary {
    pub(super) fn original(&self, word: &str, other: &str, minus: bool) -> bool {
        use zeroize::Zeroizing;
        let lookup = |w: &str| {
            let stem = w.trim_end_matches(['!', '?', ' ', '\t', '\r', '\n']);
            self.first(stem, &Zeroizing::new(stem.to_lowercase()))
        };
        resolve(lookup(word), lookup(other), minus)
    }
}

#[test]
fn matches_x86_dictionary_and_decision_blocks() {
    use super::{Layout, convert};
    let dict = Dictionary::load();
    let mut cases = 0;
    for line in include_str!("../../tests/original.txt").lines() {
        let mut fields = line.split_whitespace();
        let word = fields.next().unwrap();
        let other = convert(word, Layout::from_word(word).unwrap());
        for text in [word, other.as_str()] {
            let rule = dict.first(text, &text.to_lowercase());
            let actual = rule.map_or(0, |r| {
                1 + match r.action {
                    Action::Keep => 16,
                    Action::Force => 32,
                    Action::Switch => 0,
                } + if r.after_minus { 64 } else { 0 }
            });
            assert_eq!(
                actual,
                fields.next().unwrap().parse::<i32>().unwrap(),
                "{text}"
            );
        }
        for minus in [false, true] {
            assert_eq!(
                dict.original(word, &other, minus),
                fields.next().unwrap() == "1",
                "{word} minus={minus}"
            );
        }
        cases += 1;
    }
    assert_eq!(cases, 385);
}
