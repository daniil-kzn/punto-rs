#[cfg(feature = "desktop")]
use crate::Preferences;
use std::path::PathBuf;

pub const BUS: &str = "io.github.puntors.Engine";
pub const OBJECT: &str = "/io/github/puntors/Engine";
pub const OPTIONS: [&str; 4] = ["layout", "flip", "pause", "cancel"];
pub const CHORDS: &[&str] = &["Off", "Alt+Shift", "Ctrl+Shift"];
pub const KEYS: &[&str] = &[
    "Off",
    "Esc",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "Ctrl+F7",
    "Ctrl+F8",
    "Ctrl+F9",
    "Ctrl+F10",
    "Shift+F7",
    "Shift+F8",
    "Shift+F9",
    "Shift+F10",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Original,
    Enhanced,
    Hybrid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sensitivity {
    Low,
    Normal,
    High,
}
impl Sensitivity {
    pub(crate) fn threshold(self) -> i32 {
        match self {
            Self::Low => 60,
            Self::Normal => 37,
            Self::High => 25,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub mode: Mode,
    pub single_indicator: bool,
    pub private_fields: bool,
    pub learning: bool,
    pub repetitions: u8,
    pub typos: bool,
    pub typo_min: u8,
    pub typo_level: Sensitivity,
    pub transpose: bool,
    pub missing: bool,
    pub extra: bool,
    pub substitute: bool,
    pub sensitivity: Sensitivity,
    pub min_length: u8,
    pub ngrams: bool,
    pub enabled: bool,
    pub notify: bool,
    pub sound: bool,
    pub keys: [&'static str; 4],
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Enhanced,
            single_indicator: false,
            private_fields: false,
            learning: true,
            repetitions: 3,
            typos: true,
            typo_min: 4,
            typo_level: Sensitivity::Normal,
            transpose: true,
            missing: true,
            extra: true,
            substitute: true,
            sensitivity: Sensitivity::Normal,
            min_length: 3,
            ngrams: true,
            enabled: true,
            notify: false,
            sound: false,
            keys: ["Alt+Shift", "F8", "F9", "Esc"],
        }
    }
}
impl Settings {
    pub(crate) fn set(&mut self, option: &str, value: &str) -> Result<(), String> {
        let boolean = || match value {
            "on" => Ok(true),
            "off" => Ok(false),
            _ => Err("Ожидается on или off"),
        };
        match option {
            "mode" => {
                self.mode = match value {
                    "original" => Mode::Original,
                    "enhanced" => Mode::Enhanced,
                    "hybrid" => Mode::Hybrid,
                    _ => return Err("Неизвестный режим".into()),
                }
            }
            "single_indicator" => self.single_indicator = boolean()?,
            "private_fields" => self.private_fields = boolean()?,
            "learning" => self.learning = boolean()?,
            "repetitions" => {
                self.repetitions = value
                    .parse()
                    .ok()
                    .filter(|v| (2..=10).contains(v))
                    .ok_or("Допустимо от 2 до 10 повторов")?
            }
            "typos" => self.typos = boolean()?,
            "typo_min" => {
                self.typo_min = value
                    .parse()
                    .ok()
                    .filter(|v| (4..=10).contains(v))
                    .ok_or("Допустимая длина от 4 до 10")?
            }
            "transpose" => self.transpose = boolean()?,
            "missing" => self.missing = boolean()?,
            "extra" => self.extra = boolean()?,
            "substitute" => self.substitute = boolean()?,
            "typo_level" | "sensitivity" => {
                let level = match value {
                    "low" => Sensitivity::Low,
                    "normal" => Sensitivity::Normal,
                    "high" => Sensitivity::High,
                    _ => return Err("Неизвестная чувствительность".into()),
                };
                if option == "sensitivity" {
                    self.sensitivity = level
                } else {
                    self.typo_level = level
                }
            }
            "min_length" => {
                self.min_length = value
                    .parse()
                    .ok()
                    .filter(|v| (1..=8).contains(v))
                    .ok_or("Допустимая длина от 1 до 8")?
            }
            "ngrams" => self.ngrams = boolean()?,
            "enabled" => self.enabled = boolean()?,
            "notify" => self.notify = boolean()?,
            "sound" => self.sound = boolean()?,
            _ => {
                let i = OPTIONS
                    .iter()
                    .position(|k| *k == option)
                    .ok_or("Неизвестный параметр")?;
                let list = if i == 0 { CHORDS } else { KEYS };
                self.keys[i] = list
                    .iter()
                    .copied()
                    .find(|k| *k == value)
                    .ok_or("Неизвестная клавиша")?;
            }
        }
        Ok(())
    }
    pub(crate) fn validate(&self) -> Result<(), String> {
        for (i, key) in self.keys.iter().enumerate() {
            if *key != "Off" && self.keys[..i].contains(key) {
                return Err("Эта комбинация уже назначена".into());
            }
        }
        Ok(())
    }
}

pub fn config_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PUNTO_CONFIG").filter(|p| !p.is_empty()) {
        return Some(path.into());
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let local = dir.join("preferences.txt");
    if local.is_file() || dir.ends_with(".local/share/punto-rs") {
        return Some(local);
    }
    let project = dir
        .ancestors()
        .take(3)
        .find(|d| d.join("Cargo.toml").is_file())?;
    let config = project.join("data/preferences.txt");
    config.is_file().then_some(config)
}

#[cfg(feature = "desktop")]
pub mod editor {
    use super::*;
    use std::{fs, io::Write, os::unix::fs::OpenOptionsExt, path::Path};
    use zeroize::Zeroizing;

    pub fn edit(path: &Path, kind: &str, value: &str, remove: bool) -> Result<Preferences, String> {
        Preferences::ensure_installed(path)?;
        crate::config::checked_parent(path).map_err(|e| e.to_string())?;
        let old = Preferences::read(path)?;
        if value.is_empty() || value.chars().any(char::is_whitespace) {
            return Err("Введите одно слово без пробелов".into());
        }
        let learned = matches!(kind, "learn-keep" | "learn-switch");
        let rule = learned || matches!(kind, "keep" | "prefix" | "switch");
        let mut next = Zeroizing::new(String::new());
        for line in old.lines() {
            let mut fields = line.split_whitespace();
            let name = fields.next();
            if kind == "clear-learned"
                && remove
                && matches!(name, Some("learn-keep" | "learn-switch"))
            {
                continue;
            }
            if name == Some(kind)
                && (!rule
                    || fields
                        .next()
                        .is_some_and(|s| s.to_lowercase() == value.to_lowercase()))
            {
                continue;
            }
            next.push_str(line);
            next.push('\n');
        }
        if !remove {
            if rule {
                let current = Preferences::parse(&next)?;
                let lower = value.to_lowercase();
                if learned
                    && (!current.settings.learning
                        || current.learned.contains_key(&lower)
                        || current.prefixes.iter().any(|p| lower.starts_with(p)))
                {
                    return Err("Предложение уже неактуально".into());
                }
                if kind != "prefix" && current.exact.contains_key(&lower) {
                    return Err("Слово уже есть в другом списке".into());
                }
            }
            next.push_str(&format!("{kind} {value}\n"));
        }
        let prefs = Preferences::parse(&next)?;
        if Preferences::read(path)? != old {
            return Err("Файл изменился. Повторите правку".into());
        }
        atomic_write(path, &next).map_err(|e| e.to_string())?;
        Ok(prefs)
    }
    pub fn atomic_write(path: &Path, text: &str) -> std::io::Result<()> {
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let parent = fs::File::open(dir)?;
        let tmp = path.with_extension(format!("tmp-{}", gio::glib::uuid_string_random()));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        let result = file
            .write_all(text.as_bytes())
            .and_then(|_| file.sync_all())
            .and_then(|_| fs::rename(&tmp, path))
            .and_then(|_| parent.sync_all());
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
    impl Preferences {
        pub fn rules(&self, kind: &str) -> Vec<String> {
            let mut words: Vec<String> = if kind == "prefix" {
                self.prefixes.iter().cloned().collect()
            } else {
                let map = if kind.starts_with("learn-") {
                    &self.learned
                } else {
                    &self.exact
                };
                map.iter()
                    .filter(|(_, switch)| **switch == kind.ends_with("switch"))
                    .map(|(word, _)| word.clone())
                    .collect()
            };
            words.sort();
            words
        }
    }
}

#[cfg(all(test, feature = "desktop"))]
mod tests {
    use super::*;
    use crate::Detector;
    use std::{
        fs,
        os::unix::fs::{DirBuilderExt, PermissionsExt},
    };
    #[test]
    fn editor_preserves_rules_checks_conflicts_and_writes_privately() {
        let dir = std::env::temp_dir().join(format!("ps-edit-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let file = dir.join("preferences.txt");
        editor::atomic_write(&file, "# test\nkeep rust\n").unwrap();
        for (k, v) in [
            ("min_length", "5"),
            ("ngrams", "off"),
            ("sensitivity", "low"),
            ("notify", "on"),
            ("sound", "on"),
            ("enabled", "off"),
            ("layout", "Ctrl+Shift"),
            ("pause", "F10"),
            ("keep", "ghbdtn"),
            ("prefix", "abc"),
            ("switch", "hello"),
        ] {
            editor::edit(&file, k, v, false).unwrap();
        }
        let p = Preferences::load(&file).unwrap();
        assert_eq!(
            p.settings,
            Settings {
                notify: true,
                sound: true,
                enabled: false,
                keys: ["Ctrl+Shift", "F8", "F10", "Esc"],
                sensitivity: Sensitivity::Low,
                min_length: 5,
                ngrams: false,
                ..Settings::default()
            }
        );
        assert_eq!(p.rules("keep"), ["ghbdtn", "rust"]);
        assert_eq!(p.rules("prefix"), ["abc"]);
        let d = Detector::new(p);
        assert_eq!(d.correct("ghbdtn"), "ghbdtn");
        assert_eq!(d.correct("hello"), "руддщ");
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("# test\nkeep rust\n"));
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        for (k, v) in [
            ("min_length", "0"),
            ("min_length", "9"),
            ("sensitivity", "maximum"),
            ("ngrams", "?"),
            ("pause", "F8"),
            ("cancel", "Unknown"),
            ("keep", "test\nsound on"),
            ("switch", "GHBDTN"),
        ] {
            assert!(editor::edit(&file, k, v, false).is_err());
        }
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        let d = Detector::new(editor::edit(&file, "keep", "GHBDTN", true).unwrap());
        assert_eq!(d.correct("ghbdtn"), "привет");
        fs::remove_dir_all(dir).unwrap();
    }
}
