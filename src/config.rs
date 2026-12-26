use std::collections::{HashMap, HashSet};
use std::fs::OpenOptions;
use std::io::Read;
use std::path::Path;
use zeroize::Zeroizing;

const MAX_BYTES: u64 = 64 * 1024;
const MAX_RULES: usize = 1024;

#[derive(Default)]
pub struct Preferences {
    pub settings: crate::settings::Settings,
    pub(crate) learned: HashMap<String, bool>,
    pub(crate) exact: HashMap<String, bool>,
    pub(crate) prefixes: HashSet<String>,
}

impl Preferences {
    pub fn load(path: &Path) -> Result<Self, String> {
        Self::read(path)
            .and_then(|s| Self::parse(&s))
            .map_err(|why| format!("{}: {why}", path.display()))
    }

    pub(crate) fn read(path: &Path) -> Result<Zeroizing<String>, String> {
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY);
        }
        let file = options.open(path).map_err(|e| e.to_string())?;
        // Check the opened file, not a path that could have changed since lookup.
        let meta = file.metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.len() > MAX_BYTES {
            return Err("expected a regular file up to 64 KiB".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            verify_owner(meta.uid(), meta.mode())?;
        }
        let mut contents = Zeroizing::new(String::with_capacity(MAX_BYTES as usize + 1));
        file.take(MAX_BYTES + 1)
            .read_to_string(&mut contents)
            .map_err(|e| e.to_string())?;
        if contents.len() > MAX_BYTES as usize {
            return Err("preferences exceed 64 KiB".into());
        }
        Ok(contents)
    }

    pub(crate) fn parse(contents: &str) -> Result<Self, String> {
        if contents.len() > MAX_BYTES as usize {
            return Err("preferences exceed 64 KiB".into());
        }
        let mut prefs = Self::default();
        let mut count = 0;
        for (i, line) in contents.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let invalid = || format!("invalid rule at line {}", i + 1);
            let mut fields = line.split_whitespace();
            let kind = fields.next();
            let value = fields.next().ok_or_else(invalid)?;
            if fields.next().is_some()
                || value.chars().count() > 64
                || !value
                    .chars()
                    .all(|c| c.is_ascii_graphic() || matches!(c,'а'..='я'|'А'..='Я'|'ё'|'Ё'))
            {
                return Err(invalid());
            }
            if let Some(name) = kind
                && !matches!(
                    name,
                    "keep" | "switch" | "prefix" | "learn-keep" | "learn-switch"
                )
            {
                prefs.settings.set(name, value)?;
                continue;
            }
            count += 1;
            if count > MAX_RULES {
                return Err("more than 1024 rules".into());
            }
            let value = value.to_lowercase();
            match kind {
                Some("learn-keep" | "learn-switch") => {
                    if !value.chars().all(char::is_alphabetic) {
                        return Err(invalid());
                    }
                    prefs.learned.insert(value, kind == Some("learn-switch"));
                }
                Some("prefix") => {
                    prefs.prefixes.insert(value);
                }
                Some("keep" | "switch") => {
                    prefs.exact.insert(value, kind == Some("switch"));
                }
                _ => return Err(invalid()),
            }
        }
        prefs.settings.validate()?;
        Ok(prefs)
    }
}

#[cfg(unix)]
fn verify_owner(owner: u32, mode: u32) -> Result<(), String> {
    // SAFETY: geteuid takes no arguments and cannot fail.
    if owner != unsafe { libc::geteuid() } || mode & 0o022 != 0 {
        return Err("preferences must belong to this user and deny group/other writes".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_rules() {
        for value in [
            "switch",
            "unknown arg",
            "prefix a b",
            "keep a\u{0}b",
            "keep x\u{202e}y",
        ] {
            assert!(Preferences::parse(value).is_err());
        }
        assert!(Preferences::parse(&format!("keep {}", "я".repeat(65))).is_err());
        assert!(Preferences::parse(&"keep word\n".repeat(MAX_RULES + 1)).is_err());
        let p = Preferences::parse("keep Тест\nswitch тест\nprefix abc").unwrap();
        assert_eq!(p.exact.get("тест"), Some(&true));
        assert!(p.prefixes.contains("abc"));
    }
    #[cfg(unix)]
    #[test]
    fn validates_descriptor_and_permissions() {
        use std::fs;
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
        let dir = std::env::temp_dir().join(format!("punto-prefs-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let path = dir.join("prefs");
        fs::write(&path, "keep test").unwrap();
        let chmod = |m| fs::set_permissions(&path, fs::Permissions::from_mode(m)).unwrap();
        chmod(0o600);
        assert!(Preferences::load(&path).is_ok());
        assert!(Preferences::load(&dir).is_err());
        symlink(&path, dir.join("link")).unwrap();
        assert!(Preferences::load(&dir.join("link")).is_err());
        for mode in [0o620, 0o602] {
            chmod(mode);
            assert!(Preferences::load(&path).is_err());
        }
        // SAFETY: geteuid has no preconditions.
        assert!(verify_owner(unsafe { libc::geteuid() } ^ 1, 0o600).is_err());
        chmod(0o600);
        fs::write(&path, vec![b' '; MAX_BYTES as usize + 1]).unwrap();
        assert!(Preferences::load(&path).is_err());
        fs::write(&path, [0xff]).unwrap();
        assert!(Preferences::load(&path).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
