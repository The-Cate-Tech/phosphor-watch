// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! The play list: which files count, and in what order.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

const MEDIA: &[&str] = &[
    "mkv", "mp4", "m4v", "mov", "webm", "avi", "mpg", "mpeg", "m2v", "ts", "m2ts", "mts", "vob", "wmv", "asf", "flv", "ogv",
    "ogm", "3gp", "3g2", "mxf", "divx", "rmvb", "mp3", "flac", "ogg", "oga", "opus", "wav", "m4a", "aac", "wma", "aiff", "aif",
    "ac3", "dts", "mka", "wv", "ape", "alac", "mp2",
];
pub const SUBTITLES: &[&str] = &["srt", "ass", "ssa", "vtt"];

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}
pub fn is_media(p: &Path) -> bool {
    MEDIA.contains(&ext(p).as_str())
}
pub fn is_subtitle(p: &Path) -> bool {
    SUBTITLES.contains(&ext(p).as_str())
}

/// "Episode 2" before "Episode 10".
pub fn natural(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let take = |i: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = i.next_if(|c| c.is_ascii_digit()) {
                        s.push(c);
                    }
                    let t = s.trim_start_matches('0').to_string();
                    (t.len(), t)
                };
                match take(&mut x).cmp(&take(&mut y)) {
                    Ordering::Equal => {}
                    o => return o,
                }
            }
            (Some(c), Some(d)) => match c.cmp(&d) {
                Ordering::Equal => {
                    x.next();
                    y.next();
                }
                o => return o,
            },
        }
    }
}

fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn in_folder(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_media(p) && !name(p).starts_with('.') && p.is_file())
        .collect();
    v.sort_by(|a, b| natural(&name(a), &name(b)));
    v
}

#[derive(Debug, Default, PartialEq)]
pub struct List {
    pub files: Vec<PathBuf>,
    pub at: usize,
    /// Several files were chosen, so go on to the next by itself. One file
    /// brings its folder along for the next and previous buttons only.
    pub keep_going: bool,
}

pub fn make_list(opened: &[PathBuf]) -> List {
    if let [one] = opened {
        if one.is_dir() {
            return List { files: in_folder(one), at: 0, keep_going: true };
        }
        let mut files = one.parent().map(in_folder).unwrap_or_default();
        let at = match files.iter().position(|f| f == one) {
            Some(i) => i,
            None => {
                files = vec![one.clone()];
                0
            }
        };
        return List { files, at, keep_going: false };
    }
    let mut files = Vec::new();
    for p in opened {
        if p.is_dir() {
            files.extend(in_folder(p))
        } else if !is_subtitle(p) {
            // Chosen along with its film; `sidecar` finds it there.
            files.push(p.clone())
        }
    }
    List { files, at: 0, keep_going: true }
}

/// film.srt or film.en.srt beside film.mkv.
pub fn sidecar(film: &Path) -> Option<PathBuf> {
    let stem = film.file_stem()?.to_string_lossy().to_lowercase();
    let mut v: Vec<PathBuf> = std::fs::read_dir(film.parent()?)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let n = name(p).to_lowercase();
            is_subtitle(p) && n.strip_prefix(&stem).is_some_and(|r| r.starts_with('.') && r.len() <= 12)
        })
        .collect();
    v.sort_by_key(|p| (name(p).len(), name(p)));
    v.into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn touch(d: &Path, n: &str) -> PathBuf {
        let p = d.join(n);
        std::fs::write(&p, "").unwrap();
        p
    }
    #[test]
    fn lists() {
        let d = tempfile::tempdir().unwrap();
        for n in ["Ep 10.mkv", "Ep 2.mkv", "ep 1.mkv", "notes.txt", ".hidden.mkv"] {
            touch(d.path(), n);
        }
        let l = make_list(&[d.path().join("Ep 2.mkv")]);
        let names: Vec<_> = l.files.iter().map(|f| name(f)).collect();
        assert_eq!(names, ["ep 1.mkv", "Ep 2.mkv", "Ep 10.mkv"]);
        assert_eq!((l.at, l.keep_going), (1, false));
        assert!(make_list(&[d.path().to_path_buf()]).keep_going);
        // An odd name still plays, alone.
        let odd = touch(d.path(), "clip.unknown");
        assert_eq!(make_list(std::slice::from_ref(&odd)).files, [odd]);
        let (film, sub) = (touch(d.path(), "a.mkv"), touch(d.path(), "a.srt"));
        assert_eq!(make_list(&[film.clone(), sub]).files, [film]);
    }
    #[test]
    fn subtitles_beside_the_film() {
        let d = tempfile::tempdir().unwrap();
        let film = touch(d.path(), "Film.mkv");
        touch(d.path(), "Film 2.srt");
        assert_eq!(sidecar(&film), None);
        let en = touch(d.path(), "film.en.srt");
        assert_eq!(sidecar(&film), Some(en));
        let s = touch(d.path(), "Film.srt");
        assert_eq!(sidecar(&film), Some(s));
    }
}
