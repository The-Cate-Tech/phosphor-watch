// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Subtitle files beside a film: SubRip (.srt), WebVTT (.vtt) and the words of
//! .ass and .ssa. Watch reads and draws these itself. Handing them to
//! GStreamer adds a stream to a film that's already starting, and now and
//! then the film then never starts (docs/DECISIONS.md, 15).

use gtk::glib;
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    /// Milliseconds.
    pub from: u64,
    pub to: u64,
    /// Pango markup, already checked.
    pub text: String,
}

/// Bigger than any real one; a mislabelled film shouldn't be read whole.
const LARGEST: u64 = 20 * 1024 * 1024;

pub fn load(p: &Path) -> Result<Vec<Cue>, String> {
    let size = std::fs::metadata(p).map_err(|e| e.to_string())?.len();
    if size > LARGEST {
        return Err("it's too big to be a subtitle file".into());
    }
    let cues = parse(&decode(&std::fs::read(p).map_err(|e| e.to_string())?));
    if cues.is_empty() {
        Err("there are no subtitles in it that Watch can read".into())
    } else {
        Ok(cues)
    }
}

/// UTF-8 or UTF-16 where the file says so; otherwise the old Windows
/// lettering, which is what subtitle files that aren't Unicode mostly use.
fn decode(b: &[u8]) -> String {
    let wide = |le: bool| {
        let u: Vec<u16> = b[2..]
            .chunks_exact(2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        String::from_utf16_lossy(&u)
    };
    match b {
        [0xff, 0xfe, ..] => wide(true),
        [0xfe, 0xff, ..] => wide(false),
        _ => match std::str::from_utf8(b) {
            Ok(s) => s.trim_start_matches('\u{feff}').to_string(),
            Err(_) => glib::convert(b, "UTF-8", "WINDOWS-1252")
                .ok()
                .and_then(|(v, _)| String::from_utf8(v.to_vec()).ok())
                .unwrap_or_else(|| String::from_utf8_lossy(b).into_owned()),
        },
    }
}

/// "01:02:03,500", "02:03.500" and "1:02:03.50" in milliseconds.
fn time(s: &str) -> Option<u64> {
    let s = s.trim().replace(',', ".");
    let (whole, part) = s.split_once('.').unwrap_or((&s, "0"));
    let mut t = 0u64;
    for n in whole.split(':') {
        t = t.checked_mul(60)?.checked_add(n.trim().parse::<u32>().ok()? as u64)?;
    }
    let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).take(3).collect();
    let ms = format!("{digits:0<3}").parse::<u64>().ok()?;
    t.checked_mul(1000)?.checked_add(ms)
}

/// Keeps <i>, <b> and <u>; everything else in angle or curly brackets goes.
fn markup(raw: &str) -> String {
    let (mut rich, mut plain, mut rest) = (String::new(), String::new(), raw);
    while let Some(i) = rest.find(['<', '{']) {
        let (before, from) = rest.split_at(i);
        let close = if from.starts_with('<') { '>' } else { '}' };
        let Some(j) = from.find(close) else { break };
        let tag = from[1..j].to_lowercase();
        let known = |t: &str| matches!(t.trim_start_matches('/'), "i" | "b" | "u");
        // "{\an8}" is a tag; "{sighs}" and "3 < 4 > 2" are words.
        let is_tag = if close == '}' {
            tag.starts_with('\\')
        } else {
            tag.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '/' || c == '!')
        };
        for s in [&mut rich, &mut plain] {
            s.push_str(&glib::markup_escape_text(before));
            if !is_tag {
                s.push_str(&glib::markup_escape_text(&from[..j + 1]));
            }
        }
        if close == '>' && known(&tag) {
            rich.push_str(&format!("<{tag}>"));
        }
        rest = &from[j + 1..];
    }
    for s in [&mut rich, &mut plain] {
        s.push_str(&glib::markup_escape_text(rest));
    }
    let good = gtk::pango::parse_markup(&rich, '\0').is_ok();
    (if good { rich } else { plain }).trim().to_string()
}

pub fn parse(text: &str) -> Vec<Cue> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out: Vec<Cue> = Vec::new();
    if text.lines().any(|l| l.starts_with("Dialogue:")) {
        for l in text.lines().filter_map(|l| l.strip_prefix("Dialogue:")) {
            let p: Vec<&str> = l.splitn(10, ',').collect();
            // \p1 starts a drawing, not words.
            if let ([_, a, b, .., words], false) = (p.as_slice(), l.contains("\\p1")) {
                if let (10, Some(from), Some(to)) = (p.len(), time(a), time(b)) {
                    let w = words.replace("\\N", "\n").replace("\\n", "\n").replace("\\h", " ");
                    out.push(Cue { from, to, text: markup(&w) });
                }
            }
        }
    } else {
        let lines: Vec<&str> = text.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            let Some((a, b)) = lines[i].split_once("-->") else {
                i += 1;
                continue;
            };
            let mut words = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim().is_empty() && !lines[i].contains("-->") {
                words.push(lines[i]);
                i += 1;
            }
            // After the end time, WebVTT may say where to put it.
            if let (Some(from), Some(to)) = (time(a), b.split_whitespace().next().and_then(time)) {
                out.push(Cue { from, to, text: markup(&words.join("\n")) });
            }
        }
    }
    out.retain(|c| c.to > c.from && !c.text.is_empty());
    out.sort_by_key(|c| c.from);
    out
}

/// Everything on screen at this moment.
pub fn at(cues: &[Cue], ms: u64) -> String {
    let end = cues.partition_point(|c| c.from <= ms);
    // Long ones may have begun well before their neighbours.
    let v: Vec<&str> = cues[end.saturating_sub(50)..end].iter().filter(|c| ms < c.to).map(|c| c.text.as_str()).collect();
    v.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times() {
        assert_eq!(time("01:02:03,500"), Some(3723500));
        assert_eq!(time("02:03.5"), Some(123500));
        assert_eq!(time("0:00:01.05"), Some(1050));
        assert_eq!(time("nonsense"), None);
        assert_eq!(time("99999999999:00:00"), None);
    }
    #[test]
    fn srt_and_vtt() {
        let c = parse("1\r\n00:00:01,000 --> 00:00:02,000\r\n<i>Hello</i> & <font color=red>you</font>\r\ntwo\r\n\r\n2\r\n00:00:01,500 --> 00:00:03,000\r\n{\\an8}Top\r\n");
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].text, "<i>Hello</i> &amp; you\ntwo");
        assert_eq!(at(&c, 1600), "<i>Hello</i> &amp; you\ntwo\nTop");
        assert_eq!(at(&c, 2500), "Top");
        assert_eq!(at(&c, 3000), "");
        let v = parse("WEBVTT\n\nNOTE x\n\nid\n00:01.000 --> 00:02.000 line:0 align:start\n3 < 4 {sighs}\n");
        assert_eq!(v[0].text, "3 &lt; 4 {sighs}");
    }
    #[test]
    fn broken_tags_become_plain_words() {
        assert_eq!(parse("0:01 --> 0:02\n<i>half <b>way</i>\n")[0].text, "half way");
    }
    #[test]
    fn ass() {
        let c = parse("[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{\\b1}One, two\\Nthree\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{\\p1}m 0 0 l 1 1\n");
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].text, "One, two\nthree");
    }
    #[test]
    fn old_lettering() {
        assert_eq!(decode(b"caf\xe9 \x93x\x94"), "café “x”");
        assert_eq!(decode(b"\xff\xfeh\0i\0"), "hi");
        assert_eq!(decode("\u{feff}é".as_bytes()), "é");
    }
}
