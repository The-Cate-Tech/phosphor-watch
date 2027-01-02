// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Phosphor Watch: a simple video and music player.

mod codec_window;
mod files;
mod formats;
mod gpu;
mod install;
mod mpris;
mod player;
mod probe;
mod registry;
mod settings;
mod sources;
mod subs;
mod theme;
mod ui;
mod update_check;

use adw::prelude::*;
use gtk::{gio, glib};
use std::cell::RefCell;
use std::os::unix::process::CommandExt;
use std::rc::Rc;

pub const APP_ID: &str = "io.github.the_cate_tech.PhosphorWatch";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const HELP: &str = "\
Phosphor Watch: plays videos and music

  phosphor-watch [FILE or FOLDER]...   open the player
  phosphor-watch --check-codecs        list what this computer can play, and
                                       the commands for what's missing
      --for rocky|fedora|debian|arch   the commands for another system
  phosphor-watch --probe FILE...       try files without a window
  phosphor-watch --selftest            check the installation
  phosphor-watch --version";

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    match args.first().map(String::as_str) {
        Some("--version") => {
            println!("phosphor-watch {VERSION}");
            return glib::ExitCode::SUCCESS;
        }
        Some("--help" | "-h") => {
            println!("{HELP}");
            return glib::ExitCode::SUCCESS;
        }
        _ => {}
    }
    registry::use_own();
    let at = std::env::var("PHOSPHOR_WATCH_AT").ok().and_then(|s| s.parse().ok());
    std::env::remove_var("PHOSPHOR_WATCH_AT");
    glib::set_application_name("Phosphor Watch");
    glib::set_prgname(Some(APP_ID));
    if let Err(e) = gst::init()
        .and_then(|_| gstgtk4::plugin_register_static().map_err(|e| glib::Error::new(gst::CoreError::Failed, &e.to_string())))
        .and_then(|_| gstdav1d::plugin_register_static().map_err(|e| glib::Error::new(gst::CoreError::Failed, &e.to_string())))
    {
        eprintln!("phosphor-watch: GStreamer didn't start: {e}");
        return glib::ExitCode::FAILURE;
    }
    formats::stay_offline();

    let ok = match args.first().map(String::as_str) {
        Some("--check-codecs") => Some(probe::report(&args[1..])),
        Some("--probe") => Some(probe::files(std::env::args_os().skip(2).map(Into::into).collect())),
        Some("--selftest") => Some(probe::selftest()),
        _ => None,
    };
    if let Some(ok) = ok {
        return if ok { glib::ExitCode::SUCCESS } else { glib::ExitCode::FAILURE };
    }

    let app = adw::Application::builder().application_id(APP_ID).flags(gio::ApplicationFlags::HANDLES_OPEN).build();
    let restart = Rc::new(ui::Restart::default());
    let window: Rc<RefCell<Option<Rc<ui::App>>>> = Rc::default();

    let get = {
        let (window, restart) = (window.clone(), restart.clone());
        move |app: &adw::Application| -> Option<Rc<ui::App>> {
            if window.borrow().is_none() {
                match ui::App::new(app, restart.clone(), at) {
                    Ok(w) => *window.borrow_mut() = Some(w),
                    Err(e) => {
                        eprintln!("phosphor-watch: {e}");
                        return None;
                    }
                }
            }
            window.borrow().clone()
        }
    };
    let open = get.clone();
    app.connect_open(move |app, files, _| {
        if let Some(w) = open(app) {
            w.present();
            w.open(files);
        }
    });
    let seen = window.clone();
    app.connect_activate(move |app| {
        let first = seen.borrow().is_none();
        if let Some(w) = get(app) {
            w.present();
            if first {
                w.first_look();
            }
        }
    });
    let code = app.run();
    window.borrow_mut().take();

    // New codecs load only in a fresh process: become one, at the same spot.
    if let Some((file, at)) = restart.0.borrow_mut().take() {
        let mut c = std::process::Command::new("/proc/self/exe");
        c.arg0("phosphor-watch");
        if let Some(f) = file {
            c.arg(f);
            if let Some(at) = at {
                c.env("PHOSPHOR_WATCH_AT", at.to_string());
            }
        }
        eprintln!("phosphor-watch: couldn't start again: {}", c.exec());
    }
    code
}
