//! Kretskortet og viftemotoren sett rett ovenfra, uten GL. Bunnen er de
//! samme materialkartene som i 3D (`pcbtex`), og komponentene tegnes oppå i
//! samme bilde. Bildet lages i en egen tråd: ett for hele kortet, og ett
//! skarpt utsnitt når du zoomer inn. Bare merkingen tegnes direkte.
//!
//! Enhetene er millimeter med y nedover. Baksiden er speilvendt, slik den
//! ses når kortet snus.

use super::canvas::{Canvas, Scene, View};
use super::motor as mo;
use super::overlay::{self, Overlay};
use super::parts::{self, Comp, Kind};
use crate::lys3d::Subject;
use crate::lys3d::fans::{Fan, Spin};
use crate::lys3d::layout as l;
use crate::lys3d::pcbtex::{self, Mask};
use crate::lys3d::textures::{MONO, SANS, circle, prepare_text, text_at};
use gtk::cairo::{self, Context, Format, ImageSurface};
use gtk::prelude::*;
use gtk::{gdk, glib, graphene, gsk};
use std::cell::{Cell, RefCell};
use std::f64::consts::{PI, TAU};
use std::rc::{Rc, Weak};

type P = [f64; 2];

/// Piksler per millimeter i bildet av hele kortet.
const BASE: f64 = 8.0;
/// Største utsnitt som tegnes skarpt, piksler.
const PATCH: f64 = 2600.0;
const MOTOR_EXTENT: f64 = 25.0;

struct Tile {
    texture: gdk::MemoryTexture,
    rect: [f64; 4],
    scale: f64,
}

/// Det bildet viser. Endres noe her, tegnes det på nytt.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Look {
    motor: bool,
    back: bool,
    mask: Mask,
}

type OnComp = Box<dyn Fn(Option<usize>)>;
type OnHover = Box<dyn Fn(Option<usize>, [f64; 2])>;

pub struct FlatBoard {
    me: Weak<FlatBoard>,
    canvas: glib::WeakRef<Canvas>,
    look: Cell<Look>,
    base: RefCell<Option<(Look, Tile)>>,
    patch: RefCell<Option<(Look, Tile)>>,
    rotor_tex: RefCell<Option<gdk::MemoryTexture>>,
    rotor_on: Cell<bool>,
    spin: Cell<Spin>,
    since_draw: Cell<f32>,
    /// En tråd om gangen; det siste ønsket gjelder.
    busy: Cell<bool>,
    again: Cell<bool>,
    awake: Cell<bool>,
    selected: Cell<Option<usize>>,
    marked: RefCell<Vec<usize>>,
    overlay: RefCell<Overlay>,
    dim: Cell<f64>,
    hover: Cell<Option<usize>>,
    stage: Cell<gdk::RGBA>,
    accent: Cell<gdk::RGBA>,
    pub on_comp: RefCell<Option<OnComp>>,
    pub on_hover: RefCell<Option<OnHover>>,
}

impl FlatBoard {
    pub fn new(canvas: &Canvas) -> Rc<FlatBoard> {
        let f = Rc::new_cyclic(|me| FlatBoard {
            me: me.clone(),
            canvas: canvas.downgrade(),
            look: Cell::default(),
            base: RefCell::new(None),
            patch: RefCell::new(None),
            rotor_tex: RefCell::new(None),
            rotor_on: Cell::new(true),
            spin: Cell::default(),
            since_draw: Cell::new(0.0),
            busy: Cell::new(false),
            again: Cell::new(false),
            awake: Cell::new(false),
            selected: Cell::new(None),
            marked: RefCell::default(),
            overlay: RefCell::default(),
            dim: Cell::new(0.0),
            hover: Cell::new(None),
            stage: Cell::new(gdk::RGBA::BLACK),
            accent: Cell::new(gdk::RGBA::WHITE),
            on_comp: RefCell::new(None),
            on_hover: RefCell::new(None),
        });
        canvas.set_scene(f.clone());
        f
    }

    fn redraw(&self) {
        if let Some(c) = self.canvas.upgrade() {
            c.queue_draw();
        }
    }

    pub fn set_look(&self, subject: Subject, back: bool, mask: Mask) {
        let motor = subject == Subject::Motor;
        let old = self.look.replace(Look { motor, back: back && !motor, mask });
        if old != self.look.get() {
            self.hover.set(None);
            if old.motor != motor
                && let Some(c) = self.canvas.upgrade()
            {
                c.show_all();
            }
            self.request();
            self.redraw();
        }
    }

    pub fn set_rotor(&self, on: bool) {
        if self.rotor_on.replace(on) != on
            && self.look.get().motor
            && let Some(c) = self.canvas.upgrade()
        {
            c.show_all();
            c.queue_draw();
        }
    }

    pub fn set_colors(&self, stage: gdk::RGBA, accent: gdk::RGBA) {
        self.stage.set(stage);
        self.accent.set(accent);
        self.redraw();
    }

    pub fn set_marks(&self, selected: Option<usize>, marked: Vec<usize>, dim: f64, overlay: Overlay) {
        self.selected.set(selected);
        *self.marked.borrow_mut() = marked;
        self.dim.set(dim);
        let fresh = !overlay.routes.is_empty() && self.overlay.borrow().routes != overlay.routes;
        *self.overlay.borrow_mut() = overlay;
        if let Some(c) = self.canvas.upgrade() {
            if fresh {
                c.restart_reveal();
            }
            c.queue_draw();
        }
    }

    /// Rammen rundt en komponent i flatens enheter.
    pub fn rect_of(&self, comp: usize) -> [f64; 4] {
        rect(&parts::all()[comp], self.look.get().back)
    }

    pub fn spin_like(&self, fan: Fan) {
        let mut s = self.spin.get();
        s.set([fan; 2]);
        self.spin.set(s);
    }

    /// Rotoren `dt` sekunder videre. Gir `true` så lenge den går rundt.
    pub fn advance(&self, dt: f32, moving: bool) -> bool {
        if !self.look.get().motor || !self.rotor_on.get() {
            return false;
        }
        let mut s = self.spin.get();
        let turning = s.advance(dt, moving);
        self.spin.set(s);
        let waited = self.since_draw.get() + dt;
        if turning && waited >= 0.03 {
            self.since_draw.set(0.0);
            self.redraw();
        } else {
            self.since_draw.set(waited);
        }
        turning
    }

    /// Flaten vises: lag bildene. Skjult: slipp dem etter en stund ([`Self::release`]).
    pub fn set_awake(&self, on: bool) {
        self.awake.set(on);
        if on {
            self.request();
        }
    }

    pub fn release(&self) {
        self.base.borrow_mut().take();
        self.patch.borrow_mut().take();
        self.rotor_tex.borrow_mut().take();
    }

    /// Hva som mangler: hele bildet, eller et skarpt utsnitt.
    fn missing(&self) -> Option<([f64; 4], f64, bool)> {
        let look = self.look.get();
        let c = self.canvas.upgrade()?;
        let all = extent(look);
        let base = if look.motor { BASE * 4.0 } else { BASE };
        if self.base.borrow().as_ref().is_none_or(|b| b.0 != look) {
            return Some((all, base, true));
        }
        let view = c.view();
        let px = view.scale * f64::from(c.scale_factor());
        if px <= base * 1.1 {
            return None;
        }
        let size = c.extent_size();
        let (a, b) = (view.to_world(size, [0.0; 2]), view.to_world(size, size));
        let want = [a[0].max(all[0]), a[1].max(all[1]), b[0].min(all[2]), b[1].min(all[3])];
        if want[2] - want[0] < 0.5 || want[3] - want[1] < 0.5 {
            return None;
        }
        let fits = |t: &Tile| t.rect[0] <= want[0] + 0.01 && t.rect[1] <= want[1] + 0.01 && t.rect[2] >= want[2] - 0.01 && t.rect[3] >= want[3] - 0.01 && t.scale >= px * 0.9 && t.scale <= px * 2.2;
        if self.patch.borrow().as_ref().is_some_and(|p| p.0 == look && fits(&p.1)) {
            return None;
        }
        // Litt luft rundt, så en liten flytting ikke krever nytt bilde.
        let pad = [(want[2] - want[0]) * 0.12, (want[3] - want[1]) * 0.12];
        let r = [(want[0] - pad[0]).max(all[0]), (want[1] - pad[1]).max(all[1]), (want[2] + pad[0]).min(all[2]), (want[3] + pad[1]).min(all[3])];
        let scale = px.min(PATCH / (r[2] - r[0]).max(r[3] - r[1]));
        (scale > base).then_some((r, scale, false))
    }

    fn request(&self) {
        if !self.awake.get() {
            return;
        }
        if self.busy.get() {
            self.again.set(true);
            return;
        }
        let Some((r, scale, whole)) = self.missing() else { return };
        self.busy.set(true);
        self.again.set(false);
        let look = self.look.get();
        let me = self.me.clone();
        let need_rotor = look.motor && self.rotor_tex.borrow().is_none();
        prepare_text();
        let job = gtk::gio::spawn_blocking(move || (paint(look, r, scale), need_rotor.then(rotor_image).flatten()));
        glib::spawn_future_local(async move {
            let done = job.await;
            let Some(f) = me.upgrade() else { return };
            f.busy.set(false);
            let Ok((image, rotor)) = done else { return };
            if let Some(texture) = image.map(texture) {
                let tile = Some((look, Tile { texture, rect: r, scale }));
                if whole {
                    *f.base.borrow_mut() = tile;
                } else {
                    *f.patch.borrow_mut() = tile;
                }
            } else {
                return;
            }
            if let Some(r) = rotor {
                *f.rotor_tex.borrow_mut() = Some(texture(r));
            }
            f.redraw();
            f.request();
        });
    }

    fn at(&self, p: P, view: View) -> Option<usize> {
        let look = self.look.get();
        let slack = (4.0 / view.scale).min(0.6);
        if look.motor {
            return self.motor_at(p, slack);
        }
        let hit = |c: &Comp| {
            let r = rect(c, look.back);
            p[0] > r[0] - slack && p[0] < r[2] + slack && p[1] > r[1] - slack && p[1] < r[3] + slack
        };
        parts::all().iter().enumerate().filter(|(_, c)| !c.motor && c.back == look.back && hit(c)).min_by(|a, b| (a.1.w * a.1.h).total_cmp(&(b.1.w * b.1.h))).map(|(i, _)| i)
    }

    fn motor_at(&self, p: P, slack: f64) -> Option<usize> {
        let r = p[0].hypot(p[1]);
        if self.rotor_on.get() {
            return (r < l::FAN.r_rotor).then(|| parts::index("RT1")).flatten();
        }
        let small = parts::all().iter().enumerate().filter(|(_, c)| c.motor && !matches!(c.kind, Kind::Magnet | Kind::Bearing | Kind::Rotor)).find(|(_, c)| (p[0] - c.x).abs() < c.w / 2.0 + slack && (p[1] + c.y).abs() < c.h / 2.0 + slack).map(|(i, _)| i);
        small.or_else(|| {
            if r < mo::HOUSING_R {
                parts::index("BR1")
            } else if r > mo::MAGNET_R.0 && r < mo::MAGNET_R.1 {
                parts::index("MG1")
            } else {
                None
            }
        })
    }
}

fn extent(look: Look) -> [f64; 4] {
    if look.motor { [-MOTOR_EXTENT, -MOTOR_EXTENT, MOTOR_EXTENT, MOTOR_EXTENT] } else { [l::PCB_TEX.x0, -l::PCB_TEX.y1 - 1.6, l::PCB_TEX.x1, -l::PCB_TEX.y0] }
}

/// Fra kortets millimeter til flatens.
fn point(p: P, back: bool) -> P {
    [if back { l::PCB.1 - p[0] } else { p[0] }, -p[1]]
}

fn rect(c: &Comp, back: bool) -> [f64; 4] {
    let [x, y] = point([c.x, c.y], back);
    [x - c.w / 2.0, y - c.h / 2.0, x + c.w / 2.0, y + c.h / 2.0]
}

// ---------------------------------------------------------------- bildet

type Pixels = (i32, i32, Vec<u8>);

fn texture((w, h, data): Pixels) -> gdk::MemoryTexture {
    gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::B8g8r8a8Premultiplied, &glib::Bytes::from_owned(data), w as usize * 4)
}

fn finish(s: ImageSurface) -> Option<Pixels> {
    s.flush();
    let (w, h) = (s.width(), s.height());
    // ARGB32 har alltid stride 4 · bredden.
    s.take_data().ok().map(|d| (w, h, d.to_vec()))
}

/// Tegner `r` (flatens enheter) med `scale` piksler per millimeter.
fn paint(look: Look, r: [f64; 4], scale: f64) -> Option<Pixels> {
    let (w, h) = (((r[2] - r[0]) * scale).round().max(1.0), ((r[3] - r[1]) * scale).round().max(1.0));
    let matrix = if look.back { cairo::Matrix::new(-scale, 0.0, 0.0, -scale, (l::PCB.1 - r[0]) * scale, -r[1] * scale) } else { cairo::Matrix::new(scale, 0.0, 0.0, -scale, -r[0] * scale, -r[1] * scale) };
    let s = ImageSurface::create(Format::ARgb32, w as i32, h as i32).ok()?;
    {
        let cr = Context::new(&s).ok()?;
        let g = Pen { cr: &cr, back: look.back };
        if look.motor {
            cr.set_matrix(matrix);
            motor(&g, look.mask)?;
        } else {
            let maps = pcbtex::maps(w as i32, h as i32, matrix, look.back)?;
            let image = ImageSurface::create_for_data(pcbtex::compose(&maps, look.mask), Format::ARgb32, w as i32, h as i32, w as i32 * 4).ok()?;
            cr.set_source_surface(&image, 0.0, 0.0).ok()?;
            // Kilden står i piksler; konturen er i millimeter.
            cr.set_matrix(matrix);
            for (i, p) in l::pcb_outline().iter().enumerate() {
                if i == 0 { cr.move_to(p[0], p[1]) } else { cr.line_to(p[0], p[1]) }
            }
            cr.close_path();
            cr.fill().ok()?;
            board(&g, r);
        }
    }
    finish(s)
}

struct Pen<'a> {
    cr: &'a Context,
    back: bool,
}

impl Pen<'_> {
    fn ink(&self, c: u32) {
        let v = |s: u32| f64::from((c >> s) & 255) / 255.0;
        self.cr.set_source_rgb(v(16), v(8), v(0));
    }

    /// Rektangel om midtpunktet.
    fn slab(&self, x: f64, y: f64, w: f64, h: f64, c: u32) {
        self.ink(c);
        self.cr.rectangle(x - w / 2.0, y - h / 2.0, w, h);
        let _ = self.cr.fill();
    }

    fn rounded(&self, x: f64, y: f64, w: f64, h: f64, r: f64, c: u32) {
        let (a, b) = (w / 2.0 - r, h / 2.0 - r);
        self.ink(c);
        self.cr.new_sub_path();
        for (sx, sy, from) in [(1.0, 1.0, 0.0), (-1.0, 1.0, PI / 2.0), (-1.0, -1.0, PI), (1.0, -1.0, 1.5 * PI)] {
            self.cr.arc(x + a * sx, y + b * sy, r, from, from + PI / 2.0);
        }
        self.cr.close_path();
        let _ = self.cr.fill();
    }

    /// Kapsling: skygge, kropp og en lys kant øverst til venstre.
    #[allow(clippy::too_many_arguments)]
    fn body(&self, x: f64, y: f64, w: f64, h: f64, tall: f64, c: u32, edge: u32) {
        self.shade(x, y, w, h, tall);
        self.slab(x, y, w, h, edge);
        let t = (w.min(h) * 0.035).clamp(0.03, 0.16);
        let shift = if self.back { -t } else { t };
        self.slab(x + shift / 2.0, y - t / 2.0, w - t, h - t, c);
    }

    fn shade(&self, x: f64, y: f64, w: f64, h: f64, tall: f64) {
        let d = (tall * 0.09).min(0.6);
        self.cr.set_source_rgba(0.0, 0.0, 0.0, 0.42);
        self.cr.rectangle(x - w / 2.0 + if self.back { -d } else { d }, y - h / 2.0 - d, w, h);
        let _ = self.cr.fill();
    }

    fn dot(&self, x: f64, y: f64, r: f64, c: u32) {
        self.ink(c);
        circle(self.cr, x, y, r);
    }

    /// Tekst midt i (x, y), stående også på baksiden. `turn`: en kvart omdreining.
    #[allow(clippy::too_many_arguments)]
    fn text(&self, s: &str, x: f64, y: f64, size: f64, turn: bool, sans: bool, c: u32) {
        let _ = self.cr.save();
        self.cr.translate(x, y);
        self.cr.scale(if self.back { -1.0 } else { 1.0 }, -1.0);
        if turn {
            self.cr.rotate(-PI / 2.0);
        }
        self.ink(c);
        text_at(self.cr, s, 0.0, 0.0, size, if sans { SANS } else { MONO }, true, 0.5);
        let _ = self.cr.restore();
    }
}

const TIN: u32 = 0xc3c8cd;
const EPOXY: u32 = 0x17191c;
const EPOXY_EDGE: u32 = 0x34383e;
const PRINT: u32 = 0x9aa1a9;

fn board(g: &Pen, view: [f64; 4]) {
    for c in parts::all().iter().filter(|c| !c.motor && c.back == g.back) {
        let r = rect(c, g.back);
        if r[2] + 1.0 < view[0] || r[0] - 1.0 > view[2] || r[3] + 1.0 < view[1] || r[1] - 1.0 > view[3] {
            continue;
        }
        component(g, c);
    }
}

fn component(g: &Pen, c: &Comp) {
    let (x, y, w, h) = (c.x, c.y, c.w, c.h);
    let long = w >= h;
    match c.kind {
        Kind::Gpu => {
            g.body(x, y, w, h, 2.0, 0x16402b, 0x2b6a4a);
            for (px, py, vertical) in l::package_caps() {
                let (a, b) = if vertical { (0.5, 1.0) } else { (1.0, 0.5) };
                g.slab(px, py, a, b, TIN);
                g.slab(px, py, if vertical { a } else { a * 0.5 }, if vertical { b * 0.5 } else { b }, 0x94734a);
            }
            let (dw, dh) = (l::GPU.die_w, l::GPU.die_h);
            g.slab(x, y, dw + 1.0, dh + 1.0, 0x0d2418);
            g.body(x, y, dw, dh, 1.2, 0x4c535c, 0x7b848e);
            g.text("GPU", x, y, 3.4, false, true, 0x9ba4ae);
            g.dot(x - w / 2.0 + 1.7, y + h / 2.0 - 1.7, 0.55, 0xd9aa55);
        }
        Kind::Memory => {
            g.body(x, y, w, h, 1.2, EPOXY, EPOXY_EDGE);
            let turn = h > w;
            let (dx, dy) = if turn { (1.0, 0.0) } else { (0.0, 1.0) };
            g.text("GDDR6", x - dx * 1.4, y + dy * 1.4, 2.1, turn, true, PRINT);
            g.text(&c.id, x + dx * 1.7, y - dy * 1.7, 1.5, turn, false, 0x6d747c);
            g.dot(x - w / 2.0 + 1.3, y + h / 2.0 - 1.3, 0.38, 0x4a4f56);
        }
        Kind::Coil => {
            let small = w < 8.0;
            let lead = if small { 0.5 } else { 1.1 };
            for side in [-1.0, 1.0] {
                g.slab(x + side * (w / 2.0 - lead / 2.0), y, lead, h * 0.62, TIN);
            }
            let bw = w - lead * 1.1;
            g.shade(x, y, bw, h, 6.0);
            g.rounded(x, y, bw, h, h * 0.09, 0x767c84);
            g.rounded(x, y, bw - 0.36, h - 0.36, h * 0.08, 0x545a62);
            g.text(if small { "2R0" } else { "R22" }, x, y, h * 0.26, false, true, 0xc9ced4);
        }
        Kind::PowerStage => {
            for k in 0..8 {
                let along = (f64::from(k) - 3.5) * 0.65;
                g.slab(x, y + along, w + 0.5, 0.32, TIN);
            }
            g.body(x, y, w - 0.3, h, 1.0, EPOXY, EPOXY_EDGE);
            g.text("50A", x, y + 0.5, 1.25, false, false, PRINT);
            g.text(&c.id, x, y - 1.3, 0.95, false, false, 0x6d747c);
            g.dot(x - w / 2.0 + 0.9, y + h / 2.0 - 0.8, 0.26, 0x5b6169);
        }
        Kind::PolyCap => {
            g.shade(x, y, w, h, 5.0);
            g.rounded(x, y, w, h, 0.7, 0x24272b);
            let r = w / 2.0 - 0.22;
            g.dot(x, y, r, 0x8d949c);
            g.dot(x, y, r - 0.16, 0xc6cbd0);
            // Minussiden er mørk.
            g.ink(0x2d3136);
            g.cr.new_sub_path();
            g.cr.arc(x, y, r - 0.16, PI * 0.68, PI * 1.32);
            g.cr.close_path();
            let _ = g.cr.fill();
            g.text(c.value.split(' ').next().unwrap_or(""), x + 0.55, y, 1.45, false, true, 0x3a3f45);
        }
        Kind::Mlcc | Kind::Resistor => {
            let (core, edge) = if c.kind == Kind::Mlcc { (0x9c774a, 0xb98f5d) } else { (0x1b1d20, 0x3c4046) };
            g.shade(x, y, w, h, 1.4);
            g.slab(x, y, w, h, TIN);
            let (bw, bh) = if long { (w * 0.52, h) } else { (w, h * 0.52) };
            g.slab(x, y, bw, bh, edge);
            let t = w.min(h) * 0.12;
            g.slab(x, y, bw - if long { 0.0 } else { t }, bh - if long { t } else { 0.0 }, core);
        }
        Kind::Shunt | Kind::Fuse => {
            let shunt = c.kind == Kind::Shunt;
            g.shade(x, y, w, h, 1.5);
            g.slab(x, y, w, h, TIN);
            let bh = h * if shunt { 0.6 } else { 0.66 };
            g.slab(x, y, w * 0.98, bh, if shunt { 0x1b1d20 } else { 0xcfc8b4 });
            g.text(if shunt { "R005" } else { "15A" }, x, y, w * 0.4, true, true, if shunt { 0xd4d8dc } else { 0x3b3a34 });
        }
        Kind::Crystal => {
            g.shade(x, y, w, h, 1.0);
            g.rounded(x, y, w, h, 0.3, 0x8d949c);
            g.rounded(x, y, w - 0.3, h - 0.3, 0.25, 0xc6cbd0);
            g.text("27.00", x, y, 0.8, false, false, 0x3a3f45);
        }
        Kind::PowerPlug => {
            g.body(x, y, w, h, 7.0, 0x1b1d20, 0x44494f);
            let pins = if c.id == "J2" { 8 } else { 6 };
            let n = pins / 2;
            for k in 0..n {
                let px = x + (f64::from(k) - f64::from(n - 1) / 2.0) * 4.2;
                for py in [y - 2.6, y + 1.6] {
                    g.rounded(px, py, 3.5, 3.5, 0.5, 0x060708);
                    g.slab(px, py, 1.1, 1.1, 0xb99a5a);
                }
            }
            g.slab(x, y + h / 2.0 - 1.0, 4.6, 1.3, 0x3a3f45);
        }
        Kind::VideoPort => {
            g.shade(x, y, w, h, 5.0);
            g.slab(x, y, w, h, 0x7e858d);
            g.slab(x + 0.1, y, w - 0.5, h - 0.5, 0xa7adb4);
            for side in [-1.0, 1.0] {
                for k in 0..2 {
                    g.slab(x - 2.0 + f64::from(k) * 6.0, y + side * (h / 2.0 - 1.3), 2.6, 0.5, 0x6d747c);
                }
            }
            g.text(c.value, x, y, if h < 10.0 { 1.9 } else { 2.2 }, h > 10.0 && c.value.len() > 6, true, 0x3a3f45);
        }
        Kind::Header => {
            g.body(x, y, w, h, 3.0, 0xd9d5c8, 0xf0ede4);
            g.slab(x, y, w - 0.9, h - 0.9, 0x8e8b80);
            for k in 0..4 {
                let px = x + (f64::from(k) - 1.5) * 2.0;
                g.slab(px, y, 0.75, 0.75, 0xd9aa55);
            }
        }
        Kind::EdgePlug | Kind::TestPad => {}
        Kind::MotorDriver | Kind::Hall | Kind::Winding | Kind::Magnet | Kind::Bearing | Kind::Rotor => {}
        _ => {
            // De integrerte kretsene.
            let Some(ic) = l::ICS.iter().find(|i| i.reference == c.id) else { return };
            for (px, py, vertical) in pcbtex::ic_pins(ic) {
                let soic = ic.reference == "U12";
                let (a, b) = if soic { (0.42, 1.1) } else { (0.26, 0.62) };
                g.slab(x + px, y + py, if vertical { a } else { b }, if vertical { b } else { a }, TIN);
            }
            g.body(x, y, w, h, 1.0, EPOXY, EPOXY_EDGE);
            g.text(ic.label, x, y, (w * 1.35 / ic.label.len() as f64).min(h * 0.32), false, true, PRINT);
            g.dot(x - w / 2.0 + 0.6, y + h / 2.0 - 0.6, 0.2, 0x5b6169);
        }
    }
}

/// Motoren uten rotor: driverkort, stator, viklinger, magnetring og lager.
fn motor(g: &Pen, mask: Mask) -> Option<()> {
    let cr = g.cr;
    let disc = |r: f64, c: u32| g.dot(0.0, 0.0, r, c);
    // Viftehuset bak, med tre armer.
    for k in 0..3 {
        let a = PI / 6.0 + f64::from(k) * TAU / 3.0;
        let _ = cr.save();
        cr.rotate(a);
        g.slab(MOTOR_EXTENT, 0.0, MOTOR_EXTENT, 5.0, 0x24272b);
        g.slab(MOTOR_EXTENT, 0.0, MOTOR_EXTENT, 4.4, 0x1b1d20);
        let _ = cr.restore();
    }
    disc(23.4, 0x2d3136);
    disc(23.0, 0x1b1d20);
    // Driverkortet: samme tegning som i 3D.
    let image = pcbtex::motor_image();
    let n = image.w;
    let row = n as usize * 4;
    let mut rgba = Vec::with_capacity(image.rgba.len());
    image.rgba.chunks_exact(row).rev().for_each(|line| rgba.extend_from_slice(line));
    let maps = pcbtex::Maps { w: n, h: n, rgba };
    let s = ImageSurface::create_for_data(pcbtex::compose(&maps, mask), Format::ARgb32, n, n, n * 4).ok()?;
    let _ = cr.save();
    let k = 2.0 * mo::PCB_R.1 / f64::from(n);
    cr.arc(0.0, 0.0, mo::PCB_R.1, 0.0, TAU);
    cr.clip();
    cr.translate(-mo::PCB_R.1, mo::PCB_R.1);
    cr.scale(k, -k);
    cr.set_source_surface(&s, 0.0, 0.0).ok()?;
    let _ = cr.paint();
    let _ = cr.restore();
    // Driverbrikken, Hall-sensoren og kondensatorene.
    let (dx, dy, ds) = mo::DRIVER;
    g.body(dx, dy, ds, ds, 1.0, EPOXY, EPOXY_EDGE);
    g.text("3PH", dx, dy, 1.2, false, true, PRINT);
    for (x, y) in mo::CAPS {
        g.slab(x, y, 1.7, 0.9, TIN);
        g.slab(x, y, 0.9, 0.9, 0x9c774a);
    }
    for (k, (x, _)) in mo::WIRES.into_iter().enumerate() {
        let c = [0x3a3f45, 0xc23b2e, 0xd9b51c, 0x2f7fd0][k];
        g.ink(c);
        cr.set_line_width(1.15);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.move_to(x, mo::WIRE_Y);
        cr.line_to(x * 1.05, MOTOR_EXTENT + 2.0);
        let _ = cr.stroke();
        g.dot(x, mo::WIRE_Y, 0.85, TIN);
    }
    // Statoren: seks poler med blikk og kobber.
    for i in 0..mo::POLES {
        let _ = cr.save();
        cr.rotate(mo::pole_angle(i));
        let (r0, r1) = mo::COIL_R;
        g.slab((r1 + 6.0) / 2.0, 0.0, r1 - 6.0 + 1.0, 2.6, 0x767c84);
        // Polskoen følger magnetringen.
        g.ink(0x8d949c);
        cr.new_sub_path();
        cr.arc(0.0, 0.0, mo::TOOTH_R, -0.42, 0.42);
        cr.arc_negative(0.0, 0.0, mo::TOOTH_R - 2.0, 0.42, -0.42);
        cr.close_path();
        let _ = cr.fill();
        g.shade((r0 + r1) / 2.0, 0.0, r1 - r0, mo::COIL_W, 6.0);
        g.rounded((r0 + r1) / 2.0, 0.0, r1 - r0, mo::COIL_W, 0.9, 0x7a3f1c);
        let turns = 11;
        let pitch = (r1 - r0 - 0.5) / f64::from(turns);
        for t in 0..turns {
            let x = r0 + 0.25 + pitch * (f64::from(t) + 0.5);
            g.rounded(x, 0.0, pitch * 0.82, mo::COIL_W - 0.2, pitch * 0.4, 0xb8683a);
            g.rounded(x - pitch * 0.12, 0.0, pitch * 0.3, mo::COIL_W - 0.9, pitch * 0.14, 0xe0986a);
        }
        let _ = cr.restore();
    }
    let (hx, hy) = mo::HALL;
    g.body(hx, hy, 2.9, 1.6, 1.0, EPOXY, EPOXY_EDGE);
    g.text("H", hx, hy, 1.0, false, true, PRINT);
    // Magnetringen følger rotoren, men vises her så du ser hvor den går.
    for k in 0..8 {
        let (a, b) = (f64::from(k) / 8.0 * TAU, f64::from(k + 1) / 8.0 * TAU);
        g.cr.set_source_rgba(if k % 2 == 0 { 0.62 } else { 0.30 }, 0.36, if k % 2 == 0 { 0.32 } else { 0.62 }, 0.5);
        cr.new_sub_path();
        cr.arc(0.0, 0.0, mo::MAGNET_R.1, a + 0.012, b - 0.012);
        cr.arc_negative(0.0, 0.0, mo::MAGNET_R.0, b - 0.012, a + 0.012);
        cr.close_path();
        let _ = cr.fill();
        let m = (a + b) / 2.0;
        let r = (mo::MAGNET_R.0 + mo::MAGNET_R.1) / 2.0;
        g.text(if k % 2 == 0 { "N" } else { "S" }, m.cos() * r, m.sin() * r, 1.5, false, true, 0xe8eaed);
    }
    // Lagerhuset, kuleringen og akselen.
    disc(6.2, 0x565c64);
    disc(5.9, 0x767c84);
    disc(mo::HOUSING_R, 0x2d3136);
    for k in 0..9 {
        let a = f64::from(k) / 9.0 * TAU;
        g.dot(a.cos() * 2.9, a.sin() * 2.9, 0.62, TIN);
    }
    disc(1.9, 0x565c64);
    disc(1.6, 0xc6cbd0);
    Some(())
}

const ROTOR_PX: i32 = 1400;

/// Viftehjulet: nav og elleve blader.
fn rotor_image() -> Option<Pixels> {
    let s = ImageSurface::create(Format::ARgb32, ROTOR_PX, ROTOR_PX).ok()?;
    {
        let cr = Context::new(&s).ok()?;
        let half = f64::from(ROTOR_PX) / 2.0;
        let k = (half - 2.0) / l::FAN.r_rotor;
        cr.translate(half, half);
        cr.scale(k, -k);
        let g = Pen { cr: &cr, back: false };
        let (r0, r1) = (l::FAN.r_hub + 6.0, l::FAN.r_rotor);
        for b in 0..l::FAN.blades {
            let _ = cr.save();
            cr.rotate(b as f64 / l::FAN.blades as f64 * TAU);
            let at = |r: f64, a: f64| (r * a.cos(), r * a.sin());
            let blade = |inset: f64| {
                let (p0, p1, p2, p3) = (at(r0 - 1.0, inset), at(r1, 0.30 + inset * 0.6), at(r1, 0.72 - inset * 0.6), at(r0 - 1.0, 0.46 - inset));
                let (c0, c1) = (at((r0 + r1) / 2.0, 0.02 + inset), at((r0 + r1) / 2.0, 0.56 - inset));
                cr.move_to(p0.0, p0.1);
                cr.curve_to(c0.0, c0.1, c0.0, c0.1, p1.0, p1.1);
                cr.arc(0.0, 0.0, r1, 0.30 + inset * 0.6, 0.72 - inset * 0.6);
                cr.line_to(p2.0, p2.1);
                cr.curve_to(c1.0, c1.1, c1.0, c1.1, p3.0, p3.1);
                cr.close_path();
            };
            g.ink(0x565c64);
            blade(0.0);
            let _ = cr.fill();
            g.ink(0x33373d);
            blade(0.018);
            let _ = cr.fill();
            let _ = cr.restore();
        }
        g.dot(0.0, 0.0, mo::CUP_R + 0.4, 0x565c64);
        g.dot(0.0, 0.0, mo::CUP_R, 0x24272b);
        g.ink(0x3a3f45);
        cr.set_line_width(0.35);
        for r in [18.5, 12.0] {
            cr.new_sub_path();
            cr.arc(0.0, 0.0, r, 0.0, TAU);
            let _ = cr.stroke();
        }
        // Ett merke, så dreiningen kan følges.
        g.rounded(15.2, 0.0, 3.6, 1.1, 0.5, 0xc6cbd0);
    }
    finish(s)
}

// ---------------------------------------------------------------- flaten

fn rgba(cr: &Context, c: [f32; 3], a: f64) {
    cr.set_source_rgba(c[0].into(), c[1].into(), c[2].into(), a);
}

impl Scene for FlatBoard {
    fn extent(&self) -> [f64; 4] {
        // Bladene går utenfor motoren.
        if self.look.get().motor && self.rotor_on.get() {
            let r = l::FAN.r_rotor + 1.0;
            return [-r, -r, r, r];
        }
        extent(self.look.get())
    }

    fn max_scale(&self) -> f64 {
        if self.look.get().motor { 60.0 } else { 70.0 }
    }

    fn draw(&self, s: &gtk::Snapshot, view: View, canvas: &Canvas, reveal: f64) {
        let size = canvas.extent_size();
        let bounds = graphene::Rect::new(0.0, 0.0, size[0] as f32, size[1] as f32);
        s.append_color(&self.stage.get(), &bounds);
        let look = self.look.get();
        let place = |r: [f64; 4]| {
            let (a, b) = (view.to_screen(size, [r[0], r[1]]), view.to_screen(size, [r[2], r[3]]));
            graphene::Rect::new(a[0] as f32, a[1] as f32, (b[0] - a[0]) as f32, (b[1] - a[1]) as f32)
        };
        let base = self.base.borrow();
        // Til det nye bildet er klart, står det gamle av samme side.
        let Some((_, tile)) = base.as_ref().filter(|b| b.0.motor == look.motor && b.0.back == look.back) else { return };
        s.append_scaled_texture(&tile.texture, gsk::ScalingFilter::Trilinear, &place(tile.rect));
        if let Some((_, p)) = self.patch.borrow().as_ref().filter(|p| p.0 == look && view.scale > tile.scale / 2.0) {
            s.append_scaled_texture(&p.texture, gsk::ScalingFilter::Trilinear, &place(p.rect));
        }
        if look.motor && self.rotor_on.get() {
            if let Some(t) = self.rotor_tex.borrow().as_ref() {
                let r = l::FAN.r_rotor;
                let c = view.to_screen(size, [0.0; 2]);
                s.save();
                s.translate(&graphene::Point::new(c[0] as f32, c[1] as f32));
                s.rotate(self.spin.get().angle[0].to_degrees());
                let r = (r * view.scale) as f32;
                s.append_scaled_texture(t, gsk::ScalingFilter::Trilinear, &graphene::Rect::new(-r, -r, 2.0 * r, 2.0 * r));
                s.restore();
            }
            return;
        }
        let overlay = self.overlay.borrow();
        let marked = self.marked.borrow();
        let (selected, hover) = (self.selected.get(), self.hover.get());
        if overlay.is_empty() && selected.is_none() && hover.is_none() && self.dim.get() == 0.0 {
            return;
        }
        let cr = s.append_cairo(&bounds);
        cr.translate(size[0] / 2.0 - view.center[0] * view.scale, size[1] / 2.0 - view.center[1] * view.scale);
        cr.scale(view.scale, view.scale);
        cr.set_line_join(cairo::LineJoin::Round);
        let px = 1.0 / view.scale;
        let comps = parts::all();
        let here = |i: usize| comps[i].motor == look.motor && (look.motor || comps[i].back == look.back);
        let trace = |i: usize, grow: f64| {
            let r = rect(&comps[i], look.back);
            // Ringene er runde.
            if matches!(comps[i].kind, Kind::Magnet | Kind::Bearing | Kind::Rotor) {
                cr.new_sub_path();
                cr.arc(0.0, 0.0, (r[2] - r[0]) / 2.0 + grow, 0.0, TAU);
                cr.close_path();
            } else {
                cr.rectangle(r[0] - grow, r[1] - grow, r[2] - r[0] + 2.0 * grow, r[3] - r[1] + 2.0 * grow);
            }
        };
        if self.dim.get() > 0.0 {
            // Resten dempes, med hull der noe er merket.
            cr.push_group();
            let e = extent(look);
            cr.rectangle(e[0] - 2.0, e[1] - 2.0, e[2] - e[0] + 4.0, e[3] - e[1] + 4.0);
            let bg = self.stage.get();
            cr.set_source_rgb(bg.red().into(), bg.green().into(), bg.blue().into());
            let _ = cr.fill();
            cr.set_operator(cairo::Operator::Clear);
            for i in marked.iter().copied().chain(selected).filter(|i| here(*i)) {
                trace(i, 0.25);
                let _ = cr.fill();
            }
            let _ = cr.pop_group_to_source();
            cr.set_operator(cairo::Operator::Over);
            let _ = cr.paint_with_alpha(self.dim.get());
        }
        if !look.back && !look.motor {
            let total: f64 = overlay.routes.iter().map(|r| length(&r.pts)).sum();
            let mut left = total * reveal;
            for r in &overlay.routes {
                if left <= 0.0 {
                    break;
                }
                let c = overlay::color(r.family, true);
                for (w, a) in [(r.width, 0.34), ((r.width * 0.3).max(1.6 * px).min(r.width), 1.0)] {
                    rgba(&cr, c, a);
                    cr.set_line_width(w.max(2.0 * px));
                    cr.set_line_cap(cairo::LineCap::Butt);
                    if r.inner {
                        cr.set_dash(&[1.0, 0.7], 0.0);
                    }
                    partial(&cr, &r.pts, left);
                    let _ = cr.stroke();
                    cr.set_dash(&[], 0.0);
                }
                left -= length(&r.pts);
            }
        }
        for (i, f) in overlay.frames.iter().filter(|(i, _)| here(*i)) {
            rgba(&cr, overlay::color(*f, true), 1.0);
            let w = (comps[*i].w.min(comps[*i].h) * 0.08).clamp(0.06, 0.4).max(1.3 * px);
            cr.set_line_width(w);
            trace(*i, w * 0.9);
            let _ = cr.stroke();
        }
        let a = self.accent.get();
        for (i, strong) in hover.map(|i| (i, false)).into_iter().chain(selected.map(|i| (i, true))).filter(|(i, _)| here(*i)) {
            cr.set_source_rgba(a.red().into(), a.green().into(), a.blue().into(), if strong { 1.0 } else { 0.6 });
            let w = if strong { (2.2 * px).max(0.05) } else { 1.4 * px };
            cr.set_line_width(w);
            trace(i, w + 2.0 * px);
            let _ = cr.stroke();
        }
    }

    fn hover(&self, at: Option<P>, view: View, screen: [f64; 2]) -> bool {
        let now = at.and_then(|p| self.at(p, view));
        if let Some(f) = self.on_hover.borrow().as_ref() {
            f(now, screen);
        }
        self.hover.replace(now) != now
    }

    fn click(&self, at: P, view: View) {
        if let Some(f) = self.on_comp.borrow().as_ref() {
            f(self.at(at, view));
        }
    }

    fn settled(&self, _view: View, _canvas: &Canvas) {
        self.request();
    }
}

fn length(p: &[P]) -> f64 {
    p.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum()
}

/// Banen fram til `left` millimeter (y snus til flatens retning).
fn partial(cr: &Context, pts: &[P], mut left: f64) {
    cr.move_to(pts[0][0], -pts[0][1]);
    for s in pts.windows(2) {
        let l = length(s);
        let t = (left / l.max(1e-9)).min(1.0);
        cr.line_to(s[0][0] + (s[1][0] - s[0][0]) * t, -(s[0][1] + (s[1][1] - s[0][1]) * t));
        left -= l;
        if left <= 0.0 {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bildene_tegnes_for_begge_sidene_og_motoren() {
        for (motor, back) in [(false, false), (false, true), (true, false)] {
            let look = Look { motor, back, mask: Mask::Green };
            let e = extent(look);
            let (w, h, data) = paint(look, e, 2.0).unwrap();
            assert_eq!(data.len(), (w * h * 4) as usize);
            assert!((f64::from(w) - (e[2] - e[0]) * 2.0).abs() <= 1.0);
            // Noe er tegnet, og hjørnet utenfor kontaktfingrene er tomt.
            assert!(data.chunks_exact(4).filter(|p| p[3] == 255).count() > data.len() / 16);
            assert_eq!(data[(h as usize - 2) * w as usize * 4 + 3], 0);
        }
    }

    #[test]
    fn baksiden_er_speilvendt() {
        let c = parts::get("C1").unwrap();
        let (front, back) = (rect(c, false), rect(c, true));
        assert!((front[0] - (l::PCB.1 - back[2])).abs() < 1e-9);
        assert_eq!(front[1], back[1]);
    }

    #[test]
    fn rotoren_har_gjennomsiktig_luft_mellom_bladene() {
        let (w, _, data) = rotor_image().unwrap();
        let clear = data.chunks_exact(4).filter(|p| p[3] == 0).count();
        assert!(clear > (w * w) as usize / 5 && clear < (w * w) as usize * 7 / 10, "{clear}");
    }
}
