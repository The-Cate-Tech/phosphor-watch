// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Settings, and where each long file was stopped. Positions are kept under a
//! number worked out from the file's name, so the list itself names no files.

use gtk::glib;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub volume: f64,
    pub subtitles: bool,
    /// Show a subtitle file found beside a film, until someone turns one off.
    pub beside: bool,
    pub subtitle_size: String,
    pub remember: bool,
    pub use_card: bool,
    /// Show the codec window at start while something is missing.
    pub codec_popup: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            volume: 1.0,
            subtitles: false,
            beside: true,
            subtitle_size: "normal".into(),
            remember: true,
            use_card: true,
            codec_popup: true,
        }
    }
}

fn dir(base: PathBuf) -> PathBuf {
    base.join("phosphor-watch")
}

fn write(path: &Path, text: &str) {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let Some(parent) = path.parent() else { return };
    let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(parent);
    let tmp = path.with_extension("tmp");
    let r = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .and_then(|_| std::fs::rename(&tmp, path));
    if let Err(e) = r {
        eprintln!("phosphor-watch: couldn't save {}: {e}", path.display());
    }
}

impl Settings {
    fn path() -> PathBuf {
        dir(glib::user_config_dir()).join("settings.json")
    }
    pub fn load() -> Settings {
        let mut s: Settings =
            std::fs::read_to_string(Self::path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        s.volume = if s.volume.is_finite() { s.volume.clamp(0.0, 1.5) } else { 1.0 };
        s
    }
    pub fn save(&self) {
        if let Ok(t) = serde_json::to_string_pretty(self) {
            write(&Self::path(), &t);
        }
    }
}

/// Newest last, at most `KEEP`.
#[derive(Default, Serialize, Deserialize)]
pub struct Positions(Vec<(u64, u64)>);
const KEEP: usize = 200;

/// FNV-1a: small, and the same on every version.
fn key(file: &Path) -> u64 {
    use std::os::unix::ffi::OsStrExt;
    file.as_os_str().as_bytes().iter().fold(0xcbf29ce484222325, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}

impl Positions {
    fn path() -> PathBuf {
        let state = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| glib::home_dir().join(".local/state"));
        dir(state).join("positions.json")
    }
    pub fn load() -> Positions {
        std::fs::read_to_string(Self::path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        if let Ok(t) = serde_json::to_string(self) {
            write(&Self::path(), &t);
        }
    }
    pub fn forget_all() {
        let _ = std::fs::remove_file(Self::path());
    }
    pub fn get(&self, file: &Path) -> Option<u64> {
        let k = key(file);
        self.0.iter().find(|(x, _)| *x == k).map(|(_, s)| *s)
    }
    /// Seconds. Short files, the first half minute and the credits don't count.
    pub fn set(&mut self, file: &Path, at: u64, length: u64) {
        let k = key(file);
        self.0.retain(|(x, _)| *x != k);
        if length >= 300 && at >= 30 && at < length - length / 20 {
            self.0.push((k, at));
        }
        let extra = self.0.len().saturating_sub(KEEP);
        self.0.drain(..extra);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn positions() {
        let mut p = Positions::default();
        let f = Path::new("/films/a.mkv");
        p.set(f, 1000, 6000);
        assert_eq!(p.get(f), Some(1000));
        p.set(f, 5900, 6000);
        assert_eq!(p.get(f), None, "finished");
        p.set(f, 100, 200);
        assert_eq!(p.get(f), None, "short");
        for i in 0..KEEP + 5 {
            p.set(Path::new(&format!("/{i}")), 1000, 6000);
        }
        assert_eq!(p.0.len(), KEEP);
        assert!(!serde_json::to_string(&p).unwrap().contains("films"));
    }
    #[test]
    fn old_or_broken_settings_still_load() {
        let s: Settings = serde_json::from_str("{\"volume\":0.5,\"gone\":1}").unwrap();
        assert_eq!(s.volume, 0.5);
        assert!(s.remember);
    }
}
