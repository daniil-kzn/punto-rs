#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Layout {
    #[default]
    En,
    Ru,
}

impl Layout {
    pub fn opposite(self) -> Self {
        match self {
            Self::En => Self::Ru,
            Self::Ru => Self::En,
        }
    }
    pub fn from_word(s: &str) -> Option<Self> {
        let en = s.chars().any(|c| c.is_ascii_alphabetic());
        let ru = s.chars().any(|c| matches!(c, 'а'..='я'|'А'..='Я'|'ё'|'Ё'));
        match (en, ru) {
            (true, false) => Some(Self::En),
            (false, true) => Some(Self::Ru),
            _ => None,
        }
    }
    pub fn map(self, c: char) -> char {
        let (src, dst) = if self == Self::En { (EN, RU) } else { (RU, EN) };
        src.chars()
            .position(|v| v == c)
            .and_then(|i| dst.chars().nth(i))
            .unwrap_or(c)
    }
}

const EN: &str = r#"`qwertyuiop[]asdfghjkl;'zxcvbnm,./~QWERTYUIOP{}ASDFGHJKL:"ZXCVBNM<>?@#$^&|"#;
const RU: &str = r#"ёйцукенгшщзхъфывапролджэячсмитьбю.ЁЙЦУКЕНГШЩЗХЪФЫВАПРОЛДЖЭЯЧСМИТЬБЮ,"№;:?/"#;

pub fn convert(s: &str, source: Layout) -> String {
    let mut result = String::with_capacity(s.len() * 3 + 2);
    result.extend(s.chars().map(|c| source.map(c)));
    result
}
