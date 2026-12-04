use std::{path::PathBuf, sync::OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Vietnamese,
}

impl Language {
    fn parse(value: &str) -> Option<Self> {
        match value
            .trim()
            .split(['-', '_', '.'])
            .next()?
            .to_ascii_lowercase()
            .as_str()
        {
            "en" => Some(Self::English),
            "vi" => Some(Self::Vietnamese),
            _ => None,
        }
    }
}

pub fn settings_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let directory = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    #[cfg(target_os = "macos")]
    let directory = PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support");
    #[cfg(not(any(windows, target_os = "macos")))]
    let directory = PathBuf::from(std::env::var_os("XDG_CONFIG_HOME")?);
    Some(directory.join("Trend Wave"))
}

fn file() -> Option<PathBuf> {
    Some(settings_dir()?.join("language.txt"))
}

pub fn current() -> Language {
    static CURRENT: OnceLock<Language> = OnceLock::new();
    *CURRENT.get_or_init(|| {
        std::env::args_os()
            .skip(1)
            .find_map(|arg| Language::parse(arg.to_str()?.strip_prefix("--lang=")?))
            .or_else(|| Language::parse(&std::fs::read_to_string(file()?).ok()?))
            .or_else(|| Language::parse(&std::env::var("LANG").ok()?))
            .unwrap_or(Language::English)
    })
}

pub fn restart(code: &str) -> std::io::Result<()> {
    let path = file().ok_or_else(|| std::io::Error::other("No settings directory"))?;
    std::fs::create_dir_all(path.parent().expect("settings file has a parent"))?;
    std::fs::write(path, code)?;
    std::process::Command::new(std::env::current_exe()?).spawn()?;
    Ok(())
}

macro_rules! tr {
    ($english:literal, $vietnamese:literal) => {
        match $crate::language::current() {
            $crate::language::Language::English => $english,
            $crate::language::Language::Vietnamese => $vietnamese,
        }
    };
}
pub(crate) use tr;

#[cfg(test)]
mod tests {
    use super::Language;

    #[test]
    fn accepts_supported_languages_and_locales() {
        assert_eq!(Language::parse("vi-VN\r\n"), Some(Language::Vietnamese));
        assert_eq!(Language::parse("en_US.UTF-8"), Some(Language::English));
        assert_eq!(Language::parse("fr"), None);
    }
}
