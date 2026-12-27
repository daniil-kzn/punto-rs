#[cfg(all(target_os = "linux", feature = "ibus"))]
mod input;

use punto_rs::settings::config_path;
use punto_rs::{Detector, Layout, Preferences, convert};
use zeroize::Zeroizing;

fn load() -> Result<Detector, String> {
    let path = config_path();
    #[cfg(unix)]
    if let Some(path) = &path {
        Preferences::ensure_installed(path)?;
    }
    let preferences = path
        .as_deref()
        .map(Preferences::load)
        .transpose()?
        .unwrap_or_default();
    Ok(Detector::new(preferences))
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let command = args.next();
    match command.as_deref() {
        Some("--check" | "--flip") => {
            let detector = load()?;
            for word in args {
                let word = Zeroizing::new(word);
                let out = Zeroizing::new(if command.as_deref() == Some("--flip") {
                    convert(&word, Layout::from_word(&word).unwrap_or_default())
                } else {
                    detector.correct(&word)
                });
                println!("{}", out.as_str());
            }
            Ok(())
        }
        #[cfg(all(target_os = "linux", feature = "ibus"))]
        Some("--ibus" | "--register") => {
            input::run(load()?, command.as_deref() == Some("--register"))
        }
        Some("--help" | "-h") | None => {
            println!(
                "punto-rs --check WORD... | --flip WORD...\nLinux/IBus: --register (session) | --ibus (component)"
            );
            Ok(())
        }
        _ => Err("Unknown option. Use --help.".into()),
    }
}
fn main() {
    if let Err(message) = run() {
        eprintln!("punto-rs: {message}");
        std::process::exit(1);
    }
}
