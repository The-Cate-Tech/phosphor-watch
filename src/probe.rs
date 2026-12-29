// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! The command line checks. They use the same engine as the window.

use crate::formats::{self, How};
use crate::player::{Event, Player};
use crate::sources::{self, System};
use crate::{gpu, install};
use gst::prelude::*;
use gtk::glib;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// `--check-codecs`, and `--for SYSTEM` after it.
pub fn report(more: &[String]) -> bool {
    let here = sources::here();
    let other = match more {
        [] => None,
        [f, name] if f == "--for" => match System::named(name) {
            Some(s) => Some(s),
            None => {
                eprintln!("phosphor-watch: {name:?} isn't one of rocky, fedora, debian, arch");
                return false;
            }
        },
        _ => {
            eprintln!("phosphor-watch: only --for rocky|fedora|debian|arch can follow --check-codecs");
            return false;
        }
    };
    let all = formats::check();
    println!("Phosphor Watch {} on {}, {}", crate::VERSION, here.name, gst::version_string());
    for (f, h) in &all {
        let m = match h {
            How::Works => "plays    ",
            How::CardOnly => "card only",
            How::Missing => "MISSING  ",
        };
        println!("  {m} {:<24} {}", f.name, f.used_by);
    }
    for c in gpu::detect() {
        let a = gpu::advise(&c, gpu::decodes(c.maker), &here);
        println!("\n{}\n  {}", a.title, a.text);
        match a.fix {
            gpu::Fix::Commands(c) => install::fit(c).iter().for_each(|l| println!("    {l}")),
            gpu::Fix::Guide(g) => println!("    {g}"),
            _ => {}
        }
    }
    let Some(system) = other.or(here.system) else {
        println!(
            "\nWatch doesn't know this system. Pick the one it's most like: --check-codecs --for rocky, fedora, debian or arch"
        );
        return true;
    };
    let lacking: Vec<_> = all.iter().filter(|(_, h)| *h != How::Works).map(|(f, _)| *f).collect();
    let which = if other.is_some() && lacking.is_empty() { all.iter().map(|(f, _)| *f).collect() } else { lacking };
    if which.is_empty() {
        println!("\nNothing is missing.");
        return true;
    }
    println!("\nCommands for {}:", system.label());
    let list = |f: &[&formats::Format]| {
        let c = sources::commands(system, here.rhel, f);
        if here.system == Some(system) {
            install::fit(c)
        } else {
            c
        }
    };
    // One package often covers many formats; say it once.
    let mut groups: Vec<(Vec<&str>, Vec<String>)> = vec![];
    for f in &which {
        let c = list(&[f]);
        match groups.iter_mut().find(|(_, cmds)| *cmds == c) {
            _ if c.is_empty() => {}
            Some((names, _)) => names.push(f.name),
            None => groups.push((vec![f.name], c)),
        }
    }
    if groups.len() > 1 {
        groups.push((vec!["All of them at once"], list(&which)));
    }
    for (names, cmds) in groups {
        println!("\n  {}", names.join(", "));
        cmds.iter().for_each(|c| println!("    {c}"));
    }
    true
}

/// Plays the start of each file, jumps to the middle, and says what decoded it.
pub fn files(list: Vec<PathBuf>) -> bool {
    let mut good = true;
    for f in list {
        let r = one(&f);
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        match r {
            Ok(s) => println!("ok    {name}: {s}"),
            Err(e) => {
                good = false;
                println!("FAIL  {name}: {e}");
            }
        }
    }
    good
}

fn sink() -> Result<gst::Element, String> {
    gst::ElementFactory::make("fakesink").property("sync", true).build().map_err(|e| e.to_string())
}

fn one(f: &std::path::Path) -> Result<String, String> {
    let p = Player::new(Some(&sink()?), Some(&sink()?))?;
    let main = glib::MainLoop::new(None, false);
    let result: Rc<RefCell<Result<(), String>>> = Rc::new(RefCell::new(Err("nothing happened for 20 seconds".into())));
    let (m, r) = (main.clone(), result.clone());
    p.listen(move |e| match e {
        Event::Missing(w) => {
            *r.borrow_mut() = Err(format!("needs {}", w.iter().map(|n| n.name.as_str()).collect::<Vec<_>>().join(", ")));
            m.quit();
        }
        Event::Error(e) => {
            *r.borrow_mut() = Err(e);
            m.quit();
        }
        Event::End => {
            *r.borrow_mut() = Ok(());
            m.quit();
        }
        _ => {}
    });
    p.open(f, None, true)?;
    // Half a second in, jump to the middle, then two more pictures' worth.
    let (w, m, r) = (Rc::downgrade(&p), main.clone(), result.clone());
    let mut jumped = 0;
    let t = glib::timeout_add_local(Duration::from_millis(100), move || {
        let Some(p) = w.upgrade() else { return glib::ControlFlow::Break };
        if p.is_ready() {
            jumped += 1;
            let half = p.length().unwrap_or(gst::ClockTime::ZERO) / 2;
            if jumped == 5 {
                p.seek(half);
            }
            if jumped > 7 && p.position() > half {
                *r.borrow_mut() = Ok(());
                m.quit();
                return glib::ControlFlow::Continue;
            }
        }
        glib::ControlFlow::Continue
    });
    let m = main.clone();
    let limit = glib::timeout_add_local(Duration::from_secs(20), move || {
        m.quit();
        glib::ControlFlow::Continue
    });
    main.run();
    t.remove();
    limit.remove();
    let mut out = result.borrow().clone();
    if let Err(e) = &mut out {
        if e.starts_with("nothing") {
            let (_, now, next) = p.pipe.state(gst::ClockTime::ZERO);
            e.push_str(&format!(
                " (started: {}, at {:?}, {now:?}, going to {next:?}, {:?})",
                p.is_ready(),
                p.pipe.query_position::<gst::ClockTime>(),
                p.decoders()
            ));
        }
    }
    out.map(|_| p.decoders().join(", "))
}

pub fn selftest() -> bool {
    let mut good = true;
    let mut say = |ok: bool, what: &str| {
        println!("{} {what}", if ok { "ok  " } else { "FAIL" });
        good &= ok;
    };
    for e in [
        "playbin3",
        "gtk4paintablesink",
        "dav1ddec",
        "matroskademux",
        "qtdemux",
        "h264parse",
        "h265parse",
        "vp9dec",
        "mpg123audiodec",
        "subtitleoverlay",
        "scaletempo",
        "autoaudiosink",
    ] {
        say(gst::ElementFactory::find(e).is_some(), e);
    }
    say(gst::Element::make_from_uri(gst::URIType::Src, "https://127.0.0.1/", None).is_err(), "can't go online");
    let bad = formats::check()
        .into_iter()
        .filter(|(f, h)| f.from == formats::Origin::BuiltIn && *h == How::Missing)
        .map(|(f, _)| f.name)
        .collect::<Vec<_>>();
    say(bad.is_empty(), &format!("everyday formats {}", bad.join(", ")));
    if sources::here().system == Some(System::El) {
        say(install::commands("codecs").is_ok(), "install helper");
    }
    good
}
