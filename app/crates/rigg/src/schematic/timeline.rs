//! Tidslinja under skjemaet: bryteren Sanntid/Historikk, vinduet, avspilling,
//! grafen med CPU- og GPU-last som kan skrubbes, og toppene i vinduet.
//!
//! Tidslinja eier stillingen og avspillingen. Siden får vite om endringer
//! gjennom [`Events`]. Avspillingen går på en tidtaker som bare finnes mens
//! den spiller, og stoppes av siden i `hide()` og `window_hidden(true)`.

use super::replay::{self, Peak, Track};
use super::text;
use crate::state::App;
use crate::widgets::chart::{Cols, alpha, math, utc_offset, window_label};
use crate::widgets::{Icon, Painter, Seg, button, class, hbox, label, set_text, tip, vbox};
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, pango};
use rigg_core::fmt as F;
use rigg_core::{sensor_key, tr, trf};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Plassen til «CPU» og «GPU» til venstre for grafen.
const GUTTER: f32 = 38.0;
const RIGHT: f32 = 10.0;
/// Høyden på markørene over grafen, grafen og klokkeslettene under.
const FLAGS: f32 = 18.0;
const GRAPH: f32 = 34.0;
const AXIS: f32 = 16.0;
/// Så nær en markør må et klikk være (px).
const FLAG_HIT: f32 = 9.0;
/// Hvor ofte avspillingen flytter seg (ms).
const TICK_MS: u64 = 100;

struct Colors {
    grid: gdk::RGBA,
    border: gdk::RGBA,
    muted: gdk::RGBA,
    text: gdk::RGBA,
    hatch: gdk::RGBA,
    card: gdk::RGBA,
    accent: gdk::RGBA,
    cpu: gdk::RGBA,
    gpu: gdk::RGBA,
}

#[derive(Clone, Default)]
struct BarData {
    from: i64,
    to: i64,
    step: i64,
    cpu: Vec<(i64, f64)>,
    gpu: Vec<(i64, f64)>,
    gaps: Vec<(i64, i64)>,
    peaks: Vec<Peak>,
}

type SeekSlot = RefCell<Option<Box<dyn Fn(i64)>>>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct TrackBar {
        pub(super) data: RefCell<BarData>,
        pub(super) cursor: Cell<i64>,
        pub(super) colors: RefCell<Option<Colors>>,
        pub(super) on_seek: SeekSlot,
        /// Trykket startet på en markør; draget flytter ikke stillingen.
        pub(super) on_flag: Cell<bool>,
        pub(super) start_x: Cell<f64>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for TrackBar {
        const NAME: &'static str = "RiggTimeline";
        type Type = super::TrackBar;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_css_name("timeline");
            klass.set_accessible_role(gtk::AccessibleRole::Slider);
        }
    }

    impl ObjectImpl for TrackBar {}

    impl WidgetImpl for TrackBar {
        fn measure(&self, o: gtk::Orientation, _f: i32) -> (i32, i32, i32, i32) {
            match o {
                gtk::Orientation::Horizontal => (200, 600, -1, -1),
                _ => {
                    let h = (FLAGS + GRAPH + AXIS) as i32;
                    (h, h, -1, -1)
                }
            }
        }

        fn snapshot(&self, s: &gtk::Snapshot) {
            self.obj().draw(s);
        }
    }
}

glib::wrapper! {
    /// Grafen med markørene og stillingen. Dra for å skrubbe.
    pub struct TrackBar(ObjectSubclass<imp::TrackBar>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::AccessibleRange;
}

/// Plassen til markørene: rett over tidspunktet, men aldri oppå hverandre.
/// `xs` er i tidsrekkefølge; svaret har samme rekkefølge.
fn spread(xs: &[f32], gap: f32, lo: f32, hi: f32) -> Vec<f32> {
    let mut out: Vec<f32> = xs.to_vec();
    for i in 1..out.len() {
        out[i] = out[i].max(out[i - 1] + gap);
    }
    // Skyv tilbake fra høyre kant.
    let mut limit = hi;
    for x in out.iter_mut().rev() {
        *x = x.min(limit).max(lo);
        limit = *x - gap;
    }
    out
}

impl TrackBar {
    fn new(app: &App) -> TrackBar {
        let b: TrackBar = glib::Object::new();
        b.set_hexpand(true);
        b.set_focusable(true);
        b.set_cursor_from_name(Some("pointer"));
        b.update_property(&[gtk::accessible::Property::Label(tr!("Tidspunkt i historikken"))]);
        b.retheme(app);

        let drag = gtk::GestureDrag::new();
        let w = b.downgrade();
        drag.connect_drag_begin(move |_, x, y| {
            let Some(b) = w.upgrade() else { return };
            b.grab_focus();
            b.imp().start_x.set(x);
            let flag = b.flag_at(x as f32, y as f32);
            b.imp().on_flag.set(flag.is_some());
            b.seek(flag.unwrap_or_else(|| b.time_at(x as f32)));
        });
        let w = b.downgrade();
        drag.connect_drag_update(move |_, dx, _| {
            let Some(b) = w.upgrade() else { return };
            if !b.imp().on_flag.get() {
                b.seek(b.time_at((b.imp().start_x.get() + dx) as f32));
            }
        });
        b.add_controller(drag);

        let keys = gtk::EventControllerKey::new();
        let w = b.downgrade();
        keys.connect_key_pressed(move |_, key, _, m| {
            use gdk::Key as K;
            let Some(b) = w.upgrade() else { return glib::Propagation::Proceed };
            if m.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK) {
                return glib::Propagation::Proceed;
            }
            let (from, to, step) = {
                let d = b.imp().data.borrow();
                (d.from, d.to, d.step.max(1))
            };
            let far = ((to - from) / 24).max(step);
            let by = if m.contains(gdk::ModifierType::SHIFT_MASK) { step * 10 } else { step };
            let t = b.imp().cursor.get();
            let next = match key {
                K::Left | K::Down | K::KP_Left => t - by,
                K::Right | K::Up | K::KP_Right => t + by,
                K::Page_Up => t + far,
                K::Page_Down => t - far,
                K::Home => from,
                K::End => to,
                _ => return glib::Propagation::Proceed,
            };
            b.seek(next);
            glib::Propagation::Stop
        });
        b.add_controller(keys);
        b.connect_has_focus_notify(|b| b.queue_draw());
        b
    }

    fn retheme(&self, app: &App) {
        let c = |t: &str| crate::theme::rgba(app, t);
        *self.imp().colors.borrow_mut() = Some(Colors {
            grid: c("--grid"),
            border: c("--border"),
            muted: c("--muted"),
            text: c("--text"),
            hatch: c("--track"),
            card: c("--card"),
            accent: c("--accent"),
            cpu: c("--c-load"),
            gpu: c("--c-memctl"),
        });
        self.queue_draw();
    }

    fn seek(&self, t: i64) {
        let (from, to) = {
            let d = self.imp().data.borrow();
            (d.from, d.to)
        };
        if to <= from {
            return;
        }
        if let Some(f) = self.imp().on_seek.borrow().as_ref() {
            f(t.clamp(from, to));
        }
    }

    fn set_cursor_time(&self, t: i64, spoken: &str) {
        self.imp().cursor.set(t);
        let d = self.imp().data.borrow();
        self.update_property(&[
            gtk::accessible::Property::ValueMin(d.from as f64 / 1000.0),
            gtk::accessible::Property::ValueMax(d.to as f64 / 1000.0),
            gtk::accessible::Property::ValueNow(t as f64 / 1000.0),
            gtk::accessible::Property::ValueText(spoken),
        ]);
        self.queue_draw();
    }

    fn plot(&self) -> (f32, f32) {
        (GUTTER, (self.width() as f32 - RIGHT).max(GUTTER + 10.0))
    }

    fn x_of(&self, t: i64) -> f32 {
        let d = self.imp().data.borrow();
        let (x0, x1) = self.plot();
        x0 + (x1 - x0) * ((t - d.from) as f64 / (d.to - d.from).max(1) as f64).clamp(0.0, 1.0) as f32
    }

    fn time_at(&self, x: f32) -> i64 {
        let d = self.imp().data.borrow();
        let (x0, x1) = self.plot();
        d.from + (((x - x0) / (x1 - x0)).clamp(0.0, 1.0) as f64 * (d.to - d.from) as f64) as i64
    }

    /// Markørene: (nummer, tidspunkt, x-plassen til merket), i tidsrekkefølge.
    fn flags(&self) -> Vec<(usize, i64, f32)> {
        let mut v: Vec<(usize, i64)> = self.imp().data.borrow().peaks.iter().enumerate().map(|(i, p)| (i + 1, p.t)).collect();
        v.sort_by_key(|p| p.1);
        let (x0, x1) = self.plot();
        let xs = spread(&v.iter().map(|p| self.x_of(p.1)).collect::<Vec<_>>(), 16.0, x0 + 7.0, x1 - 7.0);
        v.into_iter().zip(xs).map(|((n, t), x)| (n, t, x)).collect()
    }

    fn flag_at(&self, x: f32, y: f32) -> Option<i64> {
        if y > FLAGS {
            return None;
        }
        self.flags().into_iter().map(|(_, t, fx)| (t, (fx - x).abs())).filter(|f| f.1 <= FLAG_HIT).min_by(|a, b| a.1.total_cmp(&b.1)).map(|f| f.0)
    }

    fn text(&self, t: &str, px: f64, bold: bool) -> pango::Layout {
        let l = self.create_pango_layout(Some(t));
        let mut fd = self.pango_context().font_description().unwrap_or_default();
        fd.set_absolute_size(px * pango::SCALE as f64);
        if bold {
            fd.set_weight(pango::Weight::Semibold);
        }
        l.set_font_description(Some(&fd));
        l
    }

    fn draw(&self, s: &gtk::Snapshot) {
        let imp = self.imp();
        let colors = imp.colors.borrow();
        let Some(c) = colors.as_ref() else { return };
        let (w, h) = (self.width() as f32, self.height() as f32);
        let (x0, x1) = self.plot();
        let (top, bottom) = (FLAGS, FLAGS + GRAPH);
        let put = |l: &pango::Layout, x: f32, y: f32, color: &gdk::RGBA| {
            s.save();
            s.translate(&graphene::Point::new(x.round(), y.round()));
            s.append_layout(l, color);
            s.restore();
        };
        let fill = |x: f32, y: f32, w: f32, h: f32, color: &gdk::RGBA| s.append_color(color, &graphene::Rect::new(x.round(), y.round(), w, h));
        fill(x0, top, x1 - x0, 1.0, &c.grid);
        fill(x0, ((top + bottom) / 2.0).round(), x1 - x0, 1.0, &c.grid);
        let d = imp.data.borrow();
        for (a, b) in &d.gaps {
            let (a, b) = (self.x_of(*a), self.x_of(*b));
            fill(a, top, (b - a).max(1.0).round(), GRAPH, &c.hatch);
        }
        let p = Painter::new(s, &graphene::Rect::new(0.0, 0.0, w, h));
        for (serie, color, area) in [(&d.cpu, &c.cpu, true), (&d.gpu, &c.gpu, false)] {
            for run in runs(serie, d.step * 3) {
                let pts: Vec<(f32, f32)> = thin(run, |t| self.x_of(t)).into_iter().map(|(x, v)| (x, bottom - 1.0 - (v / 100.0).clamp(0.0, 1.0) as f32 * (GRAPH - 2.0))).collect();
                let (Some(first), Some(last)) = (pts.first().copied(), pts.last().copied()) else { continue };
                if area {
                    p.fill(pts.iter().copied().chain([(last.0, bottom), (first.0, bottom)]), &alpha(*color, 0.22));
                }
                p.stroke(pts, 1.0, true, None, color);
            }
        }
        drop(p);
        fill(x0, bottom, x1 - x0, 1.0, &c.border);
        put(&self.text("CPU", 10.5, true), 8.0, top + 2.0, &c.cpu);
        put(&self.text("GPU", 10.5, true), 8.0, top + 18.0, &c.gpu);
        for t in math::clock_ticks(d.from, d.to, x1 - x0, utc_offset(d.to)) {
            let x = self.x_of(t.t);
            fill(x, bottom, 1.0, 3.0, &c.muted);
            let l = self.text(&t.label, 10.5, false);
            let lw = l.pixel_size().0 as f32;
            if x + lw / 2.0 <= w && x - lw / 2.0 >= 0.0 {
                put(&l, x - lw / 2.0, bottom + 3.0, &c.muted);
            }
        }
        drop(d);
        for (n, t, fx) in self.flags() {
            let x = self.x_of(t);
            fill(x, FLAGS - 3.0, 1.0, GRAPH + 3.0, &alpha(c.text, 0.45));
            let r = gtk::gsk::RoundedRect::from_rect(graphene::Rect::new(fx.round() - 7.0, 1.0, 14.0, 14.0), 3.0);
            s.push_rounded_clip(&r);
            s.append_color(&c.text, r.bounds());
            s.pop();
            let l = self.text(&n.to_string(), 10.0, true);
            let (lw, lh) = l.pixel_size();
            put(&l, fx - lw as f32 / 2.0, 8.0 - lh as f32 / 2.0, &c.card);
        }
        // Stillingen.
        let x = self.x_of(imp.cursor.get()).round();
        fill(x - 1.0, top - 1.0, 2.0, GRAPH + 4.0, &c.accent);
        fill(x - 4.0, bottom - 2.0, 9.0, 7.0, &c.accent);
        if self.has_focus() {
            fill(x0, h - 1.0, x1 - x0, 1.0, &c.accent);
        }
    }
}

/// Deler en serie i sammenhengende stykker (hull brytes).
fn runs(s: &[(i64, f64)], gap: i64) -> Vec<&[(i64, f64)]> {
    let mut out = Vec::new();
    let mut a = 0;
    for i in 1..=s.len() {
        if i == s.len() || s[i].0 - s[i - 1].0 > gap {
            out.push(&s[a..i]);
            a = i;
        }
    }
    out
}

/// Høyst ett punkt per piksel: det høyeste, så korte topper synes.
fn thin(s: &[(i64, f64)], x_of: impl Fn(i64) -> f32) -> Vec<(f32, f64)> {
    let mut out: Vec<(f32, f64)> = Vec::new();
    for (t, v) in s {
        let x = x_of(*t).round();
        match out.last_mut() {
            Some(l) if l.0 == x => l.1 = l.1.max(*v),
            _ => out.push((x, *v)),
        }
    }
    out
}

type Slot<T> = RefCell<Option<Box<dyn Fn(T)>>>;

/// Det siden hører på.
#[derive(Default)]
pub struct Events {
    /// Historikk er slått på eller av.
    pub mode: Slot<bool>,
    /// Vinduet (sekunder) er byttet.
    pub window: Slot<i64>,
    /// Markøren er flyttet i samme opptak. Sender forrige tidspunkt (ms).
    pub cursor: Slot<i64>,
}

pub struct Timeline {
    pub root: gtk::Box,
    pub events: Events,
    mode: Seg,
    windows: Seg,
    replay_box: gtk::Box,
    play: gtk::Button,
    play_icon: Icon,
    clock: gtk::Label,
    bar: TrackBar,
    body: gtk::Box,
    chips: Cols,
    note: gtk::Label,
    track: RefCell<Option<Rc<Track>>>,
    cursor: Cell<f64>,
    speed: Cell<u32>,
    timer: RefCell<Option<glib::SourceId>>,
    last_tick: Cell<i64>,
}

fn emit<T>(s: &Slot<T>, v: T) {
    if let Some(f) = s.borrow().as_ref() {
        f(v);
    }
}

/// «03:12», eller «i går 03:12» når det ikke er i dag.
pub fn stamp(t: i64, now: i64) -> String {
    let off = utc_offset(t);
    let day = |ms: i64| (ms / 1000 + off).div_euclid(86_400);
    if day(t) == day(now) { F::time(crate::app::local_time(t), false) } else { math::when(t, now, off, false) }
}

impl Timeline {
    pub fn new(app: &Rc<App>, window: i64) -> Rc<Timeline> {
        let root = vbox(6, &["sk-time"]);
        let controls = Cols::new(&[1.0, 1.0], 8, 0);
        controls.set_fit_natural(1);
        controls.set_row_gap(6);
        let left = hbox(8, &[]);
        let mode = Seg::new(&[("live", live_label()), ("replay", history_label())], "live", tr!("Kilde for skjemaet")).small();
        left.append(&mode.root);
        let labels: Vec<(String, String)> = replay::WINDOWS.iter().map(|s| (s.to_string(), window_label(*s))).collect();
        let opts: Vec<(&str, &str)> = labels.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let windows = Seg::new(&opts, &window.to_string(), tr!("Tidsvindu i historikken")).small();
        left.append(&windows.root);
        controls.append(&left);

        let replay_box = hbox(8, &[]);
        let play = button(None, None, &["sm", "icon-only"]);
        let play_icon = Icon::new("play", 14);
        play.set_child(Some(&play_icon));
        replay_box.append(&play);
        let names: Vec<(String, String)> = replay::SPEEDS.iter().map(|s| (s.to_string(), format!("{s}×"))).collect();
        let opts: Vec<(&str, &str)> = names.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let speed = Seg::new(&opts, "1", tr!("Avspillingsfart")).small();
        speed.root.set_tooltip_text(Some(tr!("1× spiller av hele vinduet på 4 minutter")));
        replay_box.append(&speed.root);
        let clock = label("", &["num", "sk-clock"]);
        clock.set_ellipsize(pango::EllipsizeMode::End);
        clock.set_hexpand(true);
        replay_box.append(&clock);
        controls.append(&replay_box);
        root.append(&controls);

        let body = vbox(4, &[]);
        let bar = TrackBar::new(app);
        body.append(&bar);
        let note = label("", &["dim", "sk-note"]);
        note.set_wrap(true);
        note.set_visible(false);
        body.append(&note);
        let chips = Cols::new(&[1.0; 4], 8, 0);
        chips.set_breaks(&[(960, 2), (420, 1)]);
        chips.set_row_gap(4);
        body.append(&chips);
        body.set_visible(false);
        root.append(&body);

        let t = Rc::new(Timeline {
            root,
            events: Events::default(),
            mode,
            windows,
            replay_box,
            play,
            play_icon,
            clock,
            bar,
            body,
            chips,
            note,
            track: RefCell::new(None),
            cursor: Cell::new(0.0),
            speed: Cell::new(1),
            timer: RefCell::new(None),
            last_tick: Cell::new(0),
        });
        t.sync_mode(false);
        t.sync_play();
        let w = Rc::downgrade(&t);
        t.mode.connect(move |v| {
            let Some(t) = w.upgrade() else { return };
            t.enter(v == "replay");
        });
        let w = Rc::downgrade(&t);
        t.windows.connect(move |v| {
            let Some(t) = w.upgrade() else { return };
            t.stop();
            emit(&t.events.window, v.parse().unwrap_or(replay::WINDOWS[0]));
        });
        let w = Rc::downgrade(&t);
        t.play.connect_clicked(move |_| {
            if let Some(t) = w.upgrade() {
                t.toggle();
            }
        });
        let w = Rc::downgrade(&t);
        speed.connect(move |v| {
            if let Some(t) = w.upgrade() {
                t.speed.set(v.parse().unwrap_or(1));
            }
        });
        let w = Rc::downgrade(&t);
        *t.bar.imp().on_seek.borrow_mut() = Some(Box::new(move |ms| {
            if let Some(t) = w.upgrade() {
                t.stop();
                t.seek(ms);
            }
        }));
        t
    }

    pub fn retheme(&self, app: &App) {
        self.bar.retheme(app);
    }

    pub fn replaying(&self) -> bool {
        self.mode.value().as_deref() == Some("replay")
    }

    /// Bytter mellom sanntid og historikk og sier fra.
    pub fn enter(self: &Rc<Self>, replay: bool) {
        self.mode.set(if replay { "replay" } else { "live" });
        self.stop();
        self.sync_mode(replay);
        emit(&self.events.mode, replay);
    }

    fn sync_mode(&self, replay: bool) {
        self.body.set_visible(replay);
        self.replay_box.set_visible(replay);
        self.windows.root.set_visible(replay);
    }

    pub fn cursor(&self) -> i64 {
        self.cursor.get() as i64
    }

    pub fn track(&self) -> Option<Rc<Track>> {
        self.track.borrow().clone()
    }

    /// Teksten under grafen (laster, feil, tom historikk). Tom: skjult.
    pub fn set_note(&self, text: &str) {
        set_text(&self.note, text);
        self.note.set_visible(!text.is_empty());
    }

    /// Tar i bruk historikken. Stillingen beholdes når den er i vinduet,
    /// ellers settes den til den siste bøtta.
    pub fn set_track(self: &Rc<Self>, track: Option<Track>, gpu: Option<&str>) {
        let track = track.map(Rc::new);
        let Some(t) = track.as_ref().filter(|t| !t.is_empty()) else {
            self.stop();
            *self.track.borrow_mut() = None;
            *self.bar.imp().data.borrow_mut() = BarData::default();
            self.chips.clear();
            self.play.set_sensitive(false);
            set_text(&self.clock, "");
            self.bar.set_cursor_time(0, "");
            return;
        };
        self.play.set_sensitive(true);
        let peaks = replay::peaks(t, gpu);
        self.build_chips(&peaks, t.to);
        *self.bar.imp().data.borrow_mut() = BarData {
            from: t.from,
            to: t.to,
            step: t.step_ms,
            cpu: t.series("cpu/load"),
            gpu: gpu.map(|g| t.series(&sensor_key::gpu(g, "gpuUtil"))).unwrap_or_default(),
            gaps: t.gaps(),
            peaks,
        };
        let cur = self.cursor();
        let last = t.t.last().copied().unwrap_or(t.to);
        *self.track.borrow_mut() = track.clone();
        // Siden oppdaterer hele skjemaet når den tar i bruk et nytt opptak.
        self.set_position(if cur >= t.from && cur <= t.to { cur } else { last } as f64);
    }

    fn build_chips(self: &Rc<Self>, peaks: &[Peak], now: i64) {
        self.chips.clear();
        for (i, p) in peaks.iter().enumerate() {
            let b = gtk::Button::new();
            b.add_css_class("sm");
            b.add_css_class("sk-peak");
            let row = hbox(6, &[]);
            let n = label(&(i + 1).to_string(), &["sk-num", "num"]);
            n.set_xalign(0.5);
            n.set_valign(gtk::Align::Center);
            row.append(&n);
            let name = label(text::peak_name(p.kind), &["muted"]);
            name.set_ellipsize(pango::EllipsizeMode::End);
            row.append(&name);
            let v = label(&text::peak_value(p.kind, p.v), &["num", "sk-peak-v"]);
            row.append(&v);
            let at = stamp(p.t, now);
            let when = label(&at, &["num", "muted"]);
            when.set_hexpand(true);
            when.set_xalign(1.0);
            row.append(&when);
            b.set_child(Some(&row));
            tip(&b, &trf!("Hopp til {tidspunkt}. Tallet er det høyeste i tidsrommet, og skjemaet viser snittet.", tidspunkt = at), None);
            let w = Rc::downgrade(self);
            let t = p.t;
            b.connect_clicked(move |_| {
                if let Some(me) = w.upgrade() {
                    me.stop();
                    me.seek(t);
                }
            });
            self.chips.append(&b);
        }
    }

    /// Flytter stillingen og sier fra.
    pub fn seek(&self, ms: i64) {
        self.place(ms as f64);
    }

    fn place(&self, ms: f64) {
        let previous = self.cursor();
        self.set_position(ms);
        emit(&self.events.cursor, previous);
    }

    fn set_position(&self, ms: f64) {
        self.cursor.set(ms);
        let t = ms as i64;
        let now = self.track.borrow().as_ref().map(|t| t.to).unwrap_or(t);
        let spoken = math::when(t, now, utc_offset(t), false);
        set_text(&self.clock, &spoken);
        self.bar.set_cursor_time(t, &spoken);
    }

    pub fn playing(&self) -> bool {
        self.timer.borrow().is_some()
    }

    pub fn toggle(self: &Rc<Self>) {
        if self.playing() { self.stop() } else { self.start() }
    }

    fn start(self: &Rc<Self>) {
        let Some(t) = self.track() else { return };
        // Fra slutten begynner den forfra.
        if replay::advance(&t, self.cursor.get(), 1.0, 1).is_none() {
            self.place(t.t.first().copied().unwrap_or(t.from) as f64);
        }
        self.last_tick.set(glib::monotonic_time());
        let w = Rc::downgrade(self);
        let id = glib::timeout_add_local(std::time::Duration::from_millis(TICK_MS), move || {
            let Some(me) = w.upgrade() else { return glib::ControlFlow::Break };
            let now = glib::monotonic_time();
            let dt = (now - me.last_tick.replace(now)) as f64 / 1000.0;
            let next = me.track().and_then(|t| replay::advance(&t, me.cursor.get(), dt.min(1000.0), me.speed.get()));
            match next {
                Some(x) => {
                    me.place(x);
                    glib::ControlFlow::Continue
                }
                None => {
                    // Kilden fjernes av svaret, ikke av `stop`.
                    me.timer.borrow_mut().take();
                    if let Some(end) = me.track().and_then(|t| t.t.last().copied()) {
                        me.place(end as f64);
                    }
                    me.sync_play();
                    glib::ControlFlow::Break
                }
            }
        });
        *self.timer.borrow_mut() = Some(id);
        self.sync_play();
    }

    /// Stopper avspillingen (også når siden skjules).
    pub fn stop(&self) {
        if let Some(t) = self.timer.borrow_mut().take() {
            t.remove();
        }
        self.sync_play();
    }

    fn sync_play(&self) {
        let on = self.playing();
        self.play_icon.set_icon(if on { "pause" } else { "play" });
        let name = if on { tr!("Pause") } else { tr!("Spill av") };
        tip(&self.play, name, Some(tr!("tast", "Mellomrom")));
        self.play.update_property(&[gtk::accessible::Property::Label(name)]);
        class(&self.play, "on", on);
    }

    /// Fokus står på tidslinja (piltastene hører til den).
    pub fn has_focus(&self) -> bool {
        self.bar.has_focus()
    }
}

pub fn live_label() -> &'static str {
    tr!("Sanntid")
}

pub fn history_label() -> &'static str {
    tr!("Historikk")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markørene_ligger_ikke_oppå_hverandre() {
        let x = spread(&[50.0, 50.0, 52.0, 200.0], 16.0, 10.0, 210.0);
        assert_eq!(x, vec![50.0, 66.0, 82.0, 200.0]);
        let x = spread(&[205.0, 206.0, 207.0], 16.0, 10.0, 210.0);
        assert!(x.windows(2).all(|p| p[1] - p[0] >= 16.0) && x[2] <= 210.0);
    }

    #[test]
    fn hull_bryter_linja_og_topper_overlever() {
        let s = [(0, 1.0), (10, 2.0), (100, 3.0)];
        assert_eq!(runs(&s, 30).iter().map(|r| r.len()).collect::<Vec<_>>(), vec![2, 1]);
        assert!(runs(&[], 30).iter().all(|r| r.is_empty()));
        let t = thin(&[(0, 5.0), (1, 90.0), (2, 7.0), (10, 4.0)], |t| t as f32 / 5.0);
        assert_eq!(t, vec![(0.0, 90.0), (2.0, 4.0)]);
    }
}
