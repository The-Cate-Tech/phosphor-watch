// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Which graphics cards are here, which driver runs them, and whether they can
//! decode video. A kernel driver is never installed from here: that changes
//! how the whole computer starts, so it stays a link to the proper guide.

use crate::sources::{self, Here, System};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Maker {
    Nvidia,
    Amd,
    Intel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub maker: Maker,
    /// The kernel driver in use: nvidia, nouveau, amdgpu, i915, xe.
    pub driver: Option<String>,
}

pub fn detect() -> Vec<Card> {
    detect_in(Path::new("/sys/class/drm"))
}

pub fn detect_in(drm: &Path) -> Vec<Card> {
    let mut found: Vec<Card> = std::fs::read_dir(drm)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            // card0, not renderD128 or card0-HDMI-A-1
            e.file_name().to_string_lossy().strip_prefix("card").is_some_and(|n| n.parse::<u32>().is_ok())
        })
        .filter_map(|e| {
            let dev = e.path().join("device");
            let maker = match std::fs::read_to_string(dev.join("vendor")).ok()?.trim() {
                "0x10de" => Maker::Nvidia,
                "0x1002" => Maker::Amd,
                "0x8086" => Maker::Intel,
                _ => return None,
            };
            let driver =
                std::fs::read_link(dev.join("driver")).ok().and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned()));
            Some(Card { maker, driver })
        })
        .collect();
    found.sort_by_key(|c| c.maker);
    found
}

#[derive(Debug, PartialEq, Eq)]
pub enum Fix {
    None,
    /// The helper's "intel" job, on Rocky and its relatives.
    IntelDriver,
    /// To type yourself, elsewhere.
    Commands(Vec<String>),
    Guide(&'static str),
}

pub struct Advice {
    pub ok: bool,
    pub title: String,
    pub text: &'static str,
    pub fix: Fix,
}

/// `decodes`: GStreamer offers a decoder on this maker's cards.
pub fn advise(card: &Card, decodes: bool, here: &Here) -> Advice {
    let el = here.system == Some(System::El);
    let guide = here.system.unwrap_or(System::El).nvidia_guide();
    let typed =
        |m| here.system.map(|s| sources::driver(s, here.rhel, m)).filter(|c| !c.is_empty()).map_or(Fix::None, Fix::Commands);
    let driver = card.driver.as_deref().unwrap_or("none");
    let name = match card.maker {
        Maker::Nvidia => "NVIDIA",
        Maker::Amd => "AMD",
        Maker::Intel => "Intel",
    };
    let title = format!("{name} graphics (driver: {driver})");
    let a = |ok, text, fix| Advice { ok, title: title.clone(), text, fix };
    if decodes {
        return a(true, "Ready. Video is decoded on this card.", Fix::None);
    }
    match (card.maker, driver) {
        (Maker::Nvidia, "nvidia") => a(
            false,
            "NVIDIA's driver runs, but its video part is missing or doesn't match. The guide lists the full set. Until then the processor plays video.",
            Fix::Guide(guide),
        ),
        (Maker::Nvidia, _) => a(
            false,
            "NVIDIA's own driver isn't running. Installing it changes how the computer starts, so Watch links to the guide instead of doing it for you. Until then the processor plays video.",
            Fix::Guide(guide),
        ),
        (Maker::Amd, _) if !el => a(false, "The card works, but its video part isn't there. Without it the processor plays video.", typed(Maker::Amd)),
        (Maker::Amd, _) => a(
            true,
            "The driver is fine, and there's nothing to install. Rocky and RHEL leave out its video part, so the processor plays video instead.",
            Fix::None,
        ),
        (Maker::Intel, _) => a(
            false,
            "Intel's video driver is missing. Without it the processor plays video.",
            if el { Fix::IntelDriver } else { typed(Maker::Intel) },
        ),
    }
}

/// Whether GStreamer found a working video decoder for this maker.
pub fn decodes(maker: Maker) -> bool {
    let prefix = if maker == Maker::Nvidia { "nv" } else { "va" };
    ["h264dec", "h265dec", "av1dec", "vp9dec"].iter().any(|d| gst::ElementFactory::find(&format!("{prefix}{d}")).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_cards_and_drivers() {
        let d = tempfile::tempdir().unwrap();
        for (card, vendor, driver) in [
            ("card0", "0x8086", "i915"),
            ("card1", "0x10de", "nvidia"),
            ("renderD128", "0x10de", "nvidia"),
            ("card1-DP-1", "0x10de", "nvidia"),
            ("card2", "0x1af4", "virtio"),
        ] {
            let p = d.path().join(card).join("device");
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("vendor"), format!("{vendor}\n")).unwrap();
            std::os::unix::fs::symlink(format!("../../bus/pci/drivers/{driver}"), p.join("driver")).unwrap();
        }
        assert_eq!(
            detect_in(d.path()),
            [
                Card { maker: Maker::Nvidia, driver: Some("nvidia".into()) },
                Card { maker: Maker::Intel, driver: Some("i915".into()) }
            ]
        );
        assert!(detect_in(Path::new("/no/such/place")).is_empty());
    }
    #[test]
    fn a_kernel_driver_is_only_ever_a_link() {
        let at = |system| Here { system, name: String::new(), rhel: false, image_based: false };
        for system in [None, Some(System::El), Some(System::Fedora), Some(System::Debian), Some(System::Arch)] {
            for driver in [None, Some("nouveau".to_string()), Some("nvidia".to_string())] {
                let a = advise(&Card { maker: Maker::Nvidia, driver }, false, &at(system));
                assert!(matches!(a.fix, Fix::Guide(g) if g.starts_with("https://")));
            }
        }
        let intel = Card { maker: Maker::Intel, driver: Some("xe".into()) };
        assert_eq!(advise(&intel, false, &at(Some(System::El))).fix, Fix::IntelDriver);
        assert!(matches!(advise(&intel, false, &at(Some(System::Arch))).fix, Fix::Commands(_)));
    }
}
