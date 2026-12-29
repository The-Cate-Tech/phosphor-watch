// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! What this computer can play, asked of GStreamer itself rather than guessed
//! from package names.

use gst::prelude::*;

/// Why something is or isn't included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Rocky and RHEL's own packages, or Watch itself.
    BuiltIn,
    /// The codec install (RPM Fusion's FFmpeg).
    Codecs,
}

pub struct Format {
    pub name: &'static str,
    pub used_by: &'static str,
    pub caps: &'static str,
    pub from: Origin,
}

const fn f(name: &'static str, used_by: &'static str, caps: &'static str, from: Origin) -> Format {
    Format { name, used_by, caps, from }
}

pub const FORMATS: &[Format] = &[
    f(
        "H.264",
        "Most videos, phones and cameras",
        "video/x-h264, stream-format=(string)avc, alignment=(string)au",
        Origin::Codecs,
    ),
    f(
        "H.265 (HEVC)",
        "4K films, iPhones, newer cameras",
        "video/x-h265, stream-format=(string)hvc1, alignment=(string)au",
        Origin::Codecs,
    ),
    f(
        "AV1",
        "YouTube and newer web video",
        "video/x-av1, stream-format=(string)obu-stream, alignment=(string)tu",
        Origin::BuiltIn,
    ),
    f("VP9 and VP8", "YouTube and WebM", "video/x-vp9", Origin::BuiltIn),
    f("MPEG-2", "TV recordings and DVD rips", "video/mpeg, mpegversion=(int)2, systemstream=(boolean)false", Origin::BuiltIn),
    f("MPEG-4 (DivX, Xvid)", "Older AVI files", "video/mpeg, mpegversion=(int)4, systemstream=(boolean)false", Origin::Codecs),
    f("VC-1 and Windows Media", "WMV files, some Blu-ray rips", "video/x-wmv, wmvversion=(int)3", Origin::Codecs),
    f("Apple ProRes", "Editing and camera masters", "video/x-prores", Origin::Codecs),
    f("AAC", "Sound in most videos, M4A", "audio/mpeg, mpegversion=(int)4", Origin::BuiltIn),
    f("MP3", "Music", "audio/mpeg, mpegversion=(int)1, layer=(int)3", Origin::BuiltIn),
    f("FLAC, Opus and Vorbis", "Music and web video", "audio/x-flac", Origin::BuiltIn),
    f("Dolby Digital", "Films and TV", "audio/x-ac3", Origin::BuiltIn),
    f("Dolby Digital Plus", "Streaming rips", "audio/x-eac3", Origin::Codecs),
    f("DTS", "Blu-ray rips", "audio/x-dts", Origin::Codecs),
    f("Dolby TrueHD", "Blu-ray rips", "audio/x-true-hd", Origin::Codecs),
    f("Apple Lossless", "Music from iTunes", "audio/x-alac", Origin::Codecs),
];

/// How a format gets played here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Missing,
    /// Only the graphics card does it. Cards refuse some kinds (10-bit 4:2:2
    /// from cameras, say), so the codecs are still worth having.
    CardOnly,
    Works,
}

/// Decoders that run on the graphics card, by element name.
pub fn is_card(element: &str) -> bool {
    element.starts_with("nv") || element.starts_with("va") || element.starts_with("v4l2")
}

pub fn how(format: &Format) -> How {
    let Ok(caps) = format.caps.parse::<gst::Caps>() else {
        return How::Missing;
    };
    let mut card = false;
    for d in gst::ElementFactory::factories_with_type(gst::ElementFactoryType::DECODER, gst::Rank::MARGINAL) {
        if d.can_sink_any_caps(&caps) {
            if !is_card(&d.name()) {
                return How::Works;
            }
            card = true;
        }
    }
    if card {
        How::CardOnly
    } else {
        How::Missing
    }
}

pub fn check() -> Vec<(&'static Format, How)> {
    FORMATS.iter().map(|x| (x, how(x))).collect()
}

/// The row for something a file asked for ("video/x-h264, level=…").
pub fn find(caps: &str) -> Option<&'static Format> {
    let want = caps.parse::<gst::Caps>().ok()?;
    let s = want.structure(0)?;
    if let Some(name) = match s.name().as_str() {
        "video/x-vp8" => Some("VP9 and VP8"),
        "audio/x-opus" | "audio/x-vorbis" => Some("FLAC, Opus and Vorbis"),
        "video/x-divx" | "video/x-xvid" | "video/x-msmpeg" => Some("MPEG-4 (DivX, Xvid)"),
        "audio/x-wma" | "video/x-wmv" => Some("VC-1 and Windows Media"),
        _ => None,
    } {
        return FORMATS.iter().find(|f| f.name == name);
    }
    FORMATS.iter().find(|f| {
        f.caps
            .parse::<gst::Caps>()
            .ok()
            .and_then(|c| {
                let k = c.structure(0)?;
                // "video/mpeg" and "audio/mpeg" are several formats, told apart by number.
                let same = |field| match (k.get::<i32>(field), s.get::<i32>(field)) {
                    (Ok(a), Ok(b)) => a == b,
                    _ => true,
                };
                Some(k.name() == s.name() && same("mpegversion") && same("layer"))
            })
            .unwrap_or(false)
    })
}

/// Would the codec install add anything?
pub fn codecs_wanted(all: &[(&'static Format, How)]) -> bool {
    all.iter().any(|(x, h)| x.from == Origin::Codecs && *h != How::Works)
}

pub fn playable(caps: &gst::CapsRef) -> bool {
    gst::ElementFactory::factories_with_type(gst::ElementFactoryType::DECODER, gst::Rank::MARGINAL)
        .iter()
        .any(|d| d.can_sink_any_caps(caps))
}

/// Put graphics card decoders first, or out of the way.
pub fn prefer_card(on: bool) {
    let reg = gst::Registry::get();
    for d in gst::ElementFactory::factories_with_type(
        gst::ElementFactoryType::DECODER | gst::ElementFactoryType::MEDIA_VIDEO,
        gst::Rank::NONE,
    ) {
        let n = d.name();
        // Only the everyday formats: nvjpegdec and friends stay as they are.
        if ["h264", "h265", "av1", "vp9", "vp8", "mpeg2"].iter().any(|c| n.contains(c)) && is_card(&n) {
            // A second card has its own copy (nvh264device1dec); first one wins.
            let above = if n.contains("device") || n.contains("render") { 5 } else { 10 };
            let rank = if on { gst::Rank::PRIMARY + above } else { gst::Rank::NONE };
            if d.rank() != rank {
                d.set_rank(rank);
                // A running player keeps its own list of decoders and only
                // renews it when the registry gains or loses one. A changed
                // rank alone goes unnoticed (docs/DECISIONS.md, 20).
                reg.remove_feature(&d);
                let _ = reg.add_feature(&d);
            }
        }
    }
}

/// Watch never goes online. Some files (HLS playlists, MOV reference files)
/// name web addresses, so every GStreamer part that could fetch one is taken
/// out of this process.
pub fn stay_offline() -> Vec<String> {
    let reg = gst::Registry::get();
    let mut gone = Vec::new();
    for feat in reg.features(gst::ElementFactory::static_type()) {
        let Ok(fac) = feat.downcast::<gst::ElementFactory>() else { continue };
        let local = ["file", "fd", "data", "appsrc", "appsink", "pushfile", "imagefile"];
        let protocols = fac.uri_protocols();
        if !protocols.is_empty() && !protocols.iter().any(|p| local.contains(&p.as_str())) {
            gone.push(fac.name().to_string());
            reg.remove_feature(&fac);
        }
    }
    gone
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_format_can_be_asked_about() {
        gst::init().unwrap();
        for x in FORMATS {
            assert!(x.caps.parse::<gst::Caps>().is_ok(), "{}", x.name);
        }
    }
    #[test]
    fn a_files_wish_finds_its_row() {
        gst::init().unwrap();
        for (caps, name) in [
            ("video/x-h264, level=(string)3.1, profile=(string)high-4:2:2", "H.264"),
            ("video/x-h265, profile=(string)main-10", "H.265 (HEVC)"),
            ("video/mpeg, mpegversion=(int)4, systemstream=(boolean)false", "MPEG-4 (DivX, Xvid)"),
            ("video/mpeg, mpegversion=(int)2", "MPEG-2"),
            ("audio/mpeg, mpegversion=(int)1, layer=(int)3", "MP3"),
            ("audio/mpeg, mpegversion=(int)4", "AAC"),
            ("audio/x-dts", "DTS"),
            ("audio/x-wma, wmaversion=(int)2", "VC-1 and Windows Media"),
        ] {
            assert_eq!(find(caps).map(|f| f.name), Some(name), "{caps}");
        }
        assert!(find("video/x-strange").is_none() && find("").is_none());
    }
    #[test]
    fn nothing_left_that_can_fetch() {
        gst::init().unwrap();
        stay_offline();
        for p in ["http", "https", "rtsp", "rtmp", "udp", "ftp"] {
            assert!(gst::Element::make_from_uri(gst::URIType::Src, &format!("{p}://127.0.0.1/x"), None).is_err(), "{p}");
        }
        assert!(gst::Element::make_from_uri(gst::URIType::Src, "file:///x", None).is_ok());
    }
}
