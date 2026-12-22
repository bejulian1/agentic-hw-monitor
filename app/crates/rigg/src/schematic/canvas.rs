//! Tegneflata: rutenett, busser og blokker, med panorering, zoom, hover og
//! valg. Plasseringen og treffene regnes i `topology`, tekstene i `text`.
//!
//! Formene tegnes i én cairo-node i skjermens piksler (linjene legges på hele
//! piksler), og teksten som Pango-layout i den størrelsen den vises. Ingenting
//! skaleres etterpå, så skjemaet er skarpt i alle zoomtrinn. Flata har ingen
//! animasjon: den tegnes bare når tallene, utsnittet eller valget endres.

use super::text::BlockText;
use super::thermal::{self, Rgb};
use super::topology::{Anchor, BlockId, Bus, BusId, BusKind, Diagram, Hit, Layer, Pt, Rect, View};
use crate::state::App;
use crate::widgets::chart::alpha;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{cairo, gdk, glib, graphene, pango};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// Høyden på stripen nederst (tegnforklaringen og temperaturskalaen).
const LEGEND_H: f32 = 30.0;
/// Skriftene i skjemaets enheter.
const TITLE: f32 = 13.0;
const BODY: f32 = 11.5;
const SMALL: f32 = 11.0;
/// Under denne størrelsen på skjermen (px) vises bare navnet og hovedtallet.
const READABLE: f32 = 7.6;
/// Minste skrift på skjermen i den enkle visningen.
const COMPACT_PX: f32 = 9.5;
/// Så langt kan musa flytte seg i et klikk (px).
const CLICK_SLOP: f64 = 4.0;

#[derive(Clone)]
struct Colors {
    bg: gdk::RGBA,
    card: gdk::RGBA,
    grid: gdk::RGBA,
    border: gdk::RGBA,
    text: gdk::RGBA,
    muted: gdk::RGBA,
    dim: gdk::RGBA,
    accent: gdk::RGBA,
    danger: gdk::RGBA,
    power: gdk::RGBA,
    memory: gdk::RGBA,
    pcie: gdk::RGBA,
    io: gdk::RGBA,
    heat: [Rgb; 5],
    hc: bool,
}

impl Colors {
    fn new(app: &App) -> Colors {
        let c = |t: &str| crate::theme::rgba(app, t);
        let rgb = |t: &str| {
            let c = c(t);
            [c.red(), c.green(), c.blue()]
        };
        Colors {
            bg: c("--card"),
            card: c("--card-alt"),
            grid: c("--grid"),
            border: c("--border"),
            text: c("--text"),
            muted: c("--muted"),
            dim: c("--dim"),
            accent: c("--accent"),
            danger: c("--danger"),
            power: c("--c-power"),
            memory: c("--c-mem"),
            pcie: c("--c-load"),
            io: c("--c-clock"),
            heat: [rgb("--c-load"), rgb("--c-clock"), rgb("--c-power"), rgb("--warn-fill"), rgb("--danger-fill")],
            hc: app.settings().high_contrast,
        }
    }

    fn bus(&self, k: BusKind) -> gdk::RGBA {
        match k {
            BusKind::Power => self.power,
            BusKind::Memory => self.memory,
            BusKind::Pcie => self.pcie,
            BusKind::Io => self.io,
            BusKind::AirIn => self.pcie,
            BusKind::AirOut => self.muted,
        }
    }
}

/// Det flata viser: skjemaet, tekstene og temperaturene.
#[derive(Clone, Default)]
pub struct Scene {
    pub layer: Option<Layer>,
    pub diagram: Diagram,
    pub texts: HashMap<BlockId, BlockText>,
    pub labels: HashMap<BusId, String>,
    pub activity: HashMap<BusId, f32>,
    pub temps: HashMap<BlockId, f64>,
    pub hot: Vec<BlockId>,
    /// Tegnforklaringen: (farge, tekst).
    pub legend: Vec<(BusKind, String)>,
    pub notes: String,
}

type SelectSlot = RefCell<Option<Box<dyn Fn(Option<Hit>)>>>;
type VoidSlot = RefCell<Option<Box<dyn Fn()>>>;
type LayoutKey = (String, i32, bool, i32);

mod imp {
    use super::*;

    pub struct Canvas {
        pub(super) scene: RefCell<Scene>,
        pub(super) colors: RefCell<Option<Colors>>,
        pub(super) view: Cell<View>,
        /// Brukeren har ikke flyttet utsnittet: tilpass når flata endres.
        pub(super) auto_fit: Cell<bool>,
        /// Bredden detaljpanelet dekker til høyre.
        pub(super) inset: Cell<f32>,
        pub(super) hover: Cell<Option<Hit>>,
        pub(super) selected: Cell<Option<Hit>>,
        pub(super) pointer: Cell<Pt>,
        pub(super) drag_from: Cell<(f64, f64)>,
        pub(super) dragged: Cell<bool>,
        pub(super) on_select: SelectSlot,
        pub(super) on_view: VoidSlot,
        pub(super) layouts: RefCell<HashMap<LayoutKey, pango::Layout>>,
    }

    impl Default for Canvas {
        fn default() -> Self {
            Canvas {
                scene: Default::default(),
                colors: Default::default(),
                view: Cell::new(View { zoom: 1.0, ox: 0.0, oy: 0.0 }),
                auto_fit: Cell::new(true),
                inset: Cell::new(0.0),
                hover: Cell::new(None),
                selected: Cell::new(None),
                pointer: Cell::new((0.0, 0.0)),
                drag_from: Cell::new((0.0, 0.0)),
                dragged: Cell::new(false),
                on_select: Default::default(),
                on_view: Default::default(),
                layouts: Default::default(),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Canvas {
        const NAME: &'static str = "RiggSchematic";
        type Type = super::Canvas;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_css_name("schematic");
            klass.set_accessible_role(gtk::AccessibleRole::Img);
        }
    }

    impl ObjectImpl for Canvas {}

    impl WidgetImpl for Canvas {
        fn measure(&self, o: gtk::Orientation, _f: i32) -> (i32, i32, i32, i32) {
            match o {
                gtk::Orientation::Horizontal => (200, 900, -1, -1),
                _ => (120, 520, -1, -1),
            }
        }

        fn size_allocate(&self, w: i32, h: i32, b: i32) {
            self.parent_size_allocate(w, h, b);
            if self.auto_fit.get() {
                self.obj().refit();
            }
        }

        fn snapshot(&self, s: &gtk::Snapshot) {
            crate::maal::count("2d-skjema");
            self.obj().draw(s);
        }
    }
}

glib::wrapper! {
    pub struct Canvas(ObjectSubclass<imp::Canvas>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// Tekst som skal tegnes etter formene.
struct Run {
    layout: pango::Layout,
    x: f32,
    y: f32,
    color: gdk::RGBA,
}

/// Flytter en akse så streken på `w` px dekker hele piksler.
fn snap(v: f32, w: f32) -> f32 {
    if (w.round() as i32) % 2 == 1 { v.floor() + 0.5 } else { v.round() }
}

fn source(cr: &cairo::Context, c: &gdk::RGBA) {
    cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, c.alpha() as f64);
}

fn mix(a: gdk::RGBA, b: gdk::RGBA, f: f32) -> gdk::RGBA {
    gdk::RGBA::new(a.red() + (b.red() - a.red()) * f, a.green() + (b.green() - a.green()) * f, a.blue() + (b.blue() - a.blue()) * f, 1.0)
}

impl Canvas {
    pub fn new(app: &Rc<App>) -> Canvas {
        let c: Canvas = glib::Object::new();
        c.set_hexpand(true);
        c.set_vexpand(true);
        c.set_focusable(true);
        c.set_overflow(gtk::Overflow::Hidden);
        *c.imp().colors.borrow_mut() = Some(Colors::new(app));
        c.connect_events();
        c
    }

    pub fn retheme(&self, app: &App) {
        *self.imp().colors.borrow_mut() = Some(Colors::new(app));
        self.imp().layouts.borrow_mut().clear();
        self.queue_draw();
    }

    pub fn connect_select(&self, f: impl Fn(Option<Hit>) + 'static) {
        *self.imp().on_select.borrow_mut() = Some(Box::new(f));
    }

    /// Kalles når zoomen endres.
    pub fn connect_view(&self, f: impl Fn() + 'static) {
        *self.imp().on_view.borrow_mut() = Some(Box::new(f));
    }

    /// Bytter innholdet. `true`: den valgte delen finnes ikke lenger (laget er
    /// byttet eller en disk er tatt ut), og valget er fjernet uten å si fra.
    pub fn set_scene(&self, s: Scene) -> bool {
        let imp = self.imp();
        let moved = {
            let old = imp.scene.borrow();
            old.diagram.bounds != s.diagram.bounds || old.layer != s.layer
        };
        *imp.scene.borrow_mut() = s;
        let gone = |h: Option<Hit>| h.is_some_and(|h| !imp.scene.borrow().diagram.has(h));
        let lost = gone(imp.selected.get());
        if lost {
            imp.selected.set(None);
        }
        if gone(imp.hover.get()) {
            imp.hover.set(None);
        }
        if moved && imp.auto_fit.get() {
            self.refit();
        }
        self.queue_draw();
        lost
    }

    pub fn selected(&self) -> Option<Hit> {
        self.imp().selected.get()
    }

    /// Velger en del (eller ingenting) og sier fra.
    pub fn select(&self, h: Option<Hit>) {
        self.imp().selected.set(h);
        if let Some(f) = self.imp().on_select.borrow().as_ref() {
            f(h);
        }
        self.queue_draw();
    }

    pub fn set_inset(&self, px: f32) {
        if self.imp().inset.replace(px) != px && self.imp().auto_fit.get() {
            self.refit();
        }
    }

    /// Flytter utsnittet så den valgte blokken ikke ligger bak detaljpanelet
    /// (smale vinduer, der panelet legger seg over skjemaet).
    pub fn reveal_selected(&self) {
        let Some(Hit::Block(id)) = self.selected() else { return };
        let v = self.imp().view.get();
        let right = self.width() as f32 - self.imp().inset.get() - 12.0;
        let edge = self.imp().scene.borrow().diagram.block(id).map(|b| v.screen((b.r.right(), 0.0)).0);
        if let Some(e) = edge.filter(|e| *e > right) {
            self.set_view(View { ox: v.ox + right - e, ..v });
        }
    }

    pub fn zoom_percent(&self) -> f64 {
        self.imp().view.get().zoom as f64 * 100.0
    }

    fn size(&self) -> (f32, f32) {
        let w = self.width() as f32;
        let inset = self.imp().inset.get();
        // Smale vinduer: panelet legger seg over, og skjemaet beholder plassen.
        (if w - inset >= 480.0 { w - inset } else { w }, (self.height() as f32 - LEGEND_H).max(40.0))
    }

    fn set_view(&self, v: View) {
        self.imp().view.set(v);
        if let Some(f) = self.imp().on_view.borrow().as_ref() {
            f();
        }
        self.queue_draw();
    }

    fn refit(&self) {
        let (w, h) = self.size();
        if w < 20.0 || self.width() == 0 {
            return;
        }
        let b = self.imp().scene.borrow().diagram.bounds;
        if b.w > 0.0 {
            self.set_view(View::fit(&b, w, h, 14.0));
        }
    }

    /// Viser hele skjemaet igjen.
    pub fn reset_view(&self) {
        self.imp().auto_fit.set(true);
        self.refit();
    }

    pub fn zoom_by(&self, factor: f32) {
        let (w, h) = self.size();
        self.zoom_at((w / 2.0, h / 2.0), factor);
    }

    fn zoom_at(&self, at: Pt, factor: f32) {
        self.imp().auto_fit.set(false);
        self.set_view(self.imp().view.get().zoomed(at, factor));
    }

    fn pan(&self, dx: f32, dy: f32) {
        let imp = self.imp();
        imp.auto_fit.set(false);
        let (w, h) = self.size();
        let b = imp.scene.borrow().diagram.bounds;
        self.set_view(imp.view.get().panned(dx, dy, &b, w, h));
    }

    /// Flytter valget til naboblokken (piltastene).
    pub fn step(&self, dx: f32, dy: f32) {
        let from = match self.selected() {
            Some(Hit::Block(b)) => Some(b),
            _ => None,
        };
        let next = self.imp().scene.borrow().diagram.neighbour(from, dx, dy);
        if let Some(b) = next {
            self.select(Some(Hit::Block(b)));
        }
    }

    fn hit(&self, x: f64, y: f64) -> Option<Hit> {
        let v = self.imp().view.get();
        self.imp().scene.borrow().diagram.hit(v.world((x as f32, y as f32)), 7.0 / v.zoom)
    }

    fn set_hover(&self, h: Option<Hit>) {
        if self.imp().hover.replace(h) != h {
            self.set_cursor_from_name(h.map(|_| "pointer"));
            self.queue_draw();
        }
    }

    fn connect_events(&self) {
        let motion = gtk::EventControllerMotion::new();
        let w = self.downgrade();
        motion.connect_motion(move |_, x, y| {
            let Some(c) = w.upgrade() else { return };
            c.imp().pointer.set((x as f32, y as f32));
            if !c.imp().dragged.get() {
                c.set_hover(c.hit(x, y));
            }
        });
        let w = self.downgrade();
        motion.connect_leave(move |_| {
            if let Some(c) = w.upgrade() {
                c.set_hover(None);
            }
        });
        self.add_controller(motion);

        let drag = gtk::GestureDrag::new();
        let w = self.downgrade();
        drag.connect_drag_begin(move |_, _, _| {
            let Some(c) = w.upgrade() else { return };
            c.grab_focus();
            c.imp().dragged.set(false);
            c.imp().drag_from.set((0.0, 0.0));
        });
        let w = self.downgrade();
        drag.connect_drag_update(move |_, dx, dy| {
            let Some(c) = w.upgrade() else { return };
            let imp = c.imp();
            if !imp.dragged.get() {
                if dx.hypot(dy) < CLICK_SLOP {
                    return;
                }
                imp.dragged.set(true);
                c.set_hover(None);
                c.set_cursor_from_name(Some("grabbing"));
            }
            let (px, py) = imp.drag_from.replace((dx, dy));
            c.pan((dx - px) as f32, (dy - py) as f32);
        });
        let w = self.downgrade();
        drag.connect_drag_end(move |g, _, _| {
            let Some(c) = w.upgrade() else { return };
            if c.imp().dragged.replace(false) {
                c.set_cursor_from_name(None);
            } else if let Some((x, y)) = g.start_point() {
                c.select(c.hit(x, y));
            }
        });
        self.add_controller(drag);

        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        let w = self.downgrade();
        scroll.connect_scroll(move |_, _, dy| {
            let Some(c) = w.upgrade() else { return glib::Propagation::Proceed };
            c.zoom_at(c.imp().pointer.get(), (-dy as f32 * 0.14).exp());
            glib::Propagation::Stop
        });
        self.add_controller(scroll);

        self.connect_has_focus_notify(|c| c.queue_draw());
    }

    // ------------------------------------------------------------ Tegning

    /// Layout i `px` på skjermen, forkortet til `max` px når den er satt.
    fn layout(&self, text: &str, px: f32, bold: bool, max: Option<f32>) -> pango::Layout {
        let key = (text.to_string(), (px * 8.0).round() as i32, bold, max.map(|m| m as i32).unwrap_or(-1));
        if let Some(l) = self.imp().layouts.borrow().get(&key) {
            return l.clone();
        }
        let l = self.create_pango_layout(Some(text));
        let mut fd = self.pango_context().font_description().unwrap_or_default();
        // Halve piksler: samme størrelse i alle blokker, og få varianter mens det zoomes.
        fd.set_absolute_size(((px * 2.0).round() / 2.0 * pango::SCALE as f32) as f64);
        fd.set_weight(if bold { pango::Weight::Semibold } else { pango::Weight::Normal });
        l.set_font_description(Some(&fd));
        let attrs = pango::AttrList::new();
        attrs.insert(pango::AttrFontFeatures::new("tnum"));
        l.set_attributes(Some(&attrs));
        l.set_single_paragraph_mode(true);
        if let Some(m) = max {
            // Bredden settes bare når teksten må kortes, så høyrestilt tekst er enkel.
            if l.pixel_size().0 as f32 > m {
                l.set_width((m.max(1.0) as i32) * pango::SCALE);
                l.set_ellipsize(pango::EllipsizeMode::End);
            }
        }
        let mut cache = self.imp().layouts.borrow_mut();
        if cache.len() > 500 {
            cache.clear();
        }
        cache.insert(key, l.clone());
        l
    }

    fn draw(&self, s: &gtk::Snapshot) {
        let imp = self.imp();
        let Some(c) = imp.colors.borrow().clone() else { return };
        let scene = imp.scene.borrow();
        let v = imp.view.get();
        let (w, h) = (self.width() as f32, self.height() as f32);
        if w < 2.0 || h < 2.0 {
            return;
        }
        let mut runs: Vec<Run> = Vec::new();
        let cr = s.append_cairo(&graphene::Rect::new(0.0, 0.0, w, h));
        cr.set_line_cap(cairo::LineCap::Butt);
        source(&cr, &c.bg);
        let _ = cr.paint();
        self.draw_grid(&cr, &c, v, w, h);

        let thermal = scene.layer == Some(Layer::Thermal);
        let compact = BODY * v.zoom < READABLE;
        self.draw_board(&cr, &c, &scene, v);
        let focus = imp.hover.get().or(imp.selected.get());
        let related = |h: Hit| focus.is_none_or(|f| scene.diagram.related(f, h));
        // De uthevede bussene øverst.
        for lit in [false, true] {
            for b in &scene.diagram.buses {
                let on = related(Hit::Bus(b.id));
                if on == lit {
                    self.draw_bus(&cr, &c, &scene, b, v, focus.is_some(), on, compact, &mut runs);
                }
            }
        }
        for b in &scene.diagram.blocks {
            let hit = Hit::Block(b.id);
            // Bare hover demper resten; et valg skal kunne leses sammen med
            // alt det andre, og varmefargene skal aldri bleknes.
            let faded = imp.hover.get().is_some() && !thermal && !related(hit);
            let state = BlockState { hover: imp.hover.get() == Some(hit), selected: imp.selected.get() == Some(hit), faded, thermal, compact };
            self.draw_block(&cr, &c, &scene, b.id, &b.r, v, state, &mut runs);
        }
        self.draw_legend(&cr, &c, &scene, thermal, w, h, &mut runs);
        if self.has_visible_focus() {
            source(&cr, &c.accent);
            cr.set_line_width(2.0);
            cr.rectangle(1.0, 1.0, w as f64 - 2.0, h as f64 - 2.0);
            let _ = cr.stroke();
        }
        drop(cr);
        for r in &runs {
            s.save();
            // Grunnlinja på hele piksler: ellers kappes toppen av små bokstaver.
            let base = r.layout.baseline() as f32 / pango::SCALE as f32;
            s.translate(&graphene::Point::new(r.x.round(), (r.y + base).round() - base));
            s.append_layout(&r.layout, &r.color);
            s.restore();
        }
    }

    fn has_visible_focus(&self) -> bool {
        self.has_focus() && self.root().and_downcast::<gtk::Window>().is_some_and(|w| gtk::prelude::GtkWindowExt::gets_focus_visible(&w))
    }

    fn draw_grid(&self, cr: &cairo::Context, c: &Colors, v: View, w: f32, h: f32) {
        for (step, a) in [(20.0_f32, 0.35), (100.0, 0.9)] {
            let px = step * v.zoom;
            if px < 9.0 {
                continue;
            }
            source(cr, &alpha(c.grid, a));
            cr.set_line_width(1.0);
            let mut x = v.ox.rem_euclid(px);
            while x < w {
                let sx = snap(x, 1.0) as f64;
                cr.move_to(sx, 0.0);
                cr.line_to(sx, h as f64);
                x += px;
            }
            let mut y = v.oy.rem_euclid(px);
            while y < h {
                let sy = snap(y, 1.0) as f64;
                cr.move_to(0.0, sy);
                cr.line_to(w as f64, sy);
                y += px;
            }
            let _ = cr.stroke();
        }
    }

    /// En firkant med hele piksler i kantene.
    fn rect(cr: &cairo::Context, r: &Rect, v: View, w: f32) -> (f32, f32, f32, f32) {
        let (a, b) = (v.screen((r.x, r.y)), v.screen((r.right(), r.bottom())));
        let (x0, y0, x1, y1) = (snap(a.0, w), snap(a.1, w), snap(b.0, w), snap(b.1, w));
        cr.rectangle(x0 as f64, y0 as f64, (x1 - x0) as f64, (y1 - y0) as f64);
        (x0, y0, x1, y1)
    }

    fn draw_board(&self, cr: &cairo::Context, c: &Colors, scene: &Scene, v: View) {
        let r = scene.diagram.board;
        if r.w <= 0.0 {
            return;
        }
        Self::rect(cr, &r, v, 1.0);
        source(cr, &alpha(c.card, 0.55));
        let _ = cr.fill_preserve();
        source(cr, &c.muted);
        cr.set_line_width(1.0);
        cr.set_dash(&[6.0, 4.0], 0.0);
        let _ = cr.stroke();
        cr.set_dash(&[], 0.0);
        // Festehullene i hjørnene, som på et hovedkort.
        if v.zoom > 0.5 {
            let k = 7.0;
            for (x, y) in [(r.right() - k, r.y + k), (r.x + k, r.bottom() - k), (r.right() - k, r.bottom() - k)] {
                let p = v.screen((x, y));
                cr.arc(p.0 as f64, p.1 as f64, (2.6 * v.zoom) as f64, 0.0, std::f64::consts::TAU);
                source(cr, &c.dim);
                let _ = cr.stroke();
            }
        }
    }

    fn polyline(cr: &cairo::Context, path: &[Pt], v: View, w: f32) {
        for (i, p) in path.iter().enumerate() {
            let q = v.screen(*p);
            let (x, y) = (snap(q.0, w) as f64, snap(q.1, w) as f64);
            if i == 0 {
                cr.move_to(x, y);
            } else {
                cr.line_to(x, y);
            }
        }
        cr.set_line_join(cairo::LineJoin::Miter);
        cr.set_line_width(w as f64);
        let _ = cr.stroke();
    }

    /// Fylt pil i enden av en linje, med spissen i det siste punktet.
    fn arrow(cr: &cairo::Context, from: Pt, to: Pt, v: View, size: f32, w: f32) {
        let (a, b) = (v.screen(from), v.screen(to));
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        if len < 1.0 {
            return;
        }
        let (ux, uy) = ((b.0 - a.0) / len, (b.1 - a.1) / len);
        let tip = (if uy != 0.0 { snap(b.0, w) } else { b.0 }, if ux != 0.0 { snap(b.1, w) } else { b.1 });
        let l = size.min(len);
        let back = (tip.0 - ux * l, tip.1 - uy * l);
        let half = l * 0.5;
        cr.move_to(tip.0 as f64, tip.1 as f64);
        cr.line_to((back.0 - uy * half) as f64, (back.1 + ux * half) as f64);
        cr.line_to((back.0 + uy * half) as f64, (back.1 - ux * half) as f64);
        cr.close_path();
        let _ = cr.fill();
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_bus(&self, cr: &cairo::Context, c: &Colors, scene: &Scene, b: &Bus, v: View, any_focus: bool, on: bool, compact: bool, runs: &mut Vec<Run>) {
        let act = scene.activity.get(&b.id).copied();
        let mut color = c.bus(b.kind);
        let air = matches!(b.kind, BusKind::AirIn | BusKind::AirOut);
        // Tykkelsen viser aktiviteten når den er målt eller anslått.
        let base = match b.kind {
            BusKind::Memory | BusKind::Pcie => 2.4,
            _ => 1.8,
        };
        let lit = any_focus && on;
        let width = (((base + act.unwrap_or(0.0) * 2.6 + if lit { 1.0 } else { 0.0 }) * v.zoom.clamp(0.5, 2.0)).round()).max(1.0);
        if any_focus && !on && !air {
            color = alpha(color, 0.35);
        } else if act.is_some_and(|a| a < 0.02) && !lit && !c.hc {
            color = alpha(color, 0.55);
        }
        let arrow = (7.5 * v.zoom).max(5.0) + width;
        for p in &b.paths {
            if air {
                source(cr, &alpha(color, 0.18));
                Self::polyline(cr, p, v, (12.0 * v.zoom).max(5.0).round());
            }
            source(cr, &color);
            if b.id == BusId::Pcie {
                // ×16: en bred buss med ledere, som i et koblingsskjema.
                for off in [-6.0, 0.0, 6.0] {
                    let moved: Vec<Pt> = p.iter().map(|q| (q.0 + off, q.1)).collect();
                    Self::polyline(cr, &moved, v, width);
                }
            } else {
                if air {
                    cr.set_dash(&[(9.0 * v.zoom) as f64, (6.0 * v.zoom) as f64], 0.0);
                }
                Self::polyline(cr, p, v, width);
                cr.set_dash(&[], 0.0);
            }
            let n = p.len();
            let k = if b.id == BusId::Pcie { 1.9 } else { 1.0 };
            // En gren av luftveien som ender midt på hovedveien, får ingen pil.
            if !(b.id == BusId::AirOut && n == 3) {
                Self::arrow(cr, p[n - 2], p[n - 1], v, arrow * k, width);
            }
            if b.both {
                Self::arrow(cr, p[1], p[0], v, arrow * k, width);
            }
        }
        let label = scene.labels.get(&b.id).filter(|l| !l.is_empty());
        let (Some(at), Some(text)) = (b.label, label) else { return };
        if compact {
            return;
        }
        let l = self.layout(text, SMALL * v.zoom, lit, None);
        let (lw, lh) = (l.pixel_size().0 as f32, l.pixel_size().1 as f32);
        let faded = any_focus && !on;
        let ink = if faded { c.dim } else { c.text };
        let (x, y) = match at {
            Anchor::On(x, y) => {
                let p = v.screen((x, y));
                (p.0 - lw / 2.0, p.1 - lh / 2.0)
            }
            Anchor::Start(x, y) => {
                let p = v.screen((x, y));
                (p.0, p.1 - lh / 2.0)
            }
        };
        if let Anchor::On(..) = at {
            let pad = (4.0 * v.zoom).round();
            source(cr, &c.bg);
            cr.rectangle((x - pad).round() as f64, y.round() as f64, (lw + pad * 2.0).round() as f64, lh as f64);
            let _ = cr.fill();
        }
        runs.push(Run { layout: l, x, y, color: ink });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_block(&self, cr: &cairo::Context, c: &Colors, scene: &Scene, id: BlockId, r: &Rect, v: View, st: BlockState, runs: &mut Vec<Run>) {
        let text = scene.texts.get(&id).cloned().unwrap_or_default();
        let z = v.zoom;
        let heat = scene.temps.get(&id).and_then(|t| thermal::heat(Some(*t), &c.heat)).map(|h| gdk::RGBA::new(h[0], h[1], h[2], 1.0));
        let ink = if st.faded { c.dim } else { c.text };
        let quiet = if st.faded { c.dim } else { c.muted };
        if id == BlockId::Board {
            // Bare overskriften på omrisset.
            let p = v.screen((r.x + 10.0, r.cy()));
            let px = if st.compact { COMPACT_PX } else { TITLE * z };
            let title = self.layout(&text.title, px, true, None);
            let (tw, th) = title.pixel_size();
            let color = if st.selected || st.hover { c.accent } else { ink };
            runs.push(Run { layout: title, x: p.0, y: p.1 - th as f32 / 2.0, color });
            if !st.compact {
                let rest = [text.sub, text.key].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                let x = p.0 + tw as f32 + 8.0 * z;
                let l = self.layout(&rest, SMALL * z, false, Some(v.screen((r.right(), 0.0)).0 - x));
                let lh = l.pixel_size().1 as f32;
                runs.push(Run { layout: l, x, y: p.1 - lh / 2.0 + 0.5 * z, color: quiet });
            }
            return;
        }
        // Skyggelagt varmefarge, ellers den nøytrale flata.
        let fill = match heat {
            Some(h) if st.thermal => mix(c.bg, h, 0.30),
            _ => c.card,
        };
        let line = if st.selected || st.hover {
            c.accent
        } else if scene.hot.contains(&id) {
            c.danger
        } else if let (Some(h), true) = (heat, st.thermal) {
            h
        } else {
            c.muted
        };
        let lw = if st.selected { 2.0 } else { 1.0 };
        let (x0, y0, x1, y1) = Self::rect(cr, r, v, lw);
        source(cr, &fill);
        let _ = cr.fill_preserve();
        source(cr, &if st.faded { alpha(line, 0.5) } else { line });
        cr.set_line_width(lw as f64);
        if st.thermal && heat.is_none() {
            cr.set_dash(&[3.0, 3.0], 0.0);
        }
        let _ = cr.stroke();
        cr.set_dash(&[], 0.0);
        // Målt temperatur: en stripe i varmefargen langs venstre kant.
        if let Some(h) = heat {
            let band = (4.0 * z).round().max(3.0);
            source(cr, &h);
            cr.rectangle(x0 as f64, y0 as f64, band as f64, (y1 - y0) as f64);
            let _ = cr.fill();
        }
        if !st.faded && matches!(id, BlockId::Cpu | BlockId::Chipset | BlockId::Vrm) && z > 0.5 {
            // Merket for ben 1 på brikkene.
            source(cr, &c.dim);
            let k = (6.0 * z) as f64;
            cr.move_to(x1 as f64 - 1.0, y1 as f64 - 1.0 - k);
            cr.line_to(x1 as f64 - 1.0, y1 as f64 - 1.0);
            cr.line_to(x1 as f64 - 1.0 - k, y1 as f64 - 1.0);
            cr.close_path();
            let _ = cr.fill();
        }
        let pad = 10.0 * z;
        let (left, right) = (x0 + pad, x1 - pad);
        let inner = right - left;
        if st.compact {
            let main = if text.key.is_empty() { text.rows.first().map(|r| if r.1.is_empty() { r.0.clone() } else { r.1.clone() }).unwrap_or_default() } else { text.key };
            let room = x1 - x0 - 8.0;
            let title = self.layout(&text.title, COMPACT_PX, true, Some(room));
            let th = title.pixel_size().1 as f32;
            let two = !main.is_empty() && th * 2.0 <= y1 - y0;
            let top = (y0 + y1) / 2.0 - if two { th } else { th / 2.0 };
            runs.push(Run { layout: title, x: x0 + 5.0, y: top, color: ink });
            if two {
                runs.push(Run { layout: self.layout(&main, COMPACT_PX, false, Some(room)), x: x0 + 5.0, y: top + th, color: ink });
            }
            return;
        }
        let low = r.h < 40.0;
        let mut y = if low { v.screen((0.0, r.cy())).1 - TITLE * z * 0.66 } else { y0 + 7.0 * z };
        // Navnet får plassen det trenger, inntil halve bredden.
        let title_w = self.layout(&text.title, TITLE * z, true, None).pixel_size().0 as f32;
        let key = self.layout(&text.key, if low { SMALL } else { TITLE } * z, !low, Some(inner - title_w.min(inner * 0.5) - 8.0 * z));
        let kw = if text.key.is_empty() { 0.0 } else { key.pixel_size().0 as f32 };
        if kw > 0.0 {
            let none = heat.is_none() && st.thermal;
            runs.push(Run { layout: key, x: right - kw, y: if low { y + z } else { y }, color: if scene.hot.contains(&id) { c.danger } else if none { quiet } else { ink } });
        }
        let title = self.layout(&text.title, TITLE * z, true, Some(inner - if kw > 0.0 { kw + 8.0 * z } else { 0.0 }));
        runs.push(Run { layout: title, x: left, y, color: ink });
        if low {
            return;
        }
        y += 16.5 * z;
        if !text.sub.is_empty() {
            runs.push(Run { layout: self.layout(&text.sub, SMALL * z, false, Some(inner)), x: left, y, color: quiet });
        }
        y += 15.5 * z;
        if id == BlockId::Psu {
            y = self.draw_psu_stages(cr, c, v, r, y + 6.0 * z, st.thermal, ink, quiet, runs);
        }
        for (k, val) in &text.rows {
            let vl = self.layout(val, BODY * z, false, Some(inner * 0.75));
            let vw = if val.is_empty() { 0.0 } else { vl.pixel_size().0 as f32 };
            let kl = self.layout(k, BODY * z, false, Some(inner - if vw > 0.0 { vw + 6.0 * z } else { 0.0 }));
            runs.push(Run { layout: kl, x: left, y, color: if val.is_empty() { ink } else { quiet } });
            if vw > 0.0 {
                runs.push(Run { layout: vl, x: right - vw, y, color: ink });
            }
            y += 16.0 * z;
        }
    }

    /// Trinnene inne i strømforsyningen, ovenfra og ned.
    #[allow(clippy::too_many_arguments)]
    fn draw_psu_stages(&self, cr: &cairo::Context, c: &Colors, v: View, r: &Rect, top: f32, thermal: bool, ink: gdk::RGBA, quiet: gdk::RGBA, runs: &mut Vec<Run>) -> f32 {
        let z = v.zoom;
        let stages = super::text::psu_stages();
        let (x0, x1) = (v.screen((r.x + 14.0, 0.0)).0, v.screen((r.right() - 14.0, 0.0)).0);
        let (h, gap) = (40.0 * z, 14.0 * z);
        let mut y = top;
        for (i, (name, volt)) in stages.iter().enumerate() {
            cr.rectangle(snap(x0, 1.0) as f64, snap(y, 1.0) as f64, (x1 - x0).round() as f64, h.round() as f64);
            source(cr, &c.bg);
            let _ = cr.fill_preserve();
            source(cr, &c.border);
            cr.set_line_width(1.0);
            let _ = cr.stroke();
            let room = x1 - x0 - 16.0 * z;
            runs.push(Run { layout: self.layout(name, BODY * z, false, Some(room)), x: x0 + 8.0 * z, y: y + 4.0 * z, color: ink });
            runs.push(Run { layout: self.layout(volt, SMALL * z, false, Some(room)), x: x0 + 8.0 * z, y: y + 20.0 * z, color: quiet });
            if i + 1 < stages.len() {
                source(cr, if thermal { &c.muted } else { &c.power });
                let cx = (r.cx(), (y + h - v.oy) / z);
                let to = (r.cx(), (y + h + gap - v.oy) / z);
                Self::polyline(cr, &[cx, to], v, (1.8 * z).round().max(1.0));
                Self::arrow(cr, cx, to, v, 8.0 * z, 1.0);
            }
            y += h + gap;
        }
        y - gap + 14.0 * z
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_legend(&self, cr: &cairo::Context, c: &Colors, scene: &Scene, thermal: bool, w: f32, h: f32, runs: &mut Vec<Run>) {
        let y = h - LEGEND_H;
        source(cr, &c.bg);
        cr.rectangle(0.0, y as f64, w as f64, LEGEND_H as f64);
        let _ = cr.fill();
        source(cr, &c.border);
        cr.set_line_width(1.0);
        cr.move_to(0.0, y as f64 + 0.5);
        cr.line_to(w as f64, y as f64 + 0.5);
        let _ = cr.stroke();
        let mid = y + LEGEND_H / 2.0;
        let px = 11.0;
        let mut x = 12.0;
        if thermal {
            // Skalaen med tall under seg, helt til venstre.
            let (bar, bh) = ((w * 0.3).clamp(120.0, 220.0), 8.0);
            let lo = self.layout(&rigg_core::fmt::temp(Some(thermal::MIN), 0), px, false, None);
            let hi = self.layout(&rigg_core::fmt::temp(Some(thermal::MAX), 0), px, false, None);
            let (lw, lh) = (lo.pixel_size().0 as f32, lo.pixel_size().1 as f32);
            runs.push(Run { layout: lo, x, y: mid - lh / 2.0, color: c.muted });
            x += lw + 8.0;
            let n = bar as i32;
            for i in 0..n {
                let t = thermal::MIN + (thermal::MAX - thermal::MIN) * i as f64 / (n - 1) as f64;
                if let Some(k) = thermal::heat(Some(t), &c.heat) {
                    cr.set_source_rgb(k[0] as f64, k[1] as f64, k[2] as f64);
                    cr.rectangle((x.round() + i as f32) as f64, (mid - bh / 2.0).round() as f64, 1.0, bh as f64);
                    let _ = cr.fill();
                }
            }
            // Temperaturene som er målt nå, som merker på skalaen.
            source(cr, &c.text);
            for t in scene.temps.values() {
                let p = (x.round() + (thermal::position(*t) as f32 * (bar - 1.0)).round()) as f64;
                cr.rectangle(p, (mid - bh / 2.0 - 3.0).round() as f64, 1.0, bh as f64 + 6.0);
                let _ = cr.fill();
            }
            x += bar + 8.0;
            let hw = hi.pixel_size().0 as f32;
            runs.push(Run { layout: hi, x, y: mid - lh / 2.0, color: c.muted });
            x += hw + 18.0;
        }
        for (k, text) in &scene.legend {
            let l = self.layout(text, px, false, None);
            let (lw, lh) = (l.pixel_size().0 as f32, l.pixel_size().1 as f32);
            if x + 24.0 + lw > w - 10.0 {
                return;
            }
            source(cr, &c.bus(*k));
            cr.rectangle(x.round() as f64, mid.round() as f64 - 1.0, 16.0, 3.0);
            let _ = cr.fill();
            runs.push(Run { layout: l, x: x + 22.0, y: mid - lh / 2.0, color: c.muted });
            x += 22.0 + lw + 16.0;
        }
        if !scene.notes.is_empty() {
            let l = self.layout(&scene.notes, px, false, None);
            let (lw, lh) = (l.pixel_size().0 as f32, l.pixel_size().1 as f32);
            // Forklaringen utelates heller enn å kuttes; den står også i detaljene.
            if x + lw <= w - 10.0 {
                runs.push(Run { layout: l, x: w - 12.0 - lw, y: mid - lh / 2.0, color: c.muted });
            }
        }
    }
}

#[derive(Clone, Copy)]
struct BlockState {
    hover: bool,
    selected: bool,
    faded: bool,
    thermal: bool,
    compact: bool,
}

#[cfg(test)]
mod tests {
    use super::snap;

    #[test]
    fn strekene_dekker_hele_piksler() {
        assert_eq!(snap(10.3, 1.0), 10.5);
        assert_eq!(snap(10.8, 3.0), 10.5);
        assert_eq!(snap(10.3, 2.0), 10.0);
    }
}
