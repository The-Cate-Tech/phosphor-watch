// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! The engine: one GStreamer playbin3, and the few things the window needs
//! from it. Everything here runs on the main thread except the note of which
//! decoders GStreamer picked.

use gst::prelude::*;
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Debug)]
pub enum Event {
    /// The first picture (or sound) is ready; length and size are known.
    Ready,
    State(bool),
    Tracks,
    Title,
    End,
    /// Decoders this file needs and the computer lacks.
    Missing(Vec<Need>),
    /// The graphics card gave up on this file; the processor plays it now.
    NoCard,
    Error(String),
}

/// Something a file asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Need {
    /// GStreamer's words: "H.264 (High Profile) decoder".
    pub name: String,
    /// "video/x-h264, level=…"; empty when it isn't a decoder.
    pub caps: String,
}

impl Need {
    fn new(name: &str, detail: &str) -> Need {
        // "gstreamer|1.0|program|H.264 decoder|decoder-video/x-h264, level=…"
        let caps = detail.splitn(5, '|').nth(4).and_then(|d| d.strip_prefix("decoder-")).unwrap_or("");
        Need { name: name.into(), caps: caps.into() }
    }
    /// Pictures and sound. Cameras add notes of their own to a file, and
    /// Blu-ray rips picture subtitles; missing those shouldn't stop a film.
    pub fn matters(&self) -> bool {
        self.caps.is_empty() || ["video/", "audio/", "image/"].iter().any(|k| self.caps.starts_with(k))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
    Text,
}

#[derive(Clone, Debug)]
pub struct Track {
    pub id: String,
    pub kind: Kind,
    pub label: String,
}

pub const SPEEDS: [f64; 8] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0];

type Listener = Box<dyn Fn(Event)>;

pub struct Player {
    pub pipe: gst::Element,
    watch: RefCell<Option<gst::bus::BusWatchGuard>>,
    listener: RefCell<Option<Listener>>,
    file: RefCell<Option<PathBuf>>,
    collection: RefCell<Option<gst::StreamCollection>>,
    selected: RefCell<Vec<String>>,
    decoders: Arc<Mutex<Vec<String>>>,
    missing: RefCell<Vec<Need>>,
    tags: RefCell<gst::TagList>,
    /// Subtitles inside files are always loaded, and shown or hidden by the
    /// overlay that draws them (docs/DECISIONS.md, 17).
    hide_text: Arc<AtomicBool>,
    overlays: Arc<Mutex<Vec<gst::glib::WeakRef<gst::Element>>>>,
    /// What the person asked for, whatever state GStreamer is in right now.
    playing: Cell<bool>,
    ready: Cell<bool>,
    rate: Cell<f64>,
    start_at: Cell<Option<gst::ClockTime>>,
    seeking: Cell<Option<(gst::ClockTime, Instant)>>,
    next_seek: Cell<Option<gst::ClockTime>>,
    /// When the file's tracks became known, and how often it was restarted.
    known: Cell<Option<Instant>>,
    retries: Cell<u32>,
    /// Where the file was, for when the pipeline can't say any more.
    last: Cell<gst::ClockTime>,
    use_card: Cell<bool>,
    /// The card already failed on this file.
    no_card: Cell<bool>,
    /// It stopped with an error. Play tries again.
    failed: Cell<bool>,
}

pub fn uri(path: &Path) -> Result<String, String> {
    let full = std::fs::canonicalize(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "It isn't there any more. Is the drive still connected?".to_string(),
        std::io::ErrorKind::PermissionDenied => "You aren't allowed to read this file.".to_string(),
        _ => e.to_string(),
    })?;
    glib::filename_to_uri(&full, None).map(|s| s.to_string()).map_err(|e| e.to_string())
}

fn channels(n: i32) -> String {
    match n {
        1 => "mono".into(),
        2 => "stereo".into(),
        6 => "5.1".into(),
        8 => "7.1".into(),
        n => format!("{n} channels"),
    }
}

fn track(s: &gst::Stream, number: usize) -> Option<Track> {
    let t = s.stream_type();
    let kind = if t.contains(gst::StreamType::VIDEO) {
        Kind::Video
    } else if t.contains(gst::StreamType::AUDIO) {
        Kind::Audio
    } else if t.contains(gst::StreamType::TEXT) {
        Kind::Text
    } else {
        return None;
    };
    let tags = s.tags().unwrap_or_default();
    let mut words = Vec::new();
    if let Some(l) = tags.get::<gst::tags::LanguageCode>().filter(|l| l.get() != "und") {
        let code = l.get().to_string();
        words.push(gst_tag::language_codes::language_name(&code).map(|n| n.to_string()).unwrap_or(code));
    }
    if let Some(l) = tags.get::<gst::tags::Title>() {
        words.push(l.get().to_string());
    }
    if words.is_empty() {
        words.push(format!("Track {number}"));
    }
    if kind == Kind::Audio {
        if let Some(c) = s.caps().and_then(|c| c.structure(0).and_then(|s| s.get::<i32>("channels").ok())) {
            words.push(channels(c));
        }
    }
    Some(Track { id: s.stream_id()?.to_string(), kind, label: words.join(", ") })
}

impl Player {
    /// `video` None plays without a picture (`--probe`, music).
    pub fn new(video: Option<&gst::Element>, audio: Option<&gst::Element>) -> Result<Rc<Player>, String> {
        let pipe = gst::ElementFactory::make("playbin3")
            .build()
            .map_err(|_| "GStreamer's player (playbin3) is missing. Reinstall gstreamer1-plugins-base.".to_string())?;
        if let Some(v) = video {
            pipe.set_property("video-sink", v);
        }
        if let Some(a) = audio {
            pipe.set_property("audio-sink", a);
        }
        let decoders = Arc::new(Mutex::new(Vec::new()));
        let seen = decoders.clone();
        let hide_text = Arc::new(AtomicBool::new(true));
        let overlays: Arc<Mutex<Vec<glib::WeakRef<gst::Element>>>> = Arc::default();
        let (hide, all) = (hide_text.clone(), overlays.clone());
        pipe.connect("deep-element-added", false, move |v| {
            if let Ok(el) = v[2].get::<gst::Element>() {
                if let Some(f) = el.factory() {
                    if f.name() == "subtitleoverlay" {
                        // GStreamer sets this back when it rearranges itself.
                        let h = hide.clone();
                        el.connect_notify(Some("silent"), move |e, _| {
                            let want = h.load(Ordering::Relaxed);
                            if e.property::<bool>("silent") != want {
                                e.set_property("silent", want);
                            }
                        });
                        el.set_property("silent", hide.load(Ordering::Relaxed));
                        if let Ok(mut a) = all.lock() {
                            a.retain(|w| w.upgrade().is_some());
                            a.push(el.downgrade());
                        }
                    }
                    if f.has_type(gst::ElementFactoryType::DECODER) && f.name() != "decodebin3" {
                        if let Ok(mut d) = seen.lock() {
                            d.push(f.name().to_string());
                        }
                    }
                }
            }
            None
        });
        let p = Rc::new(Player {
            pipe,
            watch: RefCell::new(None),
            listener: RefCell::new(None),
            file: RefCell::new(None),
            collection: RefCell::new(None),
            selected: RefCell::new(Vec::new()),
            decoders,
            missing: RefCell::new(Vec::new()),
            tags: RefCell::new(gst::TagList::new()),
            hide_text,
            overlays,
            playing: Cell::new(false),
            ready: Cell::new(false),
            rate: Cell::new(1.0),
            start_at: Cell::new(None),
            seeking: Cell::new(None),
            next_seek: Cell::new(None),
            known: Cell::new(None),
            retries: Cell::new(0),
            last: Cell::new(gst::ClockTime::ZERO),
            use_card: Cell::new(false),
            no_card: Cell::new(false),
            failed: Cell::new(false),
        });
        let weak = Rc::downgrade(&p);
        let guard = p
            .pipe
            .bus()
            .expect("a pipeline has a bus")
            .add_watch_local(move |_, m| {
                if let Some(p) = weak.upgrade() {
                    p.message(m);
                }
                glib::ControlFlow::Continue
            })
            .map_err(|e| e.to_string())?;
        *p.watch.borrow_mut() = Some(guard);
        let weak = Rc::downgrade(&p);
        glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
            let Some(p) = weak.upgrade() else { return glib::ControlFlow::Break };
            p.unstick();
            glib::ControlFlow::Continue
        });
        Ok(p)
    }

    pub fn listen(&self, f: impl Fn(Event) + 'static) {
        *self.listener.borrow_mut() = Some(Box::new(f));
    }

    fn tell(&self, e: Event) {
        if let Some(f) = &*self.listener.borrow() {
            f(e);
        }
    }

    /// GStreamer 1.26's decodebin3 now and then stops halfway through starting
    /// a file (seen about once in 600 starts on an overloaded computer). The
    /// tracks being known means data has arrived, so this isn't a slow disk.
    fn unstick(&self) {
        let stuck = !self.ready.get() && self.known.get().is_some_and(|t| t.elapsed().as_secs() >= 4);
        let (true, Some(f)) = (stuck, self.file()) else { return };
        let tries = self.retries.get();
        if tries >= 3 {
            self.stop();
            return self.tell(Event::Error("It stops while loading. The file may be damaged.".into()));
        }
        eprintln!("phosphor-watch: loading stalled, trying again");
        let _ = self.load(&f, self.start_at.get(), self.playing.get());
        self.retries.set(tries + 1);
    }

    /// May files be decoded on the graphics card? Counts from the next `open`.
    pub fn set_use_card(&self, on: bool) {
        self.use_card.set(on);
    }

    /// A file somebody chose, as opposed to `load`'s fresh tries at the same one.
    pub fn open(&self, file: &Path, at: Option<gst::ClockTime>, play: bool) -> Result<(), String> {
        self.no_card.set(false);
        crate::formats::prefer_card(self.use_card.get());
        self.load(file, at, play)
    }

    fn load(&self, file: &Path, at: Option<gst::ClockTime>, play: bool) -> Result<(), String> {
        let u = uri(file)?;
        self.stop();
        *self.file.borrow_mut() = Some(file.to_path_buf());
        self.start_at.set(at);
        self.last.set(at.unwrap_or(gst::ClockTime::ZERO));
        self.failed.set(false);
        self.playing.set(play);
        self.pipe.set_property("uri", &u);
        // Keeps voices at their own pitch when the speed changes. A new one
        // each time: stopping it frees its buffer but not its count of what's
        // in there, and the next file then crashes (docs/DECISIONS.md, 21).
        if let Ok(s) = gst::ElementFactory::make("scaletempo").build() {
            self.pipe.set_property("audio-filter", &s);
        }
        if self.pipe.set_state(gst::State::Paused).is_err() {
            // The reason follows on the bus.
            self.playing.set(false);
        }
        Ok(())
    }

    pub fn stop(&self) {
        let _ = self.pipe.set_state(gst::State::Null);
        // Messages still queued from the last file mustn't reach the next one.
        if let Some(b) = self.pipe.bus() {
            b.set_flushing(true);
            b.set_flushing(false);
        }
        *self.file.borrow_mut() = None;
        *self.collection.borrow_mut() = None;
        self.selected.borrow_mut().clear();
        self.missing.borrow_mut().clear();
        *self.tags.borrow_mut() = gst::TagList::new();
        if let Ok(mut d) = self.decoders.lock() {
            d.clear();
        }
        self.playing.set(false);
        self.ready.set(false);
        self.seeking.set(None);
        self.next_seek.set(None);
        self.known.set(None);
        self.retries.set(0);
    }

    pub fn file(&self) -> Option<PathBuf> {
        self.file.borrow().clone()
    }
    pub fn is_playing(&self) -> bool {
        self.playing.get()
    }
    pub fn is_ready(&self) -> bool {
        self.ready.get()
    }

    pub fn set_playing(&self, on: bool) {
        if self.file.borrow().is_none() {
            return;
        }
        if on && self.failed.get() {
            let (file, at) = (self.file(), self.last.get());
            if let Err(e) = self.open(&file.unwrap_or_default(), Some(at), true) {
                return self.tell(Event::Error(e));
            }
        }
        self.playing.set(on);
        if self.ready.get() {
            let _ = self.pipe.set_state(if on { gst::State::Playing } else { gst::State::Paused });
        }
        self.tell(Event::State(on));
    }

    pub fn position(&self) -> gst::ClockTime {
        // While a jump is under way, where it's going is the honest answer.
        if let Some(t) = self.next_seek.get() {
            return t;
        }
        // Some files never confirm a jump; after a moment the real place counts.
        if let Some((t, since)) = self.seeking.get() {
            if since.elapsed().as_secs() < 5 {
                return t;
            }
        }
        if self.ready.get() {
            if let Some(t) = self.pipe.query_position() {
                self.last.set(t);
            }
        }
        self.last.get()
    }

    pub fn length(&self) -> Option<gst::ClockTime> {
        self.pipe.query_duration()
    }

    /// One jump at a time: dragging the bar asks for dozens a second, and
    /// only the last one matters.
    pub fn seek(&self, to: gst::ClockTime) {
        if !self.ready.get() {
            return;
        }
        let to = self.length().map_or(to, |l| to.min(l));
        if self.seeking.get().is_some_and(|(_, since)| since.elapsed().as_secs() < 5) {
            self.next_seek.set(Some(to));
            return;
        }
        self.next_seek.set(None);
        self.seeking.set(Some((to, Instant::now())));
        let ok = self.pipe.seek(
            self.rate.get(),
            gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
            gst::SeekType::Set,
            to,
            // To the end, also for recordings that don't say how long they are.
            gst::SeekType::Set,
            gst::ClockTime::NONE,
        );
        if ok.is_err() {
            self.seeking.set(None);
        }
    }

    pub fn skip(&self, seconds: i64) {
        let now = self.position();
        let d = gst::ClockTime::from_seconds(seconds.unsigned_abs());
        self.seek(if seconds < 0 { now.saturating_sub(d) } else { now + d });
    }

    pub fn step(&self) {
        if self.ready.get() {
            self.set_playing(false);
            self.pipe.send_event(gst::event::Step::new(gst::format::Buffers::ONE, 1.0, true, false));
        }
    }

    pub fn rate(&self) -> f64 {
        self.rate.get()
    }
    pub fn set_rate(&self, r: f64) {
        self.rate.set(r);
        self.seek(self.position());
    }

    pub fn set_volume(&self, v: f64) {
        // The slider is what the ear hears; GStreamer wants the raw factor.
        self.pipe.set_property("volume", v * v * v);
    }
    pub fn set_muted(&self, m: bool) {
        self.pipe.set_property("mute", m);
    }
    pub fn set_subtitle_font(&self, font: &str) {
        self.pipe.set_property("subtitle-font-desc", font);
    }

    pub fn tracks(&self) -> Vec<Track> {
        let c = self.collection.borrow();
        let Some(c) = &*c else { return Vec::new() };
        let mut n = [0usize; 3];
        c.iter()
            .filter_map(|s| {
                let mut t = track(&s, 0)?;
                let i = t.kind as usize;
                n[i] += 1;
                if t.label.starts_with("Track 0") {
                    t.label = t.label.replacen("Track 0", &format!("Track {}", n[i]), 1);
                }
                Some(t)
            })
            .collect()
    }

    pub fn current(&self, kind: Kind) -> Option<String> {
        if kind == Kind::Text && self.hide_text.load(Ordering::Relaxed) {
            return None;
        }
        let sel = self.selected.borrow();
        self.tracks().into_iter().find(|t| t.kind == kind && sel.contains(&t.id)).map(|t| t.id)
    }

    pub fn show_subtitles(&self, on: bool) {
        self.hide_text.store(!on, Ordering::Relaxed);
        if let Ok(all) = self.overlays.lock() {
            for o in all.iter().filter_map(|w| w.upgrade()) {
                o.set_property("silent", !on);
            }
        }
    }

    /// `id` None hides that kind (subtitles).
    pub fn choose(&self, kind: Kind, id: Option<&str>) {
        if kind == Kind::Text {
            self.show_subtitles(id.is_some());
        }
        let Some(id) = id else { return self.tell(Event::Tracks) };
        if self.selected.borrow().iter().any(|s| s == id) {
            return self.tell(Event::Tracks);
        }
        let tracks = self.tracks();
        let mut ids: Vec<String> =
            self.selected.borrow().iter().filter(|s| !tracks.iter().any(|t| t.kind == kind && t.id == **s)).cloned().collect();
        ids.push(id.to_string());
        self.select(ids);
    }

    fn select(&self, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        // Remembered until GStreamer reports it, so a second choice made
        // straight after builds on this one.
        self.pipe.send_event(gst::event::SelectStreams::new(ids.iter().map(|s| s.as_str())));
        *self.selected.borrow_mut() = ids;
        self.tell(Event::Tracks);
    }

    pub fn title(&self) -> Option<String> {
        let t = self.tags.borrow();
        let title = t.get::<gst::tags::Title>()?.get().to_string();
        Some(match t.get::<gst::tags::Artist>() {
            Some(a) => format!("{} — {title}", a.get()),
            None => title,
        })
    }

    pub fn has_video(&self) -> bool {
        self.tracks().iter().any(|t| t.kind == Kind::Video)
    }

    /// Decoders in use, by GStreamer's names.
    pub fn decoders(&self) -> Vec<String> {
        self.decoders.lock().map(|d| d.clone()).unwrap_or_default()
    }

    /// "Video: H.264, 1920 × 1080, 23.98 fps" and so on, for the details window.
    pub fn details(&self) -> Vec<(String, String)> {
        let c = self.collection.borrow();
        let Some(c) = &*c else { return Vec::new() };
        let sel = self.selected.borrow();
        c.iter()
            .filter(|s| s.stream_id().is_some_and(|i| sel.contains(&i.to_string())))
            .filter_map(|s| {
                let t = track(&s, 1)?;
                let caps = s.caps()?;
                let mut words = vec![gst_pbutils::pb_utils_get_codec_description(&caps).to_string()];
                if let Some(st) = caps.structure(0) {
                    if let (Ok(w), Ok(h)) = (st.get::<i32>("width"), st.get::<i32>("height")) {
                        words.push(format!("{w} × {h}"));
                    }
                    if let Ok(f) = st.get::<gst::Fraction>("framerate") {
                        if f.numer() > 0 {
                            words.push(format!("{:.2} fps", f.numer() as f64 / f.denom() as f64));
                        }
                    }
                    if let Ok(r) = st.get::<i32>("rate") {
                        words.push(format!("{:.1} kHz", r as f64 / 1000.0));
                    }
                    if let Ok(n) = st.get::<i32>("channels") {
                        words.push(channels(n));
                    }
                }
                let what = match t.kind {
                    Kind::Video => "Picture",
                    Kind::Audio => "Sound",
                    Kind::Text => "Subtitles",
                };
                Some((what.to_string(), words.join(", ")))
            })
            .collect()
    }

    /// GStreamer gives up at the first track it can't play, and may not have
    /// got to the other one yet. Look at that one too, so that nobody installs
    /// the sound's codec only to learn about the picture's.
    fn all_missing(&self) -> Vec<Need> {
        let mut miss = self.missing.borrow().clone();
        if miss.is_empty() {
            return miss;
        }
        let Some(c) = self.collection.borrow().clone() else { return miss };
        for kind in [gst::StreamType::VIDEO, gst::StreamType::AUDIO] {
            let Some(caps) = c.iter().find(|s| s.stream_type().contains(kind)).and_then(|s| s.caps()) else { continue };
            let Some(name) = caps.structure(0).map(|s| s.name().to_string()) else { continue };
            let told = miss.iter().any(|n| n.caps.split(',').next() == Some(name.as_str()));
            if !told && !name.ends_with("/x-raw") && !crate::formats::playable(&caps) {
                let mut words = gst_pbutils::pb_utils_get_decoder_description(&caps).to_string();
                if words.is_empty() {
                    words = name;
                }
                miss.push(Need { name: words, caps: caps.to_string() });
            }
        }
        miss
    }

    fn message(&self, m: &gst::Message) {
        use gst::MessageView::*;
        let ours = m.src().is_some_and(|s| *s == self.pipe);
        match m.view() {
            StreamCollection(c) => {
                // GStreamer has already chosen the first of each kind. Choosing
                // again here, while the file starts, can stall it for good.
                *self.collection.borrow_mut() = Some(c.stream_collection());
                if self.known.get().is_none() {
                    self.known.set(Some(Instant::now()));
                }
                self.tell(Event::Tracks);
            }
            StreamsSelected(s) => {
                *self.selected.borrow_mut() = s.streams().filter_map(|s| s.stream_id()).map(|i| i.to_string()).collect();
                self.tell(Event::Tracks);
            }
            Element(e) => {
                if let Ok(mp) = gst_pbutils::MissingPluginMessage::parse(m) {
                    let n = Need::new(&mp.description(), &mp.installer_detail());
                    let new = !self.missing.borrow().iter().any(|m| m.name == n.name);
                    if new {
                        self.missing.borrow_mut().push(n.clone());
                        // Found only after the start, as TV recordings do.
                        if self.ready.get() {
                            self.tell(Event::Missing(vec![n]));
                        }
                    }
                }
                let _ = e;
            }
            AsyncDone(_) if ours => {
                if !self.ready.get() {
                    self.ready.set(true);
                    if let Some(t) = self.start_at.take() {
                        self.seek(t);
                    } else if self.rate.get() != 1.0 {
                        self.seek(gst::ClockTime::ZERO);
                    }
                    if self.playing.get() {
                        let _ = self.pipe.set_state(gst::State::Playing);
                    }
                    self.tell(Event::Ready);
                    self.tell(Event::State(self.playing.get()));
                    let miss = self.missing.borrow().clone();
                    if !miss.is_empty() {
                        self.tell(Event::Missing(miss));
                    }
                } else {
                    self.seeking.set(None);
                    if let Some(t) = self.next_seek.take() {
                        self.seek(t);
                    }
                }
            }
            Tag(t) => {
                let new = t.tags();
                // "Commentary" is the name of a sound track, not of the film.
                if new.scope() == gst::TagScope::Stream && self.has_video() {
                    return;
                }
                let merged = self.tags.borrow().merge(&new, gst::TagMergeMode::Replace);
                *self.tags.borrow_mut() = merged;
                self.tell(Event::Title);
            }
            Eos(_) => {
                self.playing.set(false);
                self.tell(Event::End);
            }
            Error(e) => {
                let at = self.position();
                let miss = self.all_missing();
                let text = e.error().to_string();
                eprintln!("phosphor-watch: {text} ({:?})", e.debug());
                let card = self.decoders().iter().any(|d| crate::formats::is_card(d));
                if miss.is_empty() && card && self.use_card.get() && !self.no_card.replace(true) {
                    // The card said yes and then couldn't. Same file, same
                    // place, processor. The card stays out of it until another
                    // file is opened: decoders are picked later, not in load().
                    crate::formats::prefer_card(false);
                    if let Some(f) = self.file() {
                        if self.load(&f, Some(at), self.playing.get()).is_ok() {
                            return self.tell(Event::NoCard);
                        }
                    }
                }
                self.playing.set(false);
                let _ = self.pipe.set_state(gst::State::Null);
                // One broken file often reports several errors; one is enough.
                if let Some(b) = self.pipe.bus() {
                    b.set_flushing(true);
                    b.set_flushing(false);
                }
                self.ready.set(false);
                self.seeking.set(None);
                self.next_seek.set(None);
                self.last.set(at);
                self.failed.set(true);
                self.known.set(None);
                self.tell(Event::State(false));
                if miss.is_empty() {
                    self.tell(Event::Error(text));
                } else {
                    self.tell(Event::Missing(miss));
                }
            }
            _ => {}
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.pipe.set_state(gst::State::Null);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gst::subclass::prelude::*;

    /// A graphics card decoder that takes the job and then can't do it.
    #[derive(Default)]
    pub struct Broken;
    #[glib::object_subclass]
    impl ObjectSubclass for Broken {
        const NAME: &'static str = "WatchTestBrokenCard";
        type Type = BrokenCard;
        type ParentType = gst::Element;
        fn with_class(_: &Self::Class) -> Self {
            Broken
        }
    }
    impl ObjectImpl for Broken {
        fn constructed(&self) {
            self.parent_constructed();
            let o = self.obj();
            let sink = gst::Pad::builder_from_template(&o.pad_template("sink").unwrap())
                .chain_function(|_, parent, _| {
                    if let Some(e) = parent.and_then(|p| p.downcast_ref::<gst::Element>()) {
                        gst::element_error!(e, gst::StreamError::Decode, ("the card gave up"));
                    }
                    Err(gst::FlowError::Error)
                })
                .build();
            o.add_pad(&sink).unwrap();
            o.add_pad(&gst::Pad::from_template(&o.pad_template("src").unwrap())).unwrap();
        }
    }
    impl GstObjectImpl for Broken {}
    impl ElementImpl for Broken {
        fn metadata() -> Option<&'static gst::subclass::ElementMetadata> {
            static M: std::sync::LazyLock<gst::subclass::ElementMetadata> = std::sync::LazyLock::new(|| {
                gst::subclass::ElementMetadata::new("Broken", "Codec/Decoder/Video/Hardware", "Fails", "Watch")
            });
            Some(&M)
        }
        fn pad_templates() -> &'static [gst::PadTemplate] {
            static T: std::sync::LazyLock<Vec<gst::PadTemplate>> = std::sync::LazyLock::new(|| {
                let t = |n, d, c| gst::PadTemplate::new(n, d, gst::PadPresence::Always, &gst::Caps::new_empty_simple(c)).unwrap();
                vec![t("sink", gst::PadDirection::Sink, "video/x-vp8"), t("src", gst::PadDirection::Src, "video/x-raw")]
            });
            &T
        }
    }
    glib::wrapper! {
        pub struct BrokenCard(ObjectSubclass<Broken>) @extends gst::Element, gst::Object;
    }

    fn until(what: impl Fn() -> bool) {
        let end = Instant::now() + std::time::Duration::from_secs(20);
        while !what() {
            assert!(Instant::now() < end, "took too long");
            glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// One test, because GStreamer's messages belong to one thread.
    #[test]
    fn plays() {
        a_failing_card_hands_over_to_the_processor();
        the_next_file_at_another_speed();
    }

    fn a_failing_card_hands_over_to_the_processor() {
        gst::init().unwrap();
        if gst::ElementFactory::find("vp8enc").is_none() || gst::ElementFactory::find("vp8dec").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let film = dir.path().join("film.webm");
        let make = gst::parse::launch(&format!(
            "videotestsrc num-buffers=90 ! video/x-raw,width=64,height=48,framerate=15/1 ! vp8enc deadline=1 keyframe-max-dist=15 ! webmmux ! filesink location={}",
            film.display()
        ))
        .unwrap();
        make.set_state(gst::State::Playing).unwrap();
        make.bus().unwrap().timed_pop_filtered(gst::ClockTime::from_seconds(20), &[gst::MessageType::Eos]).expect("made a film");
        make.set_state(gst::State::Null).unwrap();

        gst::Element::register(None, "vawatchvp8dec", gst::Rank::NONE, BrokenCard::static_type()).unwrap();
        let sink = || gst::ElementFactory::make("fakesink").property("sync", true).build().unwrap();
        let p = Player::new(Some(&sink()), Some(&sink())).unwrap();
        let heard = Rc::new(RefCell::new(Vec::new()));
        let h = heard.clone();
        p.listen(move |e| match e {
            Event::NoCard => h.borrow_mut().push("no card".to_string()),
            Event::Error(e) => h.borrow_mut().push(e),
            _ => {}
        });
        p.set_use_card(true);
        for _ in 0..2 {
            // Also the second time: every file gets its own try on the card.
            heard.borrow_mut().clear();
            p.open(&film, Some(gst::ClockTime::from_seconds(3)), false).unwrap();
            until(|| p.is_ready() || heard.borrow().len() > 1);
            assert_eq!(*heard.borrow(), ["no card"]);
            assert!(p.decoders().iter().any(|d| d == "vp8dec"), "{:?}", p.decoders());
            assert!(!p.is_playing(), "it was opened paused and stays paused");
            until(|| p.position().mseconds().abs_diff(3000) < 200);
        }
        // Without the card nothing fails at all.
        heard.borrow_mut().clear();
        p.set_use_card(false);
        p.open(&film, None, true).unwrap();
        until(|| p.is_ready());
        assert!(heard.borrow().is_empty());

        // A jump goes there, and Play starts a file again that had failed.
        p.seek(gst::ClockTime::from_seconds(4));
        assert_eq!(p.position().seconds(), 4);
        until(|| p.position().mseconds() > 4100);
        std::fs::remove_file(&film).unwrap();
        assert!(p.open(&film, None, true).is_err());
    }

    fn the_next_file_at_another_speed() {
        gst::init().unwrap();
        if ["wavenc", "scaletempo", "audiotestsrc"].iter().any(|e| gst::ElementFactory::find(e).is_none()) {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let files: Vec<_> = [("S16LE", 48000, 2), ("F32LE", 44100, 1), ("S16LE", 8000, 1)]
            .iter()
            .enumerate()
            .map(|(i, (f, r, c))| {
                let to = dir.path().join(format!("{i}.wav"));
                let make = gst::parse::launch(&format!(
                    "audiotestsrc num-buffers=300 ! audio/x-raw,format={f},rate={r},channels={c} ! wavenc ! filesink location={}",
                    to.display()
                ))
                .unwrap();
                make.set_state(gst::State::Playing).unwrap();
                make.bus().unwrap().timed_pop_filtered(gst::ClockTime::from_seconds(20), &[gst::MessageType::Eos]).unwrap();
                make.set_state(gst::State::Null).unwrap();
                to
            })
            .collect();
        let sink = || gst::ElementFactory::make("fakesink").property("sync", true).build().unwrap();
        let p = Player::new(Some(&sink()), Some(&sink())).unwrap();
        for i in 0..24 {
            p.open(&files[i % 3], None, true).unwrap();
            until(|| p.is_ready());
            p.set_rate(if i % 2 == 0 { 1.5 } else { 0.5 });
            let start = p.position();
            until(|| p.position() > start + gst::ClockTime::from_mseconds(100));
        }
    }
}
