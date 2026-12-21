use std::{fs, path::PathBuf};

#[derive(Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    #[default]
    System,
    Light,
    Dark,
}

fn file() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap())
        .join("Library/Application Support/Porty/settings.json")
}

#[derive(Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Prefs {
    #[serde(default)]
    pub mode: Mode,
    /// Set once the first-launch setup is finished or skipped.
    #[serde(default)]
    pub setup_done: bool,
}

impl Prefs {
    pub fn load() -> Self {
        let Ok(bytes) = fs::read(file()) else {
            return Self::default();
        };
        // Version 0.0.1 stored only the appearance mode.
        serde_json::from_slice(&bytes)
            .or_else(|_| {
                serde_json::from_slice(&bytes).map(|mode| Prefs {
                    mode,
                    setup_done: false,
                })
            })
            .unwrap_or_default()
    }
    pub fn save(self) -> std::io::Result<()> {
        let tmp = file().with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec(&self)?)?;
        fs::rename(tmp, file())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_old_format() {
        let old: Mode = serde_json::from_slice(b"\"Dark\"").unwrap();
        assert!(old == Mode::Dark);
        let prefs: Prefs = serde_json::from_slice(br#"{"mode":"Light"}"#).unwrap();
        assert!(prefs.mode == Mode::Light && !prefs.setup_done);
    }
}
