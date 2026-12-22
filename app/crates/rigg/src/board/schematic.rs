//! Tegner prinsippskjemaet i `sheet.rs`: symboler etter IEC 60617,
//! ledninger, nettnavn og blokkrammer. Fargene følger temaet, og nettene har
//! samme farge som merkingen på kretskortet.

use super::canvas::{Canvas, Scene, View};
use super::overlay;
use super::parts::{self, Family, Net};
use super::sheet::{self, P, Shape, Side, Symbol, sheet};
use gtk::cairo::{self, Context};
use gtk::prelude::*;
use gtk::{gdk, graphene, pango};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy)]
pub struct Colors {
    pub paper: gdk::RGBA,
    pub line: gdk::RGBA,
    pub text: gdk::RGBA,
    pub muted: gdk::RGBA,
    pub frame: gdk::RGBA,
    pub accent: gdk::RGBA,
    pub soft: gdk::RGBA,
    pub dark: bool,
}

/// Det som er valgt, delt mellom skjemaet og kretskortet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    pub selected: Option<usize>,
    /// Andre komponenter i turen eller nettet.
    pub path: Vec<usize>,
    pub net: Option<Net>,
}

type OnComp = Box<dyn Fn(Option<usize>)>;
type OnHover = Box<dyn Fn(Option<usize>, [f64; 2])>;
type OnBlock = Box<dyn Fn([f64; 4])>;
type OnNet = Box<dyn Fn(Net)>;

pub struct Schematic {
    pub colors: Cell<Option<Colors>>,
    pub marks: RefCell<Marks>,
    hover: Cell<Option<usize>>,
    pub on_comp: RefCell<Option<OnComp>>,
    pub on_hover: RefCell<Option<OnHover>>,
    pub on_net: RefCell<Option<OnNet>>,
    /// Et klikk på en blokk uten symbol under pekeren: vis blokken.
    pub on_block: RefCell<Option<OnBlock>>,
}

const REF: f64 = 15.0;
const VALUE: f64 = 12.0;
const NET: f64 = 13.5;
const NAME: f64 = 11.0;

impl Schematic {
    pub fn new() -> Schematic {
        Schematic { colors: Cell::new(None), marks: RefCell::default(), hover: Cell::new(None), on_comp: RefCell::new(None), on_hover: RefCell::new(None), on_net: RefCell::new(None), on_block: RefCell::new(None) }
    }

    /// Symbolet nærmest punktet, med litt slingringsmonn.
    fn at(&self, p: P, view: View) -> Option<usize> {
        let slack = (5.0 / view.scale).min(12.0);
        sheet()
            .symbols
            .iter()
            .enumerate()
            .filter(|(_, s)| p[0] > s.rect[0] - slack && p[0] < s.rect[2] + slack && p[1] > s.rect[1] - slack && p[1] < s.rect[3] + slack)
            // Rotor, magnet og lager ligger i hverandre: den minste vinner.
            .min_by(|a, b| area(a.1).total_cmp(&area(b.1)))
            .map(|(i, _)| i)
    }

    /// Nettet på ledningen eller navnet under punktet.
    fn net_at(&self, p: P, view: View) -> Option<Net> {
        let slack = (6.0 / view.scale).min(9.0);
        let near = |a: P, b: P| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
            (p[0] - a[0] - dx * t).hypot(p[1] - a[1] - dy * t) < slack
        };
        let s = sheet();
        s.labels.iter().find(|l| { let r = label_rect(l); p[0] > r[0] && p[0] < r[2] && p[1] > r[1] && p[1] < r[3] }).map(|l| l.net).or_else(|| s.wires.iter().find(|w| w.pts.windows(2).any(|q| near(q[0], q[1]))).map(|w| w.net))
    }
}

fn area(s: &Symbol) -> f64 {
    (s.rect[2] - s.rect[0]) * (s.rect[3] - s.rect[1])
}

/// Feltet til et nettnavn.
fn label_rect(l: &sheet::NetLabel) -> [f64; 4] {
    let w = l.net.name().chars().count() as f64 * NET * 0.6 + 14.0;
    let h = 9.5;
    let [x, y] = l.at;
    match l.side {
        Side::Left => [x - w, y - h, x, y + h],
        Side::Right => [x, y - h, x + w, y + h],
        Side::Top => [x - w / 2.0, y - 2.0 * h - 4.0, x + w / 2.0, y - 4.0],
        Side::Bottom => [x - w / 2.0, y + 4.0, x + w / 2.0, y + 2.0 * h + 4.0],
    }
}

fn family_color(f: Family, dark: bool) -> gdk::RGBA {
    let [r, g, b] = overlay::color(f, dark);
    gdk::RGBA::new(r, g, b, 1.0)
}

fn set(cr: &Context, c: gdk::RGBA) {
    cr.set_source_rgba(c.red().into(), c.green().into(), c.blue().into(), c.alpha().into());
}

fn fade(c: gdk::RGBA, a: f32) -> gdk::RGBA {
    gdk::RGBA::new(c.red(), c.green(), c.blue(), c.alpha() * a)
}

fn polyline(cr: &Context, pts: &[P]) {
    for (i, p) in pts.iter().enumerate() {
        if i == 0 {
            cr.move_to(p[0], p[1]);
        } else {
            cr.line_to(p[0], p[1]);
        }
    }
}

/// To-polet symbol, tegnet langs x fra 0 til `len`.
fn two_pole(cr: &Context, shape: Shape, len: f64) {
    let mid = len / 2.0;
    let leads = |half: f64| {
        polyline(cr, &[[0.0, 0.0], [mid - half, 0.0]]);
        polyline(cr, &[[mid + half, 0.0], [len, 0.0]]);
        let _ = cr.stroke();
    };
    match shape {
        Shape::Cap | Shape::PolyCap => {
            leads(3.5);
            let _ = cr.save();
            cr.set_line_width(cr.line_width() * 1.7);
            polyline(cr, &[[mid - 3.5, -13.0], [mid - 3.5, 13.0]]);
            polyline(cr, &[[mid + 3.5, -13.0], [mid + 3.5, 13.0]]);
            let _ = cr.stroke();
            let _ = cr.restore();
            if shape == Shape::PolyCap {
                polyline(cr, &[[mid - 12.0, -12.0], [mid - 12.0, -5.0]]);
                polyline(cr, &[[mid - 15.5, -8.5], [mid - 8.5, -8.5]]);
                let _ = cr.stroke();
            }
        }
        Shape::Resistor | Shape::Shunt => {
            let half = if shape == Shape::Shunt { 21.0 } else { 11.0 };
            leads(half);
            cr.rectangle(mid - half, -6.0, half * 2.0, 12.0);
            let _ = cr.stroke();
        }
        Shape::Fuse => {
            leads(17.0);
            cr.rectangle(mid - 17.0, -6.5, 34.0, 13.0);
            polyline(cr, &[[mid - 17.0, 0.0], [mid + 17.0, 0.0]]);
            let _ = cr.stroke();
        }
        Shape::Coil => {
            let r = 6.5;
            leads(4.0 * r);
            for k in 0..4 {
                cr.new_sub_path();
                cr.arc(mid - 3.0 * r + 2.0 * r * f64::from(k), 0.0, r, PI, TAU);
            }
            let _ = cr.stroke();
        }
        _ => {
            // Krystall: to plater med en plate imellom.
            leads(8.0);
            polyline(cr, &[[mid - 8.0, -11.0], [mid - 8.0, 11.0]]);
            polyline(cr, &[[mid + 8.0, -11.0], [mid + 8.0, 11.0]]);
            cr.rectangle(mid - 4.0, -13.0, 8.0, 26.0);
            let _ = cr.stroke();
        }
    }
}

/// N-kanals MOSFET med drain øverst: porten går inn fra venstre i (x − 22, y).
fn mosfet(cr: &Context, x: f64, y: f64) {
    polyline(cr, &[[x - 26.0, y + 8.0], [x - 16.0, y + 8.0]]);
    polyline(cr, &[[x - 16.0, y - 12.0], [x - 16.0, y + 12.0]]);
    for dy in [-10.0, 0.0, 10.0] {
        polyline(cr, &[[x - 11.0, y + dy - 3.6], [x - 11.0, y + dy + 3.6]]);
    }
    polyline(cr, &[[x - 11.0, y - 10.0], [x, y - 10.0], [x, y - 28.0]]);
    polyline(cr, &[[x - 11.0, y + 10.0], [x, y + 10.0], [x, y + 28.0]]);
    polyline(cr, &[[x - 11.0, y], [x, y], [x, y + 10.0]]);
    let _ = cr.stroke();
    polyline(cr, &[[x - 10.5, y], [x - 4.0, y - 3.5], [x - 4.0, y + 3.5]]);
    cr.close_path();
    let _ = cr.fill();
    // Dioden fra source til drain.
    polyline(cr, &[[x, y - 14.0], [x + 13.0, y - 14.0], [x + 13.0, y + 14.0], [x, y + 14.0]]);
    polyline(cr, &[[x + 8.5, y - 4.0], [x + 17.5, y - 4.0]]);
    let _ = cr.stroke();
    polyline(cr, &[[x + 13.0, y - 4.0], [x + 17.0, y + 3.5], [x + 9.0, y + 3.5]]);
    cr.close_path();
    let _ = cr.fill();
}

fn symbol(cr: &Context, s: &Symbol, fill: gdk::RGBA, ink: gdk::RGBA) {
    let [x0, y0, x1, y1] = s.rect;
    match s.shape {
        Shape::Box | Shape::Hall | Shape::Stage => {
            cr.rectangle(x0, y0, x1 - x0, y1 - y0);
            set(cr, fill);
            let _ = cr.fill_preserve();
            set(cr, ink);
            let _ = cr.stroke();
            for p in &s.pins {
                let inner = match p.side {
                    Side::Left => [x0, p.at[1]],
                    Side::Right => [x1, p.at[1]],
                    Side::Top => [p.at[0], y0],
                    Side::Bottom => [p.at[0], y1],
                };
                polyline(cr, &[p.at, inner]);
            }
            let _ = cr.stroke();
            if s.shape == Shape::Stage {
                // Høy side og lav side, med driveren som en boks foran portene.
                let x = x0 + 60.0;
                mosfet(cr, x, y0 + 30.0);
                mosfet(cr, x, y1 - 28.0);
                polyline(cr, &[[x, y0], [x, y0 + 2.0]]);
                polyline(cr, &[[x, y0 + 58.0], [x, y1 - 56.0]]);
                polyline(cr, &[[x, y0 + 60.0], [x1, y0 + 60.0]]);
                cr.rectangle(x0 + 8.0, y0 + 26.0, 20.0, 70.0);
                polyline(cr, &[[x0, y0 + 60.0], [x0 + 8.0, y0 + 60.0]]);
                polyline(cr, &[[x0 + 28.0, y0 + 38.0], [x - 24.0, y0 + 38.0]]);
                polyline(cr, &[[x0 + 28.0, y1 - 20.0 - 14.0], [x0 + 31.0, y1 - 34.0], [x0 + 31.0, y1 - 20.0], [x - 24.0, y1 - 20.0]]);
                let _ = cr.stroke();
                cr.arc(x, y0 + 60.0, 2.6, 0.0, TAU);
                let _ = cr.fill();
            } else if s.shape == Shape::Hall {
                let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
                cr.rectangle(cx - 8.0, cy - 8.0, 16.0, 16.0);
                polyline(cr, &[[cx - 8.0, cy - 8.0], [cx + 8.0, cy + 8.0]]);
                polyline(cr, &[[cx + 8.0, cy - 8.0], [cx - 8.0, cy + 8.0]]);
                let _ = cr.stroke();
            }
        }
        Shape::TestPad => {
            cr.arc(s.a[0], s.a[1], 7.0, 0.0, TAU);
            set(cr, fill);
            let _ = cr.fill_preserve();
            set(cr, ink);
            let _ = cr.stroke();
        }
        Shape::Rotor | Shape::Magnet | Shape::Bearing => {
            let r = (x1 - x0) / 2.0;
            let [cx, cy] = s.a;
            cr.new_sub_path();
            cr.arc(cx, cy, r, 0.0, TAU);
            set(cr, fill);
            let _ = cr.fill_preserve();
            set(cr, ink);
            let _ = cr.stroke();
            match s.shape {
                Shape::Rotor => {
                    for k in 0..11 {
                        let a = f64::from(k) / 11.0 * TAU;
                        cr.move_to(cx + a.cos() * (r - 24.0), cy + a.sin() * (r - 24.0));
                        cr.curve_to(cx + (a + 0.1).cos() * (r - 15.0), cy + (a + 0.1).sin() * (r - 15.0), cx + (a + 0.25).cos() * (r - 6.0), cy + (a + 0.25).sin() * (r - 6.0), cx + (a + 0.34).cos() * r, cy + (a + 0.34).sin() * r);
                    }
                }
                Shape::Magnet => {
                    for k in 0..8 {
                        let a = f64::from(k) / 8.0 * TAU;
                        polyline(cr, &[[cx + a.cos() * (r - 12.0), cy + a.sin() * (r - 12.0)], [cx + a.cos() * r, cy + a.sin() * r]]);
                    }
                    cr.new_sub_path();
                    cr.arc(cx, cy, r - 12.0, 0.0, TAU);
                }
                _ => {
                    cr.new_sub_path();
                    cr.arc(cx, cy, r - 8.0, 0.0, TAU);
                }
            }
            let _ = cr.stroke();
        }
        shape => {
            let _ = cr.save();
            cr.translate(s.a[0], s.a[1]);
            cr.rotate((s.b[1] - s.a[1]).atan2(s.b[0] - s.a[0]));
            set(cr, ink);
            two_pole(cr, shape, (s.b[0] - s.a[0]).hypot(s.b[1] - s.a[1]));
            let _ = cr.restore();
        }
    }
}

fn ground(cr: &Context, at: P) {
    let [x, y] = at;
    polyline(cr, &[[x, y], [x, y + 5.0]]);
    for (k, half) in [10.0, 6.5, 3.0].into_iter().enumerate() {
        let yy = y + 5.0 + k as f64 * 4.0;
        polyline(cr, &[[x - half, yy], [x + half, yy]]);
    }
}

/// Skriver tekst i arkets koordinater. `align`: 0 venstre, 0,5 midt, 1 høyre.
struct Writer<'a> {
    s: &'a gtk::Snapshot,
    layout: pango::Layout,
    mono: pango::FontDescription,
    sans: pango::FontDescription,
    view: View,
    size: [f64; 2],
}

impl Writer<'_> {
    /// Største bredde i piksler for det som skrives etterpå; negativ er fri.
    fn fit(&self, px: f64) {
        self.layout.set_width(if px < 0.0 { -1 } else { (px * f64::from(pango::SCALE)) as i32 });
        self.layout.set_ellipsize(if px < 0.0 { pango::EllipsizeMode::None } else { pango::EllipsizeMode::End });
    }

    #[allow(clippy::too_many_arguments)]
    fn put(&mut self, text: &str, at: P, units: f64, align: f64, bold: bool, sans: bool, least: f64, color: gdk::RGBA) {
        let mut px = (units * self.view.scale).max(least);
        if px < 6.0 {
            return;
        }
        let [x, y] = self.view.to_screen(self.size, at);
        if x < -400.0 || y < -40.0 || x > self.size[0] + 400.0 || y > self.size[1] + 40.0 {
            return;
        }
        let font = if sans { &mut self.sans } else { &mut self.mono };
        font.set_absolute_size(px * f64::from(pango::SCALE));
        font.set_weight(if bold { pango::Weight::Semibold } else { pango::Weight::Normal });
        self.layout.set_font_description(Some(font));
        self.layout.set_text(text);
        // En lang tittel går litt ned i størrelse før den kortes med «…».
        while self.layout.is_ellipsized() && px > 10.0 {
            px -= 0.5;
            font.set_absolute_size(px * f64::from(pango::SCALE));
            self.layout.set_font_description(Some(font));
        }
        let (w, h) = self.layout.pixel_size();
        self.s.save();
        self.s.translate(&graphene::Point::new((x - f64::from(w) * align) as f32, (y - f64::from(h) / 2.0) as f32));
        self.s.append_layout(&self.layout, &color);
        self.s.restore();
    }
}

impl Scene for Schematic {
    fn extent(&self) -> [f64; 4] {
        [0.0, 0.0, sheet::SIZE[0], sheet::SIZE[1]]
    }

    fn max_scale(&self) -> f64 {
        4.0
    }

    fn draw(&self, s: &gtk::Snapshot, view: View, canvas: &Canvas, _reveal: f64) {
        let Some(c) = self.colors.get() else { return };
        let size = canvas.extent_size();
        let bounds = graphene::Rect::new(0.0, 0.0, size[0] as f32, size[1] as f32);
        s.append_color(&c.paper, &bounds);
        let sh = sheet();
        let marks = self.marks.borrow();
        let comps = parts::all();
        let symbol_of = |i: usize| sheet::symbol_of(i).map(|x| x.0);
        let selected = marks.selected.and_then(symbol_of);
        let path: HashSet<usize> = marks.path.iter().filter_map(|i| symbol_of(*i)).collect();
        let quiet = marks.net.is_some() || path.len() > 1;
        let (a, b) = (view.to_world(size, [0.0, 0.0]), view.to_world(size, size));
        let shown = |r: [f64; 4]| r[0] < b[0] + 40.0 && r[2] > a[0] - 40.0 && r[1] < b[1] + 40.0 && r[3] > a[1] - 40.0;
        let on_path = |i: usize| path.contains(&i) || selected == Some(i);
        // I et nett eller en tur trer resten tilbake.
        let tone = |net: Net| if !quiet || marks.net == Some(net) { 1.0 } else { 0.38 };

        let cr = s.append_cairo(&bounds);
        cr.translate(size[0] / 2.0 - view.center[0] * view.scale, size[1] / 2.0 - view.center[1] * view.scale);
        cr.scale(view.scale, view.scale);
        cr.set_line_join(cairo::LineJoin::Round);
        cr.set_line_cap(cairo::LineCap::Round);
        let hair = 1.0 / view.scale;
        for block in &sh.blocks {
            let r = block.rect;
            cr.rectangle(r[0], r[1], r[2] - r[0], r[3] - r[1]);
        }
        set(&cr, c.frame);
        cr.set_line_width(1.2_f64.max(hair));
        let _ = cr.stroke();
        let line = 1.7_f64.max(hair * 0.9);
        for w in &sh.wires {
            let lit = marks.net == Some(w.net);
            set(&cr, fade(family_color(w.net.family(), c.dark), tone(w.net)));
            cr.set_line_width(if lit { (line * 2.0).max(hair * 2.4) } else { line });
            polyline(&cr, &w.pts);
            let _ = cr.stroke();
        }
        for (p, net) in &sh.dots {
            set(&cr, fade(family_color(net.family(), c.dark), tone(*net)));
            cr.new_sub_path();
            cr.arc(p[0], p[1], 3.6, 0.0, TAU);
            let _ = cr.fill();
        }
        set(&cr, fade(family_color(Family::Ground, c.dark), tone(Net::Gnd)));
        cr.set_line_width(line);
        sh.grounds.iter().for_each(|p| ground(&cr, *p));
        let _ = cr.stroke();
        for (i, sym) in sh.symbols.iter().enumerate().filter(|(_, x)| shown(x.rect)) {
            let hot = selected == Some(i);
            let hovered = self.hover.get() == Some(i);
            if hot || hovered || path.contains(&i) {
                let r = sym.rect;
                let g = 4.0;
                cr.rectangle(r[0] - g, r[1] - g, r[2] - r[0] + 2.0 * g, r[3] - r[1] + 2.0 * g);
                set(&cr, if hot { fade(c.accent, 0.22) } else { c.soft });
                let _ = cr.fill_preserve();
                set(&cr, fade(c.accent, if hot { 1.0 } else { 0.5 }));
                cr.set_line_width(if hot { (2.0_f64).max(hair * 2.0) } else { hair });
                let _ = cr.stroke();
            }
            let on_net = marks.net.is_some_and(|n| comps[sym.comp].nets.contains(&n));
            let k = if !quiet || on_path(i) || on_net || hovered { 1.0 } else { 0.42 };
            cr.set_line_width(line);
            symbol(&cr, sym, c.paper, fade(c.line, k));
        }
        for l in sh.labels.iter().filter(|l| shown(label_rect(l))) {
            let r = label_rect(l);
            let color = fade(family_color(l.net.family(), c.dark), tone(l.net));
            let (h, tip) = ((r[3] - r[1]) / 2.0, 7.0);
            let y = (r[1] + r[3]) / 2.0;
            match l.side {
                Side::Left => polyline(&cr, &[[r[2], y], [r[2] - tip, r[1]], [r[0], r[1]], [r[0], r[3]], [r[2] - tip, r[3]]]),
                Side::Right => polyline(&cr, &[[r[0], y], [r[0] + tip, r[1]], [r[2], r[1]], [r[2], r[3]], [r[0] + tip, r[3]]]),
                Side::Top | Side::Bottom => cr.rectangle(r[0], y - h, r[2] - r[0], 2.0 * h),
            }
            cr.close_path();
            set(&cr, fade(color, if marks.net == Some(l.net) { 0.3 } else { 0.1 }));
            let _ = cr.fill_preserve();
            set(&cr, color);
            cr.set_line_width(1.1_f64.max(hair * 0.8));
            let _ = cr.stroke();
            if matches!(l.side, Side::Top | Side::Bottom) {
                polyline(&cr, &[l.at, [l.at[0], if l.side == Side::Top { r[3] } else { r[1] }]]);
                let _ = cr.stroke();
            }
        }
        drop(cr);

        // Teksten. Det som blir for lite til å leses, tegnes ikke.
        let ctx = canvas.pango_context();
        let mut mono = pango::FontDescription::new();
        mono.set_family(crate::lys3d::textures::MONO);
        let mut sans = ctx.font_description().unwrap_or_default();
        sans.unset_fields(pango::FontMask::SIZE);
        let mut w = Writer { s, layout: pango::Layout::new(&ctx), mono, sans, view, size };
        for (i, block) in sh.blocks.iter().enumerate() {
            let r = block.rect;
            // Lesbar i oversikten, men ikke større enn sidens overskrifter tett på.
            let units = 21.0_f64.min(16.0 / view.scale);
            w.fit(((r[2] - r[0]) - 20.0) * view.scale);
            w.put(&format!("{}  {}", i + 1, (block.title)()), [r[0] + 14.0, r[1] + 20.0_f64.max(9.0 / view.scale)], units, 0.0, true, true, 11.5, c.text);
        }
        w.fit(-1.0);
        for (i, sym) in sh.symbols.iter().enumerate().filter(|(_, x)| shown(x.rect)) {
            let comp = &comps[sym.comp];
            let on_net = marks.net.is_some_and(|n| comp.nets.contains(&n));
            let k = if !quiet || on_path(i) || on_net { 1.0 } else { 0.45 };
            let (text, muted) = (fade(c.text, k), fade(c.muted, k));
            let value = comp.value.split(" · ").next().unwrap_or("");
            let r = sym.rect;
            let vertical = sym.a[0] == sym.b[0];
            match sym.shape {
                Shape::Stage => {
                    // 12 V går inn over trinnet; teksten står på hver side av jordtegnet.
                    w.put(&comp.id, [r[0], r[3] + 15.0], REF, 0.0, true, false, 0.0, text);
                    w.put(value, [r[0] + 78.0, r[3] + 16.0], VALUE, 0.0, false, false, 0.0, muted);
                }
                Shape::Box | Shape::Hall => {
                    let chars = comp.id.chars().count() as f64;
                    w.put(&comp.id, [r[0], r[1] - 13.0], REF, 0.0, true, false, 0.0, text);
                    w.put(value, [r[0] + (chars + 0.8) * REF * 0.6, r[1] - 12.0], VALUE, 0.0, false, false, 0.0, muted);
                    for p in sym.pins.iter().filter(|p| !p.name.is_empty()) {
                        let (at, align) = match p.side {
                            Side::Left => ([r[0] + 5.0, p.at[1]], 0.0),
                            Side::Right => ([r[2] - 5.0, p.at[1]], 1.0),
                            Side::Top => ([p.at[0], r[1] + 10.0], 0.5),
                            Side::Bottom => ([p.at[0], r[3] - 10.0], 0.5),
                        };
                        w.put(&p.name, at, NAME, align, false, false, 0.0, muted);
                    }
                }
                Shape::TestPad => w.put(&comp.id, [sym.a[0], r[1] - 8.0], VALUE, 0.5, true, false, 0.0, text),
                Shape::Rotor => w.put(&comp.id, [r[0], r[1] - 2.0], REF, 0.0, true, false, 0.0, text),
                Shape::Magnet => w.put(&comp.id, [r[2] - 6.0, r[1] - 32.0], VALUE, 0.0, true, false, 0.0, text),
                Shape::Bearing => w.put(&comp.id, [sym.a[0], sym.a[1]], NAME, 0.5, true, false, 0.0, text),
                Shape::Cap if !vertical => w.put(&comp.id, [r[2] + 5.0, sym.a[1] - 9.0], VALUE, 0.0, true, false, 0.0, text),
                _ if vertical => {
                    let y = (r[1] + r[3]) / 2.0;
                    w.put(&comp.id, [sym.a[0] + 16.0, y - 7.0], REF - 1.5, 0.0, true, false, 0.0, text);
                    w.put(value, [sym.a[0] + 16.0, y + 7.0], VALUE - 0.5, 0.0, false, false, 0.0, muted);
                }
                _ => {
                    let x = (r[0] + r[2]) / 2.0;
                    w.put(&comp.id, [x, r[1] - 13.0], REF, 0.5, true, false, 0.0, text);
                    w.put(value, [x, r[3] + 12.0], VALUE, 0.5, false, false, 0.0, muted);
                }
            }
        }
        for l in sh.labels.iter().filter(|l| shown(label_rect(l))) {
            let r = label_rect(l);
            let shift = match l.side {
                Side::Left => -3.0,
                Side::Right => 3.0,
                _ => 0.0,
            };
            w.put(&l.net.name(), [(r[0] + r[2]) / 2.0 + shift, (r[1] + r[3]) / 2.0], NET, 0.5, false, false, 0.0, fade(family_color(l.net.family(), c.dark), tone(l.net)));
        }
    }

    fn hover(&self, at: Option<P>, view: View, screen: [f64; 2]) -> bool {
        let now = at.and_then(|p| self.at(p, view));
        if let Some(f) = self.on_hover.borrow().as_ref() {
            f(now.map(|i| sheet().symbols[i].comp), screen);
        }
        self.hover.replace(now) != now
    }

    fn click(&self, at: P, view: View) {
        if let Some(i) = self.at(at, view) {
            if let Some(f) = self.on_comp.borrow().as_ref() {
                f(Some(sheet().symbols[i].comp));
            }
        } else if let Some(net) = self.net_at(at, view) {
            if let Some(f) = self.on_net.borrow().as_ref() {
                f(net);
            }
        } else if let (Some(i), true) = (sheet::block_at(at), view.scale < 0.8) {
            if let Some(f) = self.on_block.borrow().as_ref() {
                f(sheet().blocks[i].rect);
            }
        } else if let Some(f) = self.on_comp.borrow().as_ref() {
            f(None);
        }
    }
}
