// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! "Codecs and drivers": what plays here, what doesn't, the exact commands for
//! each missing codec on your system, and on Rocky one button that runs them
//! after showing them.

use crate::formats::{self, Format, How};
use crate::player::Need;
use crate::sources::{self, Here, System};
use crate::{gpu, install};
use adw::prelude::*;
use gtk::glib::{self, clone};
use std::cell::RefCell;
use std::rc::Rc;

const NOTICE: &str = "These formats are covered by patents in some countries, which is why Rocky and Red Hat leave them out. \
The free decoders come from EPEL and RPM Fusion, two well-known community repositories that stay switched on afterwards \
so the codecs get updates. Whether to use them where you live is your decision.";

/// What the window can ask of the player.
#[derive(Clone)]
pub struct Hooks {
    /// Start Watch again where it was, which loads the new codecs.
    pub restart: Rc<dyn Fn()>,
    /// The install ended and this window is closed: say so in the player.
    pub installed: Rc<dyn Fn()>,
    pub popup: bool,
    pub set_popup: Rc<dyn Fn(bool)>,
}

fn row(title: &str, sub: &str) -> adw::ActionRow {
    let r = adw::ActionRow::builder().title(glib::markup_escape_text(title)).build();
    r.set_subtitle(&glib::markup_escape_text(sub));
    r.set_title_lines(3);
    r.set_subtitle_lines(0);
    r
}

fn mark(state: How) -> gtk::Label {
    let (text, class) = match state {
        How::Works => ("Plays", "watch-ok"),
        How::CardOnly => ("Graphics card only", "watch-miss"),
        How::Missing => ("Missing", "watch-miss"),
    };
    let l = gtk::Label::new(Some(text));
    l.add_css_class(class);
    l
}

fn command_box(cmds: &[String]) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 8);
    b.add_css_class("watch-commands");
    for c in cmds {
        let l = gtk::Label::builder()
            .label(c)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .xalign(0.0)
            .selectable(true)
            .focusable(false)
            .build();
        b.append(&l);
    }
    b
}

/// A row that opens to its commands, with a button that copies them.
fn command_row(title: &str, sub: &str, cmds: &[String], open: bool) -> adw::ExpanderRow {
    let r = adw::ExpanderRow::builder().title(glib::markup_escape_text(title)).subtitle(glib::markup_escape_text(sub)).build();
    r.set_subtitle_lines(0);
    let copy = gtk::Button::builder()
        .icon_name("edit-copy-symbolic")
        .tooltip_text("Copy the commands")
        .valign(gtk::Align::Center)
        .build();
    copy.update_property(&[gtk::accessible::Property::Label(&format!("Copy the commands for {title}"))]);
    copy.add_css_class("flat");
    // Joined, so that one that fails stops the rest, and no terminal takes the
    // second line for the answer to the first one's question.
    let text = cmds.join(" && \\\n");
    copy.connect_clicked(move |b| {
        b.clipboard().set_text(&text);
        b.set_icon_name("object-select-symbolic");
        b.set_tooltip_text(Some("Copied"));
        glib::timeout_add_local_once(
            std::time::Duration::from_secs(2),
            clone!(
                #[weak]
                b,
                move || {
                    b.set_icon_name("edit-copy-symbolic");
                    b.set_tooltip_text(Some("Copy the commands"));
                }
            ),
        );
    });
    r.add_suffix(&copy);
    r.add_row(&command_box(cmds));
    r.set_expanded(open);
    r
}

/// The part with the system picker and a command line for each codec.
fn commands_group(here: &Here, needed: &[Need], all: &[(&'static Format, How)]) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::builder()
        .title("Commands")
        .description("Copy, paste into a terminal and answer its questions. Then start Watch again.")
        .build();
    let names: Vec<&str> = System::ALL.iter().map(|s| s.label()).collect();
    let pick = adw::ComboRow::builder().title("Your system").model(&gtk::StringList::new(&names)).build();
    pick.set_subtitle(&glib::markup_escape_text(&match here.system {
        Some(_) => format!("Detected: {}", here.name),
        None => format!("Watch doesn't know {}. Pick the one it's most like.", here.name),
    }));
    pick.set_selected(here.system.and_then(|s| System::ALL.iter().position(|x| *x == s)).unwrap_or(0) as u32);
    g.add(&pick);

    // What this file wants comes first, then the rest that's missing. With
    // nothing missing, everything is listed: the picker may be for a friend's PC.
    let wanted: Vec<&'static Format> = needed.iter().filter_map(|n| formats::find(&n.caps)).collect();
    let mut list: Vec<&'static Format> = vec![];
    for f in wanted.iter().copied().chain(all.iter().filter(|(_, h)| *h != How::Works).map(|(f, _)| *f)) {
        if !list.iter().any(|x| x.name == f.name) {
            list.push(f);
        }
    }
    let nothing_missing = list.is_empty();
    let shown: Rc<RefCell<Vec<gtk::Widget>>> = Rc::default();
    let here = here.clone();
    let every: Vec<&'static Format> = all.iter().map(|(f, _)| *f).collect();
    let fill = clone!(
        #[weak]
        g,
        move |i: u32| {
            for w in shown.borrow_mut().drain(..) {
                g.remove(&w);
            }
            let system = System::ALL[(i as usize).min(System::ALL.len() - 1)];
            let mine = here.system == Some(system);
            let put = |w: gtk::Widget| {
                g.add(&w);
                shown.borrow_mut().push(w);
            };
            let list = if nothing_missing { &every } else { &list };
            if !mine && here.system.is_some() {
                put(row("For another computer", &format!("This one runs {}.", here.name)).upcast());
            } else if mine && here.image_based {
                put(row("This system is read-only", "On Silverblue and its relatives these commands don't change the running system. Use rpm-ostree with the same package names.").upcast());
            }
            let trim = |c: Vec<String>| if mine { install::fit(c) } else { c };
            let title = if nothing_missing { "Every codec" } else { "All of them at once" };
            let sub = if nothing_missing {
                "Nothing is missing here. These are for reference."
            } else {
                "The easiest way. One set of packages covers most formats."
            };
            put(command_row(title, sub, &trim(sources::commands(system, here.rhel, list)), !nothing_missing).upcast());
            for f in list {
                let c = trim(sources::commands(system, here.rhel, &[f]));
                if !c.is_empty() {
                    let this_file = wanted.iter().any(|w| w.name == f.name);
                    put(command_row(f.name, if this_file { "This file needs it" } else { f.used_by }, &c, false).upcast());
                }
            }
        }
    );
    fill(pick.selected());
    pick.connect_selected_notify(move |p| fill(p.selected()));
    g
}

/// `needed`: decoders the file that was just opened asked for.
pub fn show(parent: &impl IsA<gtk::Widget>, needed: &[Need], hooks: Hooks) -> adw::Dialog {
    let here = sources::here();
    let all = formats::check();
    let wanted = formats::codecs_wanted(&all);
    let names = needed.iter().map(|n| n.name.as_str()).collect::<Vec<_>>().join(", ");
    let page = adw::PreferencesPage::new();

    let top = adw::PreferencesGroup::new();
    let missing = all.iter().filter(|(_, h)| *h == How::Missing).count();
    let status = row(
        &if !needed.is_empty() {
            "This file needs something that isn't installed".to_string()
        } else {
            match (missing, wanted) {
                (0, false) => "Everything is here".into(),
                (0, true) => "Everything plays, some of it only on the graphics card".into(),
                (1, _) => "1 kind of file can't play yet".into(),
                (n, _) => format!("{n} kinds of file can't play yet"),
            }
        },
        &if !needed.is_empty() {
            names.clone()
        } else if wanted {
            "One install covers all of them.".into()
        } else {
            "Nothing to install.".into()
        },
    );
    top.add(&status);
    // The button only where it was tested; everywhere else, the commands below.
    if wanted && here.system == Some(System::El) && !here.image_based {
        match install::commands("codecs") {
            Ok(cmds) => add_job(&top, &status, "codecs", "Install the codecs…", NOTICE, cmds, hooks.clone()),
            Err(why) => top.add(&row("The install button isn't available", &why)),
        }
    } else if !wanted && !needed.is_empty() {
        let known = needed.iter().any(|n| formats::find(&n.caps).is_some());
        status.set_subtitle(&glib::markup_escape_text(&if known {
            format!("{names}. A codec for it is installed, but it can't handle this kind.")
        } else {
            format!("{names}. The usual codecs are already installed, and they don't cover this one.")
        }));
    }
    page.add(&top);
    page.add(&commands_group(&here, needed, &all));

    let cards = adw::PreferencesGroup::builder().title("Graphics card").build();
    let found = gpu::detect();
    if found.is_empty() {
        cards.add(&row("No graphics card found", "The processor plays video, which works on most computers."));
    }
    for c in &found {
        let a = gpu::advise(c, gpu::decodes(c.maker), &here);
        let r = row(&a.title, a.text);
        let l = gtk::Label::new(Some(if a.ok { "OK" } else { "Missing" }));
        l.add_css_class(if a.ok { "watch-ok" } else { "watch-miss" });
        r.add_suffix(&l);
        cards.add(&r);
        match a.fix {
            gpu::Fix::Guide(url) => {
                let b = gtk::Button::builder().label("Open the guide").valign(gtk::Align::Center).build();
                b.connect_clicked(move |b| {
                    let win = b.root().and_downcast::<gtk::Window>();
                    gtk::UriLauncher::new(url).launch(win.as_ref(), gtk::gio::Cancellable::NONE, |_| {});
                });
                r.add_suffix(&b);
            }
            gpu::Fix::IntelDriver => match install::commands("intel") {
                Ok(cmds) => add_job(
                    &cards,
                    &r,
                    "intel",
                    "Install Intel's video driver…",
                    "It comes from RPM Fusion's nonfree repository, because parts of it are Intel's own and not free software. The repository stays switched on afterwards for updates.",
                    cmds,
                    hooks.clone(),
                ),
                Err(why) => cards.add(&row("The install button isn't available", &why)),
            },
            gpu::Fix::Commands(cmds) => cards.add(&command_row("Commands", "For this card's video part", &install::fit(cmds), true)),
            gpu::Fix::None => {}
        }
    }
    page.add(&cards);

    let list = adw::PreferencesGroup::builder().title("What plays on this computer").build();
    let mut sorted: Vec<_> = all.iter().collect();
    sorted.sort_by_key(|(_, h)| *h == How::Works);
    for (f, h) in sorted {
        let r = row(f.name, f.used_by);
        r.add_suffix(&mark(*h));
        list.add(&r);
    }
    page.add(&list);

    let g = adw::PreferencesGroup::new();
    let s = adw::SwitchRow::builder()
        .title("Open this at every start while codecs are missing")
        .subtitle("A file that needs one always opens it")
        .active(hooks.popup)
        .build();
    let set = hooks.set_popup.clone();
    s.connect_active_notify(move |s| set(s.is_active()));
    g.add(&s);
    page.add(&g);

    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&page));
    let d = adw::Dialog::builder().title("Codecs and drivers").content_width(620).content_height(700).child(&view).build();
    d.present(Some(parent));
    d
}

fn add_job(
    group: &adw::PreferencesGroup,
    status: &adw::ActionRow,
    job: &'static str,
    label: &str,
    notice: &'static str,
    cmds: Vec<String>,
    hooks: Hooks,
) {
    let button = gtk::Button::builder().label(label).valign(gtk::Align::Center).build();
    button.add_css_class("suggested-action");
    status.add_suffix(&button);
    if install::busy() {
        button.set_sensitive(false);
        button.set_label("Installing…");
        return;
    }

    let log =
        gtk::TextView::builder().editable(false).monospace(true).cursor_visible(false).wrap_mode(gtk::WrapMode::WordChar).build();
    log.set_margin_start(10);
    log.set_margin_end(10);
    let scroll = gtk::ScrolledWindow::builder().child(&log).min_content_height(180).build();
    let output = adw::ExpanderRow::builder().title("Progress").visible(false).build();
    output.add_row(&scroll);
    group.add(&output);

    button.connect_clicked(clone!(
        #[weak]
        status,
        #[weak]
        output,
        #[weak]
        log,
        #[weak]
        scroll,
        move |button| {
            let ask = adw::AlertDialog::new(Some("Install these?"), Some(notice));
            ask.set_extra_child(Some(&command_box(&cmds)));
            ask.add_responses(&[("no", "Cancel"), ("yes", "Install")]);
            ask.set_response_appearance("yes", adw::ResponseAppearance::Suggested);
            ask.set_default_response(Some("yes"));
            ask.set_close_response("no");
            ask.choose(
                Some(button),
                gtk::gio::Cancellable::NONE,
                clone!(
                    #[weak]
                    button,
                    #[strong]
                    hooks,
                    move |r| {
                        if r != "yes" || install::busy() {
                            return;
                        }
                        button.set_sensitive(false);
                        output.set_visible(true);
                        status.set_title("Installing");
                        status.set_subtitle("Your system asks for your password first. You can keep watching meanwhile.");
                        glib::spawn_future_local(async move {
                            // A dialog closed halfway doesn't stop the install; the
                            // widgets are kept alive until it's finished.
                            let buf = log.buffer();
                            let outcome = install::run(job, |l| {
                                buf.insert(&mut buf.end_iter(), &format!("{l}\n"));
                                let a = scroll.vadjustment();
                                a.set_value(a.upper());
                                output.set_subtitle(&glib::markup_escape_text(l));
                            })
                            .await;
                            match outcome {
                                install::Outcome::Done => {
                                    status.set_title("Installed");
                                    status.set_subtitle("Watch has to start again to use it. It comes back where you were.");
                                    let again = gtk::Button::builder().label("Restart Watch").valign(gtk::Align::Center).build();
                                    again.add_css_class("suggested-action");
                                    let restart = hooks.restart.clone();
                                    again.connect_clicked(move |_| restart());
                                    button.set_visible(false);
                                    status.add_suffix(&again);
                                    if !status.is_mapped() {
                                        (hooks.installed)();
                                    }
                                }
                                install::Outcome::Cancelled => {
                                    status.set_title("Nothing was installed");
                                    status.set_subtitle("The password window was closed.");
                                    output.set_visible(false);
                                    button.set_sensitive(true);
                                }
                                install::Outcome::Failed(why) => {
                                    status.set_title("The install stopped");
                                    status.set_subtitle(&glib::markup_escape_text(why));
                                    output.set_expanded(true);
                                    button.set_sensitive(true);
                                }
                            }
                        });
                    }
                ),
            );
        }
    ));
}
