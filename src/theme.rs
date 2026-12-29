// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Phosphor Modern, the suite's one look, token for token from Phosphor Mic.

use gtk::gdk;

/// Phosphor MODERN tokens (phosphor/ui/theme.py, `_MODERN`), carried over
/// from Phosphor Mic unchanged so the suite matches.
pub mod modern {
    pub const DEFAULT_BG: &str = "#111318"; // window
    pub const DEFAULT_FG: &str = "#e3e6ec";
    pub const PANEL_BG: &str = "#0d0f13"; // header bar
    pub const PANEL_FACE: &str = "#171a21"; // cards / rows
    pub const PANEL_EDGE: &str = "#262b35";
    pub const LABEL: &str = "#c4c9d4";
    pub const DIM: &str = "#737b8a";
    pub const ACCENT: &str = "#8ab4ff";
    pub const SELECT_BG: &str = "#24314a";
    pub const BTN: &str = "#1b1f27";
    pub const INPUT_BG: &str = "#14171d";
    pub const STATUS_BG: &str = "#0b0d10";
    pub const GREEN: &str = "#4ade80";
    pub const AMBER: &str = "#f2b25c";
    pub const RED: &str = "#f26b6b";
    pub const FONT: &str = r#""Inter", "Noto Sans", "Cantarell", "DejaVu Sans", sans-serif"#;
}

/// Phosphor Modern as libadwaita colors. libadwaita 1.6+ reads CSS
/// variables; 1.5 reads `@define-color`. Each version gets only the syntax it
/// understands, so neither logs parse warnings.
fn modern_css() -> String {
    use modern::*;
    let pairs: [(&str, &str); 26] = [
        ("window_bg_color", DEFAULT_BG),
        ("window_fg_color", DEFAULT_FG),
        ("view_bg_color", DEFAULT_BG),
        ("view_fg_color", DEFAULT_FG),
        ("headerbar_bg_color", PANEL_BG),
        ("headerbar_fg_color", DEFAULT_FG),
        ("headerbar_border_color", PANEL_EDGE),
        ("headerbar_backdrop_color", PANEL_BG),
        ("headerbar_shade_color", "rgba(0,0,0,0.6)"),
        ("card_bg_color", PANEL_FACE),
        ("card_fg_color", DEFAULT_FG),
        ("card_shade_color", "rgba(0,0,0,0.5)"),
        ("popover_bg_color", PANEL_FACE),
        ("popover_fg_color", DEFAULT_FG),
        ("dialog_bg_color", PANEL_FACE),
        ("dialog_fg_color", DEFAULT_FG),
        ("accent_bg_color", SELECT_BG),
        ("accent_fg_color", "#ffffff"),
        ("accent_color", ACCENT),
        ("success_color", GREEN),
        ("success_bg_color", "#1f6b3d"),
        ("warning_color", AMBER),
        ("warning_bg_color", "#7a5520"),
        ("error_color", RED),
        ("destructive_bg_color", "#a63a3a"),
        ("borders", PANEL_EDGE),
    ];
    let new_syntax = adw::major_version() > 1 || adw::minor_version() >= 6;
    let mut css = String::new();
    if new_syntax {
        css.push_str(":root {\n");
        for (k, v) in pairs {
            css.push_str(&format!("  --{}: {v};\n", k.replace('_', "-")));
        }
        css.push_str("}\n");
    } else {
        for (k, v) in pairs {
            css.push_str(&format!("@define-color {k} {v};\n"));
        }
    }
    css.push_str(&format!(
        r#"
window, .background {{ font-family: {FONT}; }}
.dim-label, row .subtitle, preferencesgroup .description {{ color: {DIM}; opacity: 1; }}
row .title {{ color: {LABEL}; }}
headerbar {{ box-shadow: inset 0 -1px {PANEL_EDGE}; }}
.boxed-list, list.boxed-list {{ box-shadow: 0 0 0 1px {PANEL_EDGE}; }}
banner > revealer > widget {{ background-color: {STATUS_BG}; }}
button.flat:hover, menubutton > button:hover {{ background-color: {BTN}; }}
dropdown > button, entry {{ background-color: {INPUT_BG}; }}
scale trough {{ background-color: {PANEL_EDGE}; }}
scale highlight {{ background-color: {ACCENT}; }}
levelbar trough {{ background-color: {STATUS_BG}; }}
"#
    ));
    css
}

const WATCH_CSS: &str = r#"
.watch-screen { background-color: #000000; }
.watch-bar { background-color: #0d0f13; border-top: 1px solid #262b35; padding: 4px 10px 8px 10px; }
.watch-bar scale.seek { padding: 8px 6px; }
.watch-bar scale.seek highlight { background-color: #4ade80; }
.watch-time { font-feature-settings: "tnum"; font-size: 0.9em; color: #c4c9d4; }
.watch-words { color: #ffffff; font-weight: bold; text-shadow: 0 0 3px #000, 1px 1px 2px #000, -1px -1px 2px #000, 1px -1px 2px #000, -1px 1px 2px #000; }
.watch-ok { color: #4ade80; }
.watch-miss { color: #f2b25c; }
.watch-commands { font-family: monospace; padding: 10px 12px; }
.watch-drop { box-shadow: inset 0 0 0 2px #4ade80; }
"#;

pub fn install() {
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
    let Some(display) = gdk::Display::default() else {
        return;
    };
    for (n, css) in [modern_css(), WATCH_CSS.to_string()].iter().enumerate() {
        let p = gtk::CssProvider::new();
        p.load_from_string(css);
        gtk::style_context_add_provider_for_display(&display, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + n as u32);
    }
}
