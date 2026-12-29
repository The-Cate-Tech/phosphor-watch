// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Where codecs and video drivers come from on each family of Linux, as the
//! commands a person would type. Every line here was run on the real system it
//! names (docs/TESTING.md). Nothing in this file runs anything.

use crate::formats::{Format, Origin};
use crate::gpu::Maker;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    El,
    Fedora,
    Debian,
    Arch,
}

impl System {
    pub const ALL: [System; 4] = [System::El, System::Fedora, System::Debian, System::Arch];

    pub fn label(self) -> &'static str {
        match self {
            System::El => "Rocky and RHEL (RPM)",
            System::Fedora => "Fedora (RPM)",
            System::Debian => "Debian, Ubuntu (DEB)",
            System::Arch => "Arch and Manjaro",
        }
    }
    /// For `--check-codecs --for NAME`.
    pub fn named(s: &str) -> Option<System> {
        Some(match s.to_lowercase().as_str() {
            "rocky" | "rhel" | "alma" | "almalinux" | "el" | "el10" | "rpm" => System::El,
            "fedora" => System::Fedora,
            "debian" | "ubuntu" | "mint" | "deb" => System::Debian,
            "arch" | "manjaro" | "endeavouros" => System::Arch,
            _ => return None,
        })
    }
    pub fn nvidia_guide(self) -> &'static str {
        match self {
            System::El => "https://docs.rockylinux.org/10/desktop/display/installing_nvidia_gpu_drivers/",
            System::Fedora => "https://rpmfusion.org/Howto/NVIDIA",
            System::Debian => "https://wiki.debian.org/NvidiaGraphicsDrivers",
            System::Arch => "https://wiki.archlinux.org/title/NVIDIA",
        }
    }
}

/// This computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Here {
    pub system: Option<System>,
    /// "Rocky Linux 10.3 (Red Quartz)"
    pub name: String,
    /// RHEL itself, which gets EPEL another way than its relatives.
    pub rhel: bool,
    /// Silverblue and the like: dnf doesn't change the running system there.
    pub image_based: bool,
}

pub fn here() -> Here {
    let text = std::fs::read_to_string("/etc/os-release")
        .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
        .unwrap_or_default();
    read(&text, std::path::Path::new("/run/ostree-booted").exists())
}

fn read(os_release: &str, image_based: bool) -> Here {
    let get = |k: &str| {
        os_release
            .lines()
            .find_map(|l| l.trim().strip_prefix(k)?.strip_prefix('='))
            .map(|v| v.trim_matches(['"', '\'']).to_string())
            .unwrap_or_default()
    };
    let (id, like) = (get("ID"), get("ID_LIKE"));
    let is = |names: &[&str]| std::iter::once(id.as_str()).chain(like.split_whitespace()).any(|w| names.contains(&w));
    let major: u32 = get("VERSION_ID").split('.').next().and_then(|v| v.parse().ok()).unwrap_or(0);
    // Rocky says it's like Fedora too, so RHEL's family is asked first.
    let system = if is(&["rhel", "centos"]) {
        (major >= 10).then_some(System::El)
    } else if is(&["fedora"]) {
        Some(System::Fedora)
    } else if is(&["debian", "ubuntu"]) {
        Some(System::Debian)
    } else if is(&["arch", "archlinux"]) {
        Some(System::Arch)
    } else {
        None
    };
    let name = [get("PRETTY_NAME"), get("NAME"), "This computer".into()].into_iter().find(|n| !n.is_empty()).unwrap_or_default();
    Here { system, name, rhel: id == "rhel", image_based }
}

/// The packages that play this format, on this system. Empty: built into Watch.
pub fn packages(system: System, format: &Format) -> &'static [&'static str] {
    use System::*;
    if format.name == "AV1" {
        return &[];
    }
    match (system, format.from) {
        (El | Fedora, Origin::Codecs) => &["gstreamer1-plugin-libav", "ffmpeg-libs"],
        (Debian, Origin::Codecs) => &["gstreamer1.0-libav"],
        (Arch, Origin::Codecs) => &["gst-libav"],
        (sys, Origin::BuiltIn) => match (sys, format.name) {
            (El | Fedora, "AAC") => &["gstreamer1-plugins-bad-free"],
            (El | Fedora, "MPEG-2" | "Dolby Digital") => &["gstreamer1-plugins-ugly-free"],
            (El | Fedora, _) => &["gstreamer1-plugins-good"],
            (Debian, "AAC" | "MPEG-2" | "Dolby Digital") => &["gstreamer1.0-libav"],
            (Debian, _) => &["gstreamer1.0-plugins-good"],
            (Arch, "AAC" | "MPEG-2" | "Dolby Digital") => &["gst-libav"],
            (Arch, _) => &["gst-plugins-good"],
        },
    }
}

fn fusion(system: System, part: &str) -> String {
    let (folder, version) = if system == System::El { ("el", "%rhel") } else { ("fedora", "%fedora") };
    format!("sudo dnf install https://download1.rpmfusion.org/{part}/{folder}/rpmfusion-{part}-release-$(rpm -E {version}).noarch.rpm")
}

fn epel(rhel: bool) -> String {
    if rhel {
        "sudo dnf install https://dl.fedoraproject.org/pub/epel/epel-release-latest-$(rpm -E %rhel).noarch.rpm".into()
    } else {
        "sudo dnf install epel-release".into()
    }
}

/// Sources that have to be added before the packages can be found.
fn setup(system: System, rhel: bool, pkgs: &[&str]) -> Vec<String> {
    if !pkgs.contains(&"ffmpeg-libs") {
        return vec![];
    }
    match system {
        System::El => vec![epel(rhel), fusion(system, "free")],
        System::Fedora => vec![fusion(system, "free")],
        _ => vec![],
    }
}

fn install(system: System, pkgs: &[&str]) -> Vec<String> {
    let all = pkgs.join(" ");
    match system {
        // The full FFmpeg takes the place of the cut-down "-free" one.
        System::El | System::Fedora if pkgs.contains(&"ffmpeg-libs") => vec![format!("sudo dnf install --allowerasing {all}")],
        System::El | System::Fedora => vec![format!("sudo dnf install {all}")],
        System::Debian => vec!["sudo apt update".into(), format!("sudo apt install {all}")],
        // Arch: never refresh the list without also updating (its own rule).
        System::Arch => vec![format!("sudo pacman -Syu --needed {all}")],
    }
}

/// Everything to type, in order, for these formats.
pub fn commands(system: System, rhel: bool, formats: &[&Format]) -> Vec<String> {
    let mut pkgs: Vec<&str> = vec![];
    for p in formats.iter().flat_map(|f| packages(system, f)) {
        if !pkgs.contains(p) {
            pkgs.push(p);
        }
    }
    if pkgs.is_empty() {
        return vec![];
    }
    let mut c = setup(system, rhel, &pkgs);
    c.extend(install(system, &pkgs));
    c
}

/// The video part of a graphics card's driver. Empty: nothing to add, or a guide instead.
pub fn driver(system: System, rhel: bool, maker: Maker) -> Vec<String> {
    use System::*;
    match (maker, system) {
        (Maker::Nvidia, _) | (Maker::Amd, El) => vec![],
        (Maker::Intel, El) => {
            vec![epel(rhel), fusion(El, "free"), fusion(El, "nonfree"), "sudo dnf install intel-media-driver".into()]
        }
        (Maker::Intel, Fedora) => vec![fusion(Fedora, "nonfree"), "sudo dnf install intel-media-driver".into()],
        // --best: say no rather than step back to older graphics packages.
        (Maker::Amd, Fedora) => vec![fusion(Fedora, "free"), "sudo dnf install --best mesa-va-drivers-freeworld".into()],
        (Maker::Intel, Debian) => install(Debian, &["intel-media-va-driver", "gstreamer1.0-plugins-bad"]),
        (Maker::Amd, Debian) => install(Debian, &["mesa-va-drivers", "gstreamer1.0-plugins-bad"]),
        (Maker::Intel, Arch) => install(Arch, &["intel-media-driver", "gst-plugin-va"]),
        (Maker::Amd, Arch) => install(Arch, &["mesa", "gst-plugin-va"]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::FORMATS;

    #[test]
    fn knows_the_system() {
        let s = |t: &str| read(t, false).system;
        let rocky = read("NAME=\"Rocky Linux\"\nID=\"rocky\"\nID_LIKE=\"rhel centos fedora\"\nVERSION_ID=\"10.3\"\nPRETTY_NAME=\"Rocky Linux 10.3 (Red Quartz)\"\n", false);
        assert_eq!((rocky.system, rocky.name.as_str(), rocky.rhel), (Some(System::El), "Rocky Linux 10.3 (Red Quartz)", false));
        assert!(read("ID=\"rhel\"\nVERSION_ID=\"10.1\"\nID_LIKE=\"fedora\"", false).rhel);
        assert_eq!(s("ID=\"centos\"\nVERSION_ID=\"10\"\nID_LIKE=\"rhel fedora\""), Some(System::El));
        // Rocky 9 has other package names; no guessing.
        assert_eq!(s("ID=rocky\nID_LIKE=\"rhel centos fedora\"\nVERSION_ID=9.6"), None);
        assert_eq!(s("ID=fedora\nVERSION_ID=45"), Some(System::Fedora));
        assert_eq!(s("ID=debian\nVERSION_ID=\"13\""), Some(System::Debian));
        assert_eq!(s("ID=linuxmint\nID_LIKE=\"ubuntu debian\""), Some(System::Debian));
        assert_eq!(s("ID=arch"), Some(System::Arch));
        assert_eq!(s("ID=manjaro\nID_LIKE=arch"), Some(System::Arch));
        assert_eq!(s("ID=opensuse-leap\nID_LIKE=\"suse opensuse\""), None);
        assert_eq!(read("", false).name, "This computer");
    }

    #[test]
    fn every_format_has_a_command_everywhere() {
        for s in System::ALL {
            for f in FORMATS {
                let c = commands(s, false, &[f]);
                assert_eq!(c.is_empty(), f.name == "AV1", "{s:?} {}", f.name);
                assert!(
                    c.iter().all(|l| l.starts_with("sudo ") && !l.contains(" -y")),
                    "a person types these and answers for themselves"
                );
            }
            let all: Vec<_> = FORMATS.iter().collect();
            let c = commands(s, false, &all);
            for p in FORMATS.iter().flat_map(|f| packages(s, f)) {
                assert_eq!(c.iter().filter(|l| l.split(' ').any(|w| w == *p)).count(), 1, "{s:?} {p}");
            }
        }
    }

    #[test]
    fn kernel_drivers_stay_a_guide() {
        for s in System::ALL {
            assert!(driver(s, false, Maker::Nvidia).is_empty() && s.nvidia_guide().starts_with("https://"));
        }
    }
}
