use std::env;
use std::fs;
use std::path::PathBuf;

use crate::ui::theme::ThemeKind;

#[derive(Clone, Debug)]
pub struct Config {
    pub theme: ThemeKind,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: ThemeKind::MicaDark,
        }
    }
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
            if !xdg.trim().is_empty() {
                return Some(PathBuf::from(xdg).join("ttop").join("config.toml"));
            }
        }
        let home = env::var("HOME").ok()?;
        if home.trim().is_empty() {
            return None;
        }
        Some(PathBuf::from(home).join(".config").join("ttop").join("config.toml"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        let Ok(content) = fs::read_to_string(path) else {
            return Self::default();
        };

        let mut cfg = Self::default();
        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == "theme" {
                    let val = v.trim().trim_matches('"').trim_matches('\'');
                    if let Some(kind) = ThemeKind::from_key(val) {
                        cfg.theme = kind;
                    }
                }
            }
        }
        cfg
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let content = format!(
            "# ttop configuration\ntheme = \"{}\"\n",
            self.theme.key()
        );
        let _ = fs::write(path, content);
    }
}
