// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! MPRIS: media keys, headset buttons and the desktop's own play controls.
//! Local to this login session; nothing leaves the computer.

use gtk::gio;
use gtk::glib::{self, prelude::*, Variant};
use std::rc::Rc;

const XML: &str = r#"<node>
<interface name="org.mpris.MediaPlayer2">
 <method name="Raise"/><method name="Quit"/>
 <property name="CanQuit" type="b" access="read"/><property name="CanRaise" type="b" access="read"/>
 <property name="HasTrackList" type="b" access="read"/><property name="Identity" type="s" access="read"/>
 <property name="DesktopEntry" type="s" access="read"/>
 <property name="SupportedUriSchemes" type="as" access="read"/><property name="SupportedMimeTypes" type="as" access="read"/>
</interface>
<interface name="org.mpris.MediaPlayer2.Player">
 <method name="Next"/><method name="Previous"/><method name="Pause"/><method name="PlayPause"/><method name="Stop"/><method name="Play"/>
 <method name="Seek"><arg type="x" direction="in"/></method>
 <method name="SetPosition"><arg type="o" direction="in"/><arg type="x" direction="in"/></method>
 <method name="OpenUri"><arg type="s" direction="in"/></method>
 <signal name="Seeked"><arg type="x"/></signal>
 <property name="PlaybackStatus" type="s" access="read"/><property name="Rate" type="d" access="read"/>
 <property name="Metadata" type="a{sv}" access="read"/><property name="Volume" type="d" access="read"/>
 <property name="Position" type="x" access="read"/><property name="MinimumRate" type="d" access="read"/>
 <property name="MaximumRate" type="d" access="read"/><property name="CanGoNext" type="b" access="read"/>
 <property name="CanGoPrevious" type="b" access="read"/><property name="CanPlay" type="b" access="read"/>
 <property name="CanPause" type="b" access="read"/><property name="CanSeek" type="b" access="read"/>
 <property name="CanControl" type="b" access="read"/>
</interface></node>"#;
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    pub playing: bool,
    pub loaded: bool,
    pub title: String,
    pub position_us: i64,
    pub length_us: i64,
    pub rate: f64,
    pub volume: f64,
    pub next: bool,
    pub previous: bool,
}

pub enum Ask {
    Raise,
    Quit,
    Next,
    Previous,
    Play,
    Pause,
    Toggle,
    /// Microseconds from here.
    Skip(i64),
    To(i64),
}

fn value(now: &Now, name: &str) -> Variant {
    match name {
        "CanQuit" | "CanRaise" | "CanControl" => true.to_variant(),
        "HasTrackList" => false.to_variant(),
        "Identity" => "Phosphor Watch".to_variant(),
        "DesktopEntry" => crate::APP_ID.to_variant(),
        "SupportedUriSchemes" => vec!["file"].to_variant(),
        "SupportedMimeTypes" => Vec::<String>::new().to_variant(),
        "PlaybackStatus" => (if !now.loaded {
            "Stopped"
        } else if now.playing {
            "Playing"
        } else {
            "Paused"
        })
        .to_variant(),
        "Rate" => now.rate.to_variant(),
        "MinimumRate" => 0.25f64.to_variant(),
        "MaximumRate" => 3f64.to_variant(),
        "Volume" => now.volume.to_variant(),
        "Position" => now.position_us.to_variant(),
        "CanGoNext" => now.next.to_variant(),
        "CanGoPrevious" => now.previous.to_variant(),
        "CanPlay" | "CanPause" | "CanSeek" => now.loaded.to_variant(),
        _ => {
            let d = glib::VariantDict::new(None);
            if now.loaded {
                if let Ok(p) = glib::variant::ObjectPath::try_from("/io/github/the_cate_tech/PhosphorWatch/now") {
                    d.insert_value("mpris:trackid", &p.to_variant());
                }
                d.insert_value("mpris:length", &now.length_us.to_variant());
                d.insert_value("xesam:title", &now.title.to_variant());
            }
            d.end()
        }
    }
}

pub fn start(now: impl Fn() -> Now + 'static, ask: impl Fn(Ask) + 'static) {
    let now = Rc::new(now);
    let ask = Rc::new(ask);
    let Ok(info) = gio::DBusNodeInfo::for_xml(XML) else { return };
    gio::bus_own_name(
        gio::BusType::Session,
        "org.mpris.MediaPlayer2.phosphor_watch",
        gio::BusNameOwnerFlags::NONE,
        move |bus, _| {
            for i in info.interfaces() {
                let (now, ask) = (now.clone(), ask.clone());
                let r = bus
                    .register_object(PATH, i)
                    .method_call(move |_, _, _, _, method, args, reply| {
                        let us = |n: usize| args.try_child_value(n).and_then(|v| v.get::<i64>()).unwrap_or(0);
                        match method {
                            "Raise" => ask(Ask::Raise),
                            "Quit" => ask(Ask::Quit),
                            "Next" => ask(Ask::Next),
                            "Previous" => ask(Ask::Previous),
                            "Play" => ask(Ask::Play),
                            "Pause" | "Stop" => ask(Ask::Pause),
                            "PlayPause" => ask(Ask::Toggle),
                            "Seek" => ask(Ask::Skip(us(0))),
                            "SetPosition" => ask(Ask::To(us(1))),
                            // OpenUri: other programs don't get to choose what plays.
                            _ => {}
                        }
                        reply.return_value(None);
                    })
                    .property(move |_, _, _, _, name| value(&now(), name))
                    .build();
                if let Err(e) = r {
                    eprintln!("phosphor-watch: media keys unavailable: {e}");
                }
            }
        },
        |_, _| {},
        |_, _| {},
    );
}

/// Tell the desktop that something it shows has changed.
pub fn changed(bus: Option<gio::DBusConnection>, now: &Now) {
    let Some(bus) = bus else { return };
    let d = glib::VariantDict::new(None);
    for n in ["PlaybackStatus", "Metadata", "Rate", "Volume", "CanGoNext", "CanGoPrevious", "CanPlay", "CanPause", "CanSeek"] {
        d.insert_value(n, &value(now, n));
    }
    let body = (PLAYER, d.end(), Vec::<String>::new());
    let body = Variant::tuple_from_iter([body.0.to_variant(), body.1, body.2.to_variant()]);
    let _ = bus.emit_signal(None, PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged", Some(&body));
}
