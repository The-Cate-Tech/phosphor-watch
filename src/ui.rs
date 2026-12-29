// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! The window.

#![allow(clippy::type_complexity)]

use crate::files::{self, List};
use crate::mpris::{self, Ask, Now};
use crate::player::{Event, Kind, Need, Player, SPEEDS};
use crate::settings::{Positions, Settings};
use crate::{codec_window, formats, install, subs, theme, APP_ID, VERSION};
use adw::prelude::*;
use gtk::glib::{self, clone};
use gtk::{gdk, gio};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Duration;

/// Lens squeeze, for anamorphic footage that hasn't been stretched yet.
const SHAPES: [(&str, f64); 6] =
    [("As recorded", 1.0), ("1.33×", 1.33), ("1.5×", 1.5), ("1.6×", 1.6), ("1.8×", 1.8), ("2×", 2.0)];
/// The menu's name for the subtitle file, next to GStreamer's own track names.
const FILE: &str = "file";
const HIDE_AFTER: Duration = Duration::from_millis(2500);

/// What to start again with, once this process is done.
#[derive(Default)]
pub struct Restart(pub RefCell<Option<(Option<PathBuf>, Option<u64>)>>);

pub struct App {
    app: adw::Application,
    win: adw::ApplicationWindow,
    view: adw::ToolbarView,
    title: adw::WindowTitle,
    toasts: adw::ToastOverlay,
    toast: RefCell<Option<adw::Toast>>,
    stack: gtk::Stack,
    empty: adw::StatusPage,
    frame: gtk::AspectFrame,
    picture: gtk::Picture,
    play: gtk::Button,
    prev: gtk::Button,
    next: gtk::Button,
    bar: gtk::Scale,
    now: gtk::Label,
    left: gtk::Label,
    volume: gtk::Scale,
    speaker: gtk::Button,
    speed: gtk::MenuButton,
    tracks: gtk::MenuButton,
    list_button: gtk::MenuButton,
    list_box: gtk::ListBox,
    full: gtk::Button,
    player: Rc<Player>,
    list: RefCell<List>,
    settings: RefCell<Settings>,
    positions: RefCell<Positions>,
    words: gtk::Label,
    /// The subtitle file's name and what it says; and whether it's showing.
    subtitles: RefCell<Option<(String, Vec<subs::Cue>)>>,
    showing: Cell<bool>,
    squeeze: Cell<f64>,
    muted: Cell<bool>,
    inhibit: Cell<u32>,
    hide: RefCell<Option<glib::SourceId>>,
    pointer: Cell<(f64, f64)>,
    codecs: RefCell<Option<adw::Dialog>>,
    /// Where to go on after a restart; used once.
    resume: Cell<Option<u64>>,
    restart: Rc<Restart>,
    told: RefCell<Now>,
}

pub fn clock(t: gst::ClockTime) -> String {
    let s = t.seconds();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn icon_button(icon: &str, tip: &str) -> gtk::Button {
    let b = gtk::Button::builder().icon_name(icon).tooltip_text(tip).valign(gtk::Align::Center).focus_on_click(false).build();
    b.add_css_class("flat");
    b
}
fn icon_menu(icon: &str, tip: &str) -> gtk::MenuButton {
    let b = gtk::MenuButton::builder()
        .icon_name(icon)
        .tooltip_text(tip)
        .valign(gtk::Align::Center)
        .direction(gtk::ArrowType::Up)
        .focus_on_click(false)
        .build();
    b.add_css_class("flat");
    b
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// GTK's own video sink, on the graphics card when the window is.
fn video_sink() -> Result<(gst::Element, gdk::Paintable), String> {
    let sink = gst::ElementFactory::make("gtk4paintablesink").build().map_err(|e| e.to_string())?;
    let paintable = sink.property::<gdk::Paintable>("paintable");
    let gl =
        paintable.find_property("gl-context").is_some() && paintable.property::<Option<gdk::GLContext>>("gl-context").is_some();
    if gl {
        if let Ok(bin) = gst::ElementFactory::make("glsinkbin").property("sink", &sink).build() {
            return Ok((bin, paintable));
        }
    }
    Ok((sink, paintable))
}

impl App {
    pub fn new(app: &adw::Application, restart: Rc<Restart>, at: Option<u64>) -> Result<Rc<App>, String> {
        theme::install();
        let settings = Settings::load();
        let (sink, paintable) = video_sink()?;
        let player = Player::new(Some(&sink), None)?;
        player.set_use_card(settings.use_card);
        formats::prefer_card(settings.use_card);

        let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Fill).can_shrink(true).paintable(&paintable).build();
        let frame = gtk::AspectFrame::builder().obey_child(false).ratio(16.0 / 9.0).child(&picture).build();
        let empty = adw::StatusPage::builder().icon_name(APP_ID).title("Drop a video or a song here").build();
        let open = gtk::Button::builder().label("Open…").halign(gtk::Align::Center).action_name("win.open").build();
        open.add_css_class("pill");
        open.add_css_class("suggested-action");
        empty.set_child(Some(&open));
        let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).transition_duration(120).build();
        stack.add_named(&empty, Some("empty"));
        stack.add_named(&frame, Some("video"));
        let screen = gtk::Overlay::builder().child(&stack).hexpand(true).vexpand(true).build();
        screen.add_css_class("watch-screen");
        let words = gtk::Label::builder()
            .halign(gtk::Align::Center)
            .valign(gtk::Align::End)
            .justify(gtk::Justification::Center)
            .wrap(true)
            .margin_start(40)
            .margin_end(40)
            .visible(false)
            .can_target(false)
            .build();
        words.add_css_class("watch-words");
        screen.add_overlay(&words);
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&screen));

        // Buttons
        let play = icon_button("media-playback-start-symbolic", "Play (Space)");
        let prev = icon_button("media-skip-backward-symbolic", "Previous file (P)");
        let next = icon_button("media-skip-forward-symbolic", "Next file (N)");
        let speaker = icon_button("audio-volume-high-symbolic", "Mute (M)");
        let volume = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.25, 0.05);
        volume.set_width_request(110);
        volume.set_draw_value(false);
        volume.set_can_focus(false);
        volume.set_tooltip_text(Some("Volume (↑ and ↓). Past the mark is louder than the file."));
        volume.add_mark(1.0, gtk::PositionType::Bottom, None);
        volume.update_property(&[gtk::accessible::Property::Label("Volume")]);
        let speed = gtk::MenuButton::builder()
            .label("1×")
            .tooltip_text("Speed ([ and ])")
            .direction(gtk::ArrowType::Up)
            .valign(gtk::Align::Center)
            .focus_on_click(false)
            .build();
        speed.add_css_class("flat");
        let tracks = icon_menu("media-view-subtitles-symbolic", "Sound and subtitles");
        let list_button = icon_menu("view-list-symbolic", "Files");
        let full = icon_button("view-fullscreen-symbolic", "Full screen (F)");
        let list_box = gtk::ListBox::new();
        list_box.add_css_class("navigation-sidebar");
        let scroll = gtk::ScrolledWindow::builder()
            .child(&list_box)
            .propagate_natural_height(true)
            .propagate_natural_width(true)
            .max_content_height(360)
            .max_content_width(420)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        list_button.set_popover(Some(&gtk::Popover::builder().child(&scroll).build()));

        let bar = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 1.0);
        bar.add_css_class("seek");
        bar.set_hexpand(true);
        bar.set_draw_value(false);
        bar.set_can_focus(false);
        bar.update_property(&[gtk::accessible::Property::Label("Position")]);
        let now = gtk::Label::new(Some("0:00"));
        let left = gtk::Label::new(Some("0:00"));
        now.add_css_class("watch-time");
        left.add_css_class("watch-time");

        let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        top.append(&now);
        top.append(&bar);
        top.append(&left);
        let a = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        a.append(&speaker);
        a.append(&volume);
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        b.append(&prev);
        b.append(&play);
        b.append(&next);
        let c = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        for w in [speed.upcast_ref::<gtk::Widget>(), tracks.upcast_ref(), list_button.upcast_ref(), full.upcast_ref()] {
            c.append(w);
        }
        let bottom = gtk::CenterBox::builder().start_widget(&a).center_widget(&b).end_widget(&c).build();
        let controls = gtk::Box::new(gtk::Orientation::Vertical, 0);
        controls.add_css_class("watch-bar");
        controls.append(&top);
        controls.append(&bottom);

        // Header
        let title = adw::WindowTitle::new("Phosphor Watch", &byline());
        let header = adw::HeaderBar::builder().title_widget(&title).build();
        let open = icon_button("document-open-symbolic", "Open (O)");
        open.set_action_name(Some("win.open"));
        header.pack_start(&open);
        let menu = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .tooltip_text("Menu")
            .menu_model(&main_menu())
            .primary(true)
            .build();
        header.pack_end(&menu);

        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.add_bottom_bar(&controls);
        view.set_content(Some(&toasts));
        let win = adw::ApplicationWindow::builder()
            .application(app)
            .title("Phosphor Watch")
            .default_width(1080)
            .default_height(700)
            .width_request(560)
            .height_request(360)
            .content(&view)
            .build();

        let me = Rc::new(App {
            app: app.clone(),
            win,
            view,
            title,
            toasts,
            toast: RefCell::new(None),
            stack,
            empty,
            frame,
            picture,
            play,
            prev,
            next,
            bar,
            now,
            left,
            volume,
            speaker,
            speed,
            tracks,
            list_button,
            list_box,
            full,
            player,
            list: RefCell::default(),
            settings: RefCell::new(settings),
            positions: RefCell::new(Positions::load()),
            words,
            subtitles: RefCell::new(None),
            showing: Cell::new(false),
            squeeze: Cell::new(1.0),
            muted: Cell::new(false),
            inhibit: Cell::new(0),
            hide: RefCell::new(None),
            pointer: Cell::new((0.0, 0.0)),
            codecs: RefCell::new(None),
            resume: Cell::new(at),
            restart,
            told: RefCell::default(),
        });
        me.wire(&paintable, &screen);
        me.actions();
        me.refresh_buttons();
        Ok(me)
    }

    pub fn present(&self) {
        self.win.present();
    }

    /// At start: say so if something is missing, unless told not to.
    pub fn first_look(self: &Rc<Self>) {
        if self.settings.borrow().codec_popup && self.player.file().is_none() && formats::codecs_wanted(&formats::check()) {
            self.show_codecs(&[]);
        }
    }

    fn wire(self: &Rc<Self>, paintable: &gdk::Paintable, screen: &gtk::Overlay) {
        let me = self;
        self.player.listen(clone!(
            #[weak]
            me,
            move |e| me.event(e)
        ));
        paintable.connect_invalidate_size(clone!(
            #[weak]
            me,
            move |_| me.fit()
        ));

        self.play.connect_clicked(clone!(
            #[weak]
            me,
            move |_| me.toggle()
        ));
        self.prev.connect_clicked(clone!(
            #[weak]
            me,
            move |_| me.go(-1)
        ));
        self.next.connect_clicked(clone!(
            #[weak]
            me,
            move |_| me.go(1)
        ));
        self.full.connect_clicked(clone!(
            #[weak]
            me,
            move |_| me.toggle_full()
        ));
        self.speaker.connect_clicked(clone!(
            #[weak]
            me,
            move |_| me.toggle_mute()
        ));
        let v = self.settings.borrow().volume;
        self.volume.set_value(v);
        self.player.set_volume(v);
        self.volume.connect_value_changed(clone!(
            #[weak]
            me,
            move |s| {
                me.player.set_volume(s.value());
                me.settings.borrow_mut().volume = s.value();
                if me.muted.get() {
                    me.toggle_mute();
                }
                me.speaker_icon();
            }
        ));
        self.speaker_icon();

        self.bar.connect_change_value(clone!(
            #[weak]
            me,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, _, v| {
                me.player.seek(gst::ClockTime::from_mseconds((v.max(0.0) * 1000.0) as u64));
                glib::Propagation::Proceed
            }
        ));

        self.list_box.connect_row_activated(clone!(
            #[weak]
            me,
            move |_, r| {
                me.list_button.popdown();
                me.list.borrow_mut().at = r.index() as usize;
                me.play_current(None, true);
            }
        ));

        // Clicks on the picture
        let click = gtk::GestureClick::new();
        click.connect_released(clone!(
            #[weak]
            me,
            move |g, n, _, _| {
                g.set_state(gtk::EventSequenceState::Claimed);
                if me.player.file().is_none() {
                    return;
                }
                me.toggle();
                if n == 2 {
                    me.toggle_full();
                }
            }
        ));
        self.frame.add_controller(click);
        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        wheel.connect_scroll(clone!(
            #[weak]
            me,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, _, dy| {
                me.volume.set_value(me.volume.value() - dy * 0.05);
                glib::Propagation::Stop
            }
        ));
        self.stack.add_controller(wheel);

        // Dropped files
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        drop.connect_drop(clone!(
            #[weak]
            me,
            #[upgrade_or]
            false,
            move |_, v, _, _| {
                let Ok(l) = v.get::<gdk::FileList>() else { return false };
                me.open(&l.files());
                true
            }
        ));
        drop.connect_enter(clone!(
            #[weak]
            screen,
            #[upgrade_or]
            gdk::DragAction::COPY,
            move |_, _, _| {
                screen.add_css_class("watch-drop");
                gdk::DragAction::COPY
            }
        ));
        drop.connect_leave(clone!(
            #[weak]
            screen,
            move |_| screen.remove_css_class("watch-drop")
        ));
        self.win.add_controller(drop);

        // Full screen: bars and pointer go away when the mouse rests.
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(clone!(
            #[weak]
            me,
            move |_, x, y| {
                // GTK repeats the last spot when widgets move under the pointer.
                let (a, b) = me.pointer.replace((x, y));
                if (a - x).abs() + (b - y).abs() > 1.0 {
                    me.wake();
                }
            }
        ));
        self.win.add_controller(motion);
        self.win.connect_fullscreened_notify(clone!(
            #[weak]
            me,
            move |w| {
                let on = w.is_fullscreen();
                me.view.set_extend_content_to_top_edge(on);
                me.view.set_extend_content_to_bottom_edge(on);
                me.full.set_icon_name(if on { "view-restore-symbolic" } else { "view-fullscreen-symbolic" });
                me.wake();
            }
        ));

        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(clone!(
            #[weak]
            me,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, k, _, m| me.key(k, m)
        ));
        self.win.add_controller(keys);

        glib::timeout_add_local(
            Duration::from_millis(100),
            clone!(
                #[weak]
                me,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    me.tick();
                    glib::ControlFlow::Continue
                }
            ),
        );

        self.win.connect_close_request(clone!(
            #[weak]
            me,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_| {
                if install::busy() {
                    me.toast("Codecs are still being installed. Close Watch when that's done.");
                    return glib::Propagation::Stop;
                }
                me.remember_position();
                me.settings.borrow().save();
                me.player.stop();
                glib::Propagation::Proceed
            }
        ));

        let (a, b): (Weak<App>, Weak<App>) = (Rc::downgrade(self), Rc::downgrade(self));
        mpris::start(
            move || a.upgrade().map(|m| m.now()).unwrap_or_default(),
            move |ask| {
                if let Some(m) = b.upgrade() {
                    m.asked(ask);
                }
            },
        );
    }

    fn actions(self: &Rc<Self>) {
        let me = self;
        let simple = |name: &str, f: Box<dyn Fn(&Rc<App>)>| {
            let a = gio::SimpleAction::new(name, None);
            a.connect_activate(clone!(
                #[weak]
                me,
                move |_, _| f(&me)
            ));
            me.win.add_action(&a);
        };
        simple("open", Box::new(|m| m.choose(false)));
        simple("open-folder", Box::new(|m| m.choose(true)));
        simple("add-subtitles", Box::new(|m| m.choose_subtitles()));
        simple("codecs", Box::new(|m| m.show_codecs(&[])));
        simple("details", Box::new(|m| m.show_details()));
        simple("keys", Box::new(|m| m.show_keys()));
        simple("update", Box::new(|m| m.check_update()));
        simple("about", Box::new(|m| m.show_about()));
        simple(
            "forget",
            Box::new(|m| {
                Positions::forget_all();
                *m.positions.borrow_mut() = Positions::default();
                m.toast("Every saved position is gone");
            }),
        );

        let choice = |name: &str, start: &str, f: Box<dyn Fn(&Rc<App>, &str)>| {
            let a = gio::SimpleAction::new_stateful(name, Some(glib::VariantTy::STRING), &start.to_variant());
            a.connect_activate(clone!(
                #[weak]
                me,
                move |a, v| {
                    if let Some(s) = v.and_then(|v| v.get::<String>()) {
                        a.set_state(&s.to_variant());
                        f(&me, &s);
                    }
                }
            ));
            me.win.add_action(&a);
        };
        choice("speed", "1", Box::new(|m, s| m.set_speed(s.parse().unwrap_or(1.0))));
        choice(
            "shape",
            "1",
            Box::new(|m, s| {
                m.squeeze.set(s.parse().unwrap_or(1.0));
                m.fit();
            }),
        );
        choice("sound", "", Box::new(|m, s| m.player.choose(Kind::Audio, Some(s))));
        choice(
            "subtitle",
            "",
            Box::new(|m, s| {
                {
                    let mut set = m.settings.borrow_mut();
                    // Turned off beside this film: leave it off for the next episode too.
                    if s == FILE || m.showing.get() {
                        set.beside = s == FILE;
                    }
                    if s != FILE {
                        set.subtitles = !s.is_empty();
                    }
                }
                m.showing.set(s == FILE);
                m.player.choose(Kind::Text, (!s.is_empty() && s != FILE).then_some(s));
                m.draw_words();
            }),
        );
        let size = self.settings.borrow().subtitle_size.clone();
        self.subtitle_size(&size);
        choice("subtitle-size", &size, Box::new(|m, s| m.subtitle_size(s)));

        let toggle = |name: &str, on: bool, f: Box<dyn Fn(&Rc<App>, bool)>| {
            let a = gio::SimpleAction::new_stateful(name, None, &on.to_variant());
            a.connect_activate(clone!(
                #[weak]
                me,
                move |a, _| {
                    let on = !a.state().and_then(|s| s.get::<bool>()).unwrap_or(false);
                    a.set_state(&on.to_variant());
                    f(&me, on);
                    me.settings.borrow().save();
                }
            ));
            me.win.add_action(&a);
        };
        let s = self.settings.borrow().clone();
        toggle(
            "remember",
            s.remember,
            Box::new(|m, on| {
                m.settings.borrow_mut().remember = on;
                if !on {
                    Positions::forget_all();
                    *m.positions.borrow_mut() = Positions::default();
                }
            }),
        );
        toggle(
            "card",
            s.use_card,
            Box::new(|m, on| {
                m.settings.borrow_mut().use_card = on;
                m.player.set_use_card(on);
                formats::prefer_card(on);
                m.reload();
            }),
        );

        let speeds = gio::Menu::new();
        for r in SPEEDS {
            speeds.append(Some(&format!("{r}×")), Some(&format!("win.speed::{r}")));
        }
        self.speed.set_menu_model(Some(&speeds));
        self.track_menu();
    }

    fn subtitle_size(&self, s: &str) {
        self.settings.borrow_mut().subtitle_size = s.to_string();
        self.player.set_subtitle_font(match s {
            "small" => "Inter, Noto Sans, Sans Bold 14",
            "large" => "Inter, Noto Sans, Sans Bold 26",
            _ => "Inter, Noto Sans, Sans Bold 19",
        });
    }

    fn track_menu(&self) {
        let m = gio::Menu::new();
        let all = self.player.tracks();
        for (kind, title, action) in [(Kind::Audio, "Sound", "sound"), (Kind::Text, "Subtitles", "subtitle")] {
            let part = gio::Menu::new();
            if kind == Kind::Text {
                part.append(Some("Off"), Some("win.subtitle::"));
            }
            for t in all.iter().filter(|t| t.kind == kind) {
                let i = gio::MenuItem::new(Some(&t.label), None);
                i.set_action_and_target_value(Some(&format!("win.{action}")), Some(&t.id.to_variant()));
                part.append_item(&i);
            }
            if let (Kind::Text, Some((name, _))) = (kind, &*self.subtitles.borrow()) {
                part.append(Some(name), Some(&format!("win.subtitle::{FILE}")));
            }
            if kind == Kind::Text {
                part.append(Some("Add a subtitle file…"), Some("win.add-subtitles"));
            }
            if part.n_items() > 0 {
                m.append_section(Some(title), &part);
            }
            let mut id = self.player.current(kind).unwrap_or_default();
            if kind == Kind::Text && self.showing.get() {
                id = FILE.into();
            }
            if let Some(a) = self.win.lookup_action(action).and_downcast::<gio::SimpleAction>() {
                a.set_state(&id.to_variant());
            }
        }
        let sizes = gio::Menu::new();
        for (label, id) in [("Small", "small"), ("Normal", "normal"), ("Large", "large")] {
            sizes.append(Some(label), Some(&format!("win.subtitle-size::{id}")));
        }
        let more = gio::Menu::new();
        more.append_submenu(Some("Subtitle size"), &sizes);
        m.append_section(None, &more);
        self.tracks.set_menu_model(Some(&m));
    }

    // ---- opening

    pub fn open(self: &Rc<Self>, chosen: &[gio::File]) {
        let paths: Vec<PathBuf> = chosen.iter().filter_map(|f| f.path()).collect();
        if paths.is_empty() {
            if !chosen.is_empty() {
                self.toast("Watch plays files on this computer and mounted shares, not web addresses");
            }
            return;
        }
        // A subtitle dropped on a playing film belongs to it.
        if let [one] = paths.as_slice() {
            if files::is_subtitle(one) && self.player.file().is_some() {
                return self.add_subtitles(one);
            }
        }
        let list = files::make_list(&paths);
        if list.files.iter().all(|f| files::is_subtitle(f)) {
            return self.toast(if list.files.is_empty() && paths.iter().any(|p| p.is_dir()) {
                "No videos or music in that folder"
            } else {
                "That's a subtitle file. Open its video first"
            });
        }
        self.remember_position();
        *self.list.borrow_mut() = list;
        self.fill_list();
        self.play_current(self.resume.take(), true);
    }

    fn play_current(self: &Rc<Self>, at: Option<u64>, play: bool) {
        self.remember_position();
        let Some(file) = ({
            let l = self.list.borrow();
            l.files.get(l.at).cloned()
        }) else {
            return;
        };
        let side = files::sidecar(&file);
        let side = side.and_then(|p| Some((file_name(&p), subs::load(&p).ok()?)));
        let show = side.is_some() && self.settings.borrow().beside;
        self.showing.set(show);
        self.player.show_subtitles(!show && self.settings.borrow().subtitles);
        *self.subtitles.borrow_mut() = side;
        self.draw_words();
        let saved = at.or_else(|| self.settings.borrow().remember.then(|| self.positions.borrow().get(&file)).flatten());
        self.title.set_title(&file_name(&file));
        self.start(&file, saved, play);
        if let (Some(s), None) = (saved, at) {
            let t = adw::Toast::builder()
                .title(format!("Picked up at {}", clock(gst::ClockTime::from_seconds(s))))
                .button_label("Start over")
                .timeout(6)
                .build();
            let me = self;
            t.connect_button_clicked(clone!(
                #[weak]
                me,
                move |_| me.player.seek(gst::ClockTime::ZERO)
            ));
            self.toasts.add_toast(t);
        }
    }

    fn start(self: &Rc<Self>, file: &Path, at: Option<u64>, play: bool) {
        if let Err(e) = self.player.open(file, at.map(gst::ClockTime::from_seconds), play) {
            // The old file must not go on playing under the new one's name.
            self.player.stop();
            self.event(Event::State(false));
            self.trouble(&file_name(file), &e);
        }
        self.bar.set_value(0.0);
        self.bar.set_range(0.0, 0.001);
        self.now.set_label("0:00");
        self.left.set_label("0:00");
        self.refresh_buttons();
    }

    /// The same file from the same spot, with something changed around it.
    fn reload(self: &Rc<Self>) {
        if let Some(f) = self.player.file() {
            let (at, on) = (self.player.position().seconds(), self.player.is_playing());
            self.start(&f, Some(at), on);
        }
    }

    fn add_subtitles(self: &Rc<Self>, p: &Path) {
        match subs::load(p) {
            Ok(cues) => {
                *self.subtitles.borrow_mut() = Some((file_name(p), cues));
                let _ = WidgetExt::activate_action(&self.win, "win.subtitle", Some(&FILE.to_variant()));
                self.track_menu();
                self.toast(&format!("Subtitles: {}", file_name(p)));
            }
            Err(e) => self.toast(&format!("Couldn't use {}: {e}", file_name(p))),
        }
    }

    fn go(self: &Rc<Self>, by: isize) {
        let to = {
            let l = self.list.borrow();
            l.at.checked_add_signed(by).filter(|i| *i < l.files.len())
        };
        if let Some(i) = to {
            self.remember_position();
            self.list.borrow_mut().at = i;
            self.play_current(None, true);
        }
    }

    fn fill_list(&self) {
        self.list_box.remove_all();
        for f in &self.list.borrow().files {
            let l = gtk::Label::builder()
                .label(file_name(f))
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::Middle)
                .max_width_chars(48)
                .build();
            self.list_box.append(&l);
        }
    }

    fn choose(self: &Rc<Self>, folder: bool) {
        let d = gtk::FileDialog::builder().title(if folder { "Open a folder" } else { "Open videos or music" }).build();
        if let Some(p) = self.player.file().and_then(|f| f.parent().map(gio::File::for_path)) {
            d.set_initial_folder(Some(&p));
        }
        let me = self;
        if folder {
            d.select_folder(
                Some(&self.win),
                gio::Cancellable::NONE,
                clone!(
                    #[weak]
                    me,
                    move |r| {
                        if let Ok(f) = r {
                            me.open(&[f]);
                        }
                    }
                ),
            );
        } else {
            d.open_multiple(
                Some(&self.win),
                gio::Cancellable::NONE,
                clone!(
                    #[weak]
                    me,
                    move |r| {
                        if let Ok(l) = r {
                            let v: Vec<gio::File> = l.iter::<gio::File>().flatten().collect();
                            me.open(&v);
                        }
                    }
                ),
            );
        }
    }

    fn choose_subtitles(self: &Rc<Self>) {
        if self.player.file().is_none() {
            return self.toast("Open a video first");
        }
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Subtitles"));
        for e in files::SUBTITLES {
            filter.add_suffix(e);
        }
        let d = gtk::FileDialog::builder().title("Add a subtitle file").default_filter(&filter).build();
        let me = self;
        d.open(
            Some(&self.win),
            gio::Cancellable::NONE,
            clone!(
                #[weak]
                me,
                move |r| {
                    if let Some(p) = r.ok().and_then(|f| f.path()) {
                        me.add_subtitles(&p);
                    }
                }
            ),
        );
    }

    // ---- playing

    fn event(self: &Rc<Self>, e: Event) {
        match e {
            Event::Ready => {
                self.show_screen();
                self.track_menu();
            }
            Event::State(on) => {
                self.play.set_icon_name(if on { "media-playback-pause-symbolic" } else { "media-playback-start-symbolic" });
                self.play.set_tooltip_text(Some(if on { "Pause (Space)" } else { "Play (Space)" }));
                self.keep_awake(on);
                self.wake();
            }
            Event::Tracks => self.track_menu(),
            Event::Title => {
                if let Some(t) = self.player.title() {
                    self.title.set_title(&t);
                    self.show_screen();
                }
            }
            Event::End => {
                self.remember_position();
                let go = {
                    let l = self.list.borrow();
                    l.keep_going && l.at + 1 < l.files.len()
                };
                if go {
                    self.go(1);
                } else {
                    self.player.set_playing(false);
                    self.player.seek(gst::ClockTime::ZERO);
                }
            }
            Event::Missing(what) => {
                self.show_screen();
                let main: Vec<Need> = what.iter().filter(|n| n.matters()).cloned().collect();
                if main.is_empty() {
                    let names: Vec<&str> = what.iter().map(|n| n.name.as_str()).collect();
                    self.toast(&format!("Playing without one part of this file: {}", names.join(", ")));
                } else {
                    self.show_codecs(&main);
                }
            }
            Event::NoCard => self.toast("The graphics card couldn't play this, so the processor does"),
            Event::Error(text) => {
                let name = self.player.file().map(|f| file_name(&f)).unwrap_or_default();
                self.trouble(&name, &text);
            }
        }
        self.refresh_buttons();
        self.tell_desktop();
    }

    fn trouble(&self, name: &str, text: &str) {
        let d = adw::AlertDialog::new(Some("This file won't play"), Some(&format!("{name}\n\n{text}")));
        d.add_response("ok", "Close");
        d.present(Some(&self.win));
    }

    fn show_screen(&self) {
        let video = self.player.has_video();
        if !video && self.player.file().is_some() {
            self.empty.set_icon_name(Some("audio-x-generic-symbolic"));
            self.empty.set_title(&glib::markup_escape_text(&self.title.title()));
            self.empty.set_child(gtk::Widget::NONE);
        }
        self.stack.set_visible_child_name(if video { "video" } else { "empty" });
        self.fit();
    }

    fn fit(&self) {
        if let Some(p) = self.picture.paintable() {
            let r = p.intrinsic_aspect_ratio();
            if r > 0.0 {
                self.frame.set_ratio((r * self.squeeze.get()) as f32);
            }
        }
    }

    fn toggle(self: &Rc<Self>) {
        let p = &self.player;
        if p.file().is_none() {
            // It was gone; maybe the drive is back.
            return self.play_current(None, true);
        }
        p.set_playing(!p.is_playing());
    }

    fn set_speed(&self, r: f64) {
        self.player.set_rate(r);
        self.speed.set_label(&format!("{r}×"));
        self.tell_desktop();
    }
    fn speed_step(&self, by: isize) {
        let i = SPEEDS.iter().position(|s| *s == self.player.rate()).unwrap_or(3);
        if let Some(s) = i.checked_add_signed(by).and_then(|i| SPEEDS.get(i)) {
            let _ = WidgetExt::activate_action(&self.win, "win.speed", Some(&s.to_string().to_variant()));
        }
    }

    fn toggle_mute(&self) {
        self.muted.set(!self.muted.get());
        self.player.set_muted(self.muted.get());
        self.speaker_icon();
    }
    fn speaker_icon(&self) {
        let v = self.volume.value();
        self.speaker.set_icon_name(if self.muted.get() || v < 0.01 {
            "audio-volume-muted-symbolic"
        } else if v < 0.4 {
            "audio-volume-low-symbolic"
        } else if v < 0.75 {
            "audio-volume-medium-symbolic"
        } else {
            "audio-volume-high-symbolic"
        });
    }

    fn toggle_subtitles(&self) {
        let all = self.player.tracks();
        let first = all.iter().find(|t| t.kind == Kind::Text);
        let to = match (self.player.current(Kind::Text), first) {
            _ if self.showing.get() => String::new(),
            (Some(_), _) => String::new(),
            _ if self.subtitles.borrow().is_some() => FILE.into(),
            (None, Some(t)) => t.id.clone(),
            (None, None) => return self.toast("This file has no subtitles. Add a file from the subtitle menu."),
        };
        self.toast(if to.is_empty() { "Subtitles off" } else { "Subtitles on" });
        let _ = WidgetExt::activate_action(&self.win, "win.subtitle", Some(&to.to_variant()));
    }

    fn toggle_full(&self) {
        if self.win.is_fullscreen() {
            self.win.unfullscreen();
        } else if self.player.file().is_some() {
            self.win.fullscreen();
        }
    }

    fn wake(self: &Rc<Self>) {
        self.view.set_reveal_top_bars(true);
        self.view.set_reveal_bottom_bars(true);
        self.win.set_cursor(None);
        if let Some(id) = self.hide.take() {
            id.remove();
        }
        if !self.win.is_fullscreen() || !self.player.is_playing() || !self.player.has_video() {
            return;
        }
        let me = self;
        let id = glib::timeout_add_local_once(
            HIDE_AFTER,
            clone!(
                #[weak]
                me,
                move || {
                    me.hide.take();
                    let busy = [&me.speed, &me.tracks, &me.list_button].iter().any(|b| b.is_active())
                        || me.win.visible_dialog().is_some();
                    if me.win.is_fullscreen() && me.player.is_playing() && !busy {
                        me.view.set_reveal_top_bars(false);
                        me.view.set_reveal_bottom_bars(false);
                        me.win.set_cursor(gdk::Cursor::from_name("none", None).as_ref());
                    } else {
                        me.wake();
                    }
                }
            ),
        );
        *self.hide.borrow_mut() = Some(id);
    }

    /// No screen blanking or sleep while a video plays; music may blank it.
    fn keep_awake(&self, on: bool) {
        let old = self.inhibit.replace(0);
        if old != 0 {
            self.app.uninhibit(old);
        }
        if on {
            let mut what = gtk::ApplicationInhibitFlags::SUSPEND;
            if self.player.has_video() {
                what |= gtk::ApplicationInhibitFlags::IDLE;
            }
            self.inhibit.set(self.app.inhibit(Some(&self.win), what, Some("Playing")));
        }
    }

    fn key(self: &Rc<Self>, k: gdk::Key, m: gdk::ModifierType) -> glib::Propagation {
        let menu_open =
            gtk::prelude::GtkWindowExt::focus(&self.win).is_some_and(|f| f.ancestor(gtk::Popover::static_type()).is_some());
        if self.win.visible_dialog().is_some()
            || menu_open
            || m.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK)
        {
            return glib::Propagation::Proceed;
        }
        let far = if m.contains(gdk::ModifierType::SHIFT_MASK) { 60 } else { 10 };
        use gdk::Key as K;
        match k {
            K::space | K::k | K::K => self.toggle(),
            K::Left => self.player.skip(-far),
            K::Right => self.player.skip(far),
            K::Up => self.volume.set_value(self.volume.value() + 0.05),
            K::Down => self.volume.set_value(self.volume.value() - 0.05),
            K::Home => self.player.seek(gst::ClockTime::ZERO),
            K::m | K::M => self.toggle_mute(),
            K::f | K::F | K::F11 => self.toggle_full(),
            K::Escape if self.win.is_fullscreen() => self.win.unfullscreen(),
            K::n | K::N => self.go(1),
            K::p | K::P => self.go(-1),
            K::s | K::S => self.toggle_subtitles(),
            K::i | K::I => self.show_details(),
            K::o | K::O => self.choose(false),
            K::bracketleft => self.speed_step(-1),
            K::bracketright => self.speed_step(1),
            K::period => self.player.step(),
            _ => return glib::Propagation::Proceed,
        }
        self.wake();
        glib::Propagation::Stop
    }

    fn tick(&self) {
        if !self.player.is_ready() {
            return;
        }
        let (at, len) = (self.player.position(), self.player.length().unwrap_or(gst::ClockTime::ZERO));
        self.bar.set_range(0.0, (len.mseconds() as f64 / 1000.0).max(0.001));
        self.bar.set_value(at.mseconds() as f64 / 1000.0);
        self.now.set_label(&clock(at));
        self.left.set_label(&clock(len));
        self.draw_words();
    }

    /// The subtitle file's words for this moment.
    fn draw_words(&self) {
        let text = match (&*self.subtitles.borrow(), self.showing.get() && self.player.is_ready()) {
            (Some((_, cues)), true) => subs::at(cues, self.player.position().mseconds()),
            _ => String::new(),
        };
        self.words.set_visible(!text.is_empty());
        if text.is_empty() {
            return;
        }
        // As big against the picture as the subtitles inside files are.
        let share = match self.settings.borrow().subtitle_size.as_str() {
            "small" => 0.038,
            "large" => 0.070,
            _ => 0.052,
        };
        let px = (self.stack.height() as f64 * share).clamp(13.0, 160.0);
        let attrs = gtk::pango::AttrList::new();
        attrs.insert(gtk::pango::AttrSize::new_size_absolute((px * gtk::pango::SCALE as f64) as i32));
        self.words.set_attributes(Some(&attrs));
        if self.words.label() != text {
            self.words.set_markup(&text);
        }
        let covered = self.win.is_fullscreen() && self.view.reveals_bottom_bars();
        self.words.set_margin_bottom(if covered {
            self.view.bottom_bar_height() + 12
        } else {
            (self.stack.height() / 22).max(10)
        });
    }

    fn refresh_buttons(&self) {
        let loaded = self.player.file().is_some();
        let l = self.list.borrow();
        for w in [
            self.play.upcast_ref::<gtk::Widget>(),
            self.bar.upcast_ref(),
            self.speed.upcast_ref(),
            self.tracks.upcast_ref(),
            self.full.upcast_ref(),
        ] {
            w.set_sensitive(loaded);
        }
        self.prev.set_sensitive(loaded && l.at > 0);
        self.next.set_sensitive(loaded && l.at + 1 < l.files.len());
        self.list_button.set_visible(l.files.len() > 1);
        if let Some(r) = self.list_box.row_at_index(l.at as i32) {
            self.list_box.select_row(Some(&r));
        }
    }

    fn remember_position(&self) {
        if !self.settings.borrow().remember || !self.player.is_ready() {
            return;
        }
        if let (Some(f), Some(len)) = (self.player.file(), self.player.length()) {
            let mut p = self.positions.borrow_mut();
            p.set(&f, self.player.position().seconds(), len.seconds());
            p.save();
        }
    }

    // ---- the desktop

    fn now(&self) -> Now {
        let l = self.list.borrow();
        let p = &self.player;
        Now {
            playing: p.is_playing(),
            loaded: p.file().is_some(),
            title: self.title.title().to_string(),
            position_us: p.position().useconds() as i64,
            length_us: p.length().map_or(0, |t| t.useconds() as i64),
            rate: p.rate(),
            volume: self.volume.value(),
            next: l.at + 1 < l.files.len(),
            previous: l.at > 0,
        }
    }

    fn tell_desktop(&self) {
        let mut n = self.now();
        n.position_us = 0;
        if *self.told.borrow() != n {
            mpris::changed(self.app.dbus_connection(), &n);
            *self.told.borrow_mut() = n;
        }
    }

    fn asked(self: &Rc<Self>, a: Ask) {
        let us = |n: i64| gst::ClockTime::from_useconds(n.max(0) as u64);
        match a {
            Ask::Raise => self.present(),
            Ask::Quit => self.win.close(),
            Ask::Next => self.go(1),
            Ask::Previous => self.go(-1),
            Ask::Play => self.player.set_playing(true),
            Ask::Pause => self.player.set_playing(false),
            Ask::Toggle => self.toggle(),
            Ask::Skip(d) => self.player.seek(us((self.player.position().useconds() as i64).saturating_add(d))),
            Ask::To(t) => self.player.seek(us(t)),
        }
    }

    // ---- windows

    fn toast(&self, t: &str) {
        // The newest message at once, instead of a queue of old ones.
        let t = adw::Toast::builder().title(glib::markup_escape_text(t)).timeout(4).priority(adw::ToastPriority::High).build();
        if let Some(old) = self.toast.replace(Some(t.clone())) {
            old.dismiss();
        }
        self.toasts.add_toast(t);
    }

    fn show_codecs(self: &Rc<Self>, needed: &[Need]) {
        if let Some(old) = self.codecs.take() {
            old.force_close();
        }
        if self.win.is_fullscreen() {
            self.win.unfullscreen();
        }
        let me = self;
        let set: Rc<dyn Fn(bool)> = Rc::new(clone!(
            #[weak]
            me,
            move |on| {
                me.settings.borrow_mut().codec_popup = on;
                me.settings.borrow().save();
            }
        ));
        let restart: Rc<dyn Fn()> = Rc::new(clone!(
            #[weak]
            me,
            move || {
                let l = me.list.borrow();
                let file = me.player.file().or_else(|| l.files.get(l.at).cloned());
                drop(l);
                // A file that never started has no place yet; a saved one still counts.
                let at = me.player.is_ready().then(|| me.player.position().seconds());
                *me.restart.0.borrow_mut() = Some((file, at));
                if let Some(d) = me.codecs.take() {
                    d.force_close();
                }
                me.win.close();
            }
        ));
        let again = restart.clone();
        let installed: Rc<dyn Fn()> = Rc::new(clone!(
            #[weak]
            me,
            move || {
                let t = adw::Toast::builder()
                    .title("Installed. Watch has to start again to use it.")
                    .button_label("Restart")
                    .timeout(0)
                    .build();
                let again = again.clone();
                t.connect_button_clicked(move |_| again());
                me.toasts.add_toast(t);
            }
        ));
        let popup = self.settings.borrow().codec_popup;
        let d = codec_window::show(&self.win, needed, codec_window::Hooks { restart, installed, popup, set_popup: set });
        *self.codecs.borrow_mut() = Some(d);
    }

    fn show_details(&self) {
        let Some(f) = self.player.file() else { return self.toast("Nothing is open") };
        let g = adw::PreferencesGroup::new();
        let mut rows = vec![("File".to_string(), f.display().to_string())];
        rows.extend(self.player.details());
        let d = self.player.decoders();
        let by: Vec<String> =
            d.iter().map(|n| format!("{n} ({})", if formats::is_card(n) { "graphics card" } else { "processor" })).collect();
        if !by.is_empty() {
            rows.push(("Decoded by".into(), by.join(", ")));
        }
        for (a, b) in rows {
            let r = adw::ActionRow::builder().title(a).subtitle(glib::markup_escape_text(&b)).subtitle_selectable(true).build();
            r.add_css_class("property");
            g.add(&r);
        }
        small_dialog("File details", &g).present(Some(&self.win));
    }

    fn show_keys(&self) {
        let g = adw::PreferencesGroup::new();
        for (what, key) in [
            ("Play or pause", "Space"),
            ("Back or forward 10 seconds", "← →"),
            ("Back or forward 1 minute", "Shift + ← →"),
            ("Volume", "↑ ↓"),
            ("Mute", "M"),
            ("Full screen", "F, or double-click"),
            ("Subtitles on or off", "S"),
            ("Slower or faster", "[ ]"),
            ("One picture forward", "."),
            ("Next or previous file", "N P"),
            ("File details", "I"),
            ("Open", "O"),
        ] {
            let r = adw::ActionRow::builder().title(what).build();
            let l = gtk::Label::new(Some(key));
            l.add_css_class("dim-label");
            r.add_suffix(&l);
            g.add(&r);
        }
        small_dialog("Keyboard", &g).present(Some(&self.win));
    }

    fn check_update(self: &Rc<Self>) {
        self.toast("Asking the Phosphor repository…");
        let me = self.clone();
        glib::spawn_future_local(async move {
            match install::check_update().await {
                Ok(install::Update::Newest) => me.toast(&format!("{VERSION} is the newest version")),
                Ok(install::Update::Ready(v)) => {
                    let d = adw::AlertDialog::new(
                        Some(&format!("Version {v} is ready")),
                        Some("Install it from Software, under Updates, or with:\nsudo dnf upgrade phosphor-watch"),
                    );
                    d.add_responses(&[("later", "Later"), ("open", "Open Software")]);
                    d.set_response_appearance("open", adw::ResponseAppearance::Suggested);
                    d.set_close_response("later");
                    if d.choose_future(Some(&me.win)).await == "open" {
                        let args = [std::ffi::OsStr::new("gnome-software"), std::ffi::OsStr::new("--mode=updates")];
                        if gio::Subprocess::newv(&args, gio::SubprocessFlags::NONE).is_err() {
                            me.toast("Software isn't installed. Use the dnf command instead.");
                        }
                    }
                }
                Err(e) => me.toast(&format!("Couldn't ask: {e}")),
            }
        });
    }

    fn show_about(&self) {
        let d = adw::AboutDialog::builder()
            .application_name("Phosphor Watch")
            .application_icon(APP_ID)
            .version(VERSION)
            .developer_name("Dennis Godowsky, a.k.a. Cate-Tech")
            .copyright("© 2026 Dennis Walter Godowsky")
            .license_type(gtk::License::Gpl30)
            .website("https://github.com/The-Cate-Tech/phosphor-watch")
            .issue_url("https://github.com/The-Cate-Tech/phosphor-watch/issues")
            .comments("Plays videos and music. It never goes online and keeps no list of what you watch.")
            .build();
        d.add_legal_section("dav1d", Some("© 2018-2025 VideoLAN and dav1d authors"), gtk::License::Bsd, None);
        d.present(Some(&self.win));
    }
}

fn byline() -> String {
    format!("Phosphor Watch {VERSION} · By Dennis Godowsky, a.k.a. Cate-Tech")
}

fn small_dialog(title: &str, g: &adw::PreferencesGroup) -> adw::Dialog {
    let p = adw::PreferencesPage::new();
    p.add(g);
    let v = adw::ToolbarView::new();
    v.add_top_bar(&adw::HeaderBar::new());
    v.set_content(Some(&p));
    adw::Dialog::builder().title(title).content_width(480).child(&v).build()
}

fn main_menu() -> gio::Menu {
    let m = gio::Menu::new();
    let section = |items: &[(&str, &str)]| {
        let s = gio::Menu::new();
        for (l, a) in items {
            s.append(Some(l), Some(&format!("win.{a}")));
        }
        s
    };
    m.append_section(None, &section(&[("Open a folder…", "open-folder"), ("File details", "details")]));
    let shapes = gio::Menu::new();
    for (l, v) in SHAPES {
        shapes.append(Some(l), Some(&format!("win.shape::{v}")));
    }
    let look = gio::Menu::new();
    look.append_submenu(Some("Anamorphic lens stretch"), &shapes);
    look.append(Some("Use the graphics card"), Some("win.card"));
    m.append_section(None, &look);
    m.append_section(None, &section(&[("Remember where I stopped", "remember"), ("Forget every saved position", "forget")]));
    m.append_section(
        None,
        &section(&[("Codecs and drivers", "codecs"), ("Check for updates", "update"), ("Keyboard", "keys"), ("About", "about")]),
    );
    m
}
