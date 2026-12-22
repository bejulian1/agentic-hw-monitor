//! 2D-visningen: kabinettet i tverrsnitt sett fra siden, tegnet med cairo ut
//! fra de samme målene som 3D-modellen. Hver del er en flate med en tegning
//! og en egen treffflate, så alt som kan velges i 3D, kan velges her.
//!
//! Eksploderingen går i planet: radiatoren og viftene opp (eller ut foran),
//! strømforsyningen ut bak, skjermkortet ned og kjøleren til siden, så
//! prosessoren synes.

use super::layout::{self, Case, FAN_T, Form, HDD, Layer, PSU, RAD_T, Rect, SSD, WALL};
use super::parts::Comp;
use super::{Config, Found, Hide, Labels, model, textures};
use crate::motion::Level;
use gtk::cairo::{Context, ImageSurface};
use gtk::prelude::*;
use gtk::{gdk, glib};
use rigg_core::tr;
use std::cell::{Cell, RefCell};
use std::f64::consts::{PI, TAU};
use std::rc::Rc;

/// Hva flaten tegnes som.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Case,
    Glass,
    Front,
    Top,
    /// Vifte sett fra kanten; `true` når den står på høykant.
    Fan(bool),
    Radiator(bool),
    Hoses,
    Cables,
    Shroud,
    Psu,
    Hdd,
    Ssd,
    Board,
    /// En del på hovedkortet (tegnes i kortets mål).
    Fixed,
    Cpu,
    Ram,
    Nvme,
    Cover,
    Gpu,
    Pump,
    Tower,
}

/// En flate i visningen: kabinettets mål, men med y nedover.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub comp: Comp,
    pub kind: Kind,
    pub r: Rect,
}

/// Hvor et lag flyttes i planet ved 100 % (x mot fronten, y nedover).
fn travel(layer: Layer, cfg: &Config) -> (f64, f64) {
    let front = cfg.aio && !cfg.top;
    match layer {
        Layer::Front => (if front { 205.0 } else { 75.0 }, 0.0),
        Layer::Top => (0.0, if cfg.aio && cfg.top { -160.0 } else { -45.0 }),
        Layer::Push => if cfg.top { (0.0, -46.0) } else { (165.0, 0.0) },
        Layer::Rad => if cfg.top { (0.0, -83.0) } else { (122.0, 0.0) },
        Layer::Pull => if cfg.top { (0.0, -120.0) } else { (80.0, 0.0) },
        Layer::FanFront => (38.0, 0.0),
        Layer::FanRear => (-165.0, 0.0),
        Layer::Cooler => (if cfg.aio { -166.0 } else { -192.0 }, 0.0),
        Layer::Ram(i) => (95.0 + 9.0 * f64::from(i), 0.0),
        Layer::M2Cover => (0.0, -25.0),
        Layer::Gpu => (0.0, match cfg.form {
            Form::Atx => 152.0,
            Form::Matx => 100.0,
            Form::Itx => 84.0,
        }),
        Layer::Psu => (-178.0, 0.0),
        Layer::Shroud => (0.0, 178.0),
        Layer::Hdd(_) => (0.0, 72.0),
        Layer::Ssd(_) => (64.0, 0.0),
        _ => (0.0, 0.0),
    }
}

fn moved(r: Rect, layer: Layer, cfg: &Config, e: f64) -> Rect {
    let k = layout::progress(layer, cfg, e);
    let (x, y) = travel(layer, cfg);
    Rect::new(r.x + x * k, r.y + y * k, r.w, r.h)
}

/// Rektangelet rundt et punkt i kabinettet (y opp) som flate (y ned).
fn around(cx: f64, cy: f64, w: f64, h: f64) -> Rect {
    Rect::new(cx - w / 2.0, -cy - h / 2.0, w, h)
}

/// Alle flatene, bakerst først.
pub fn items(cfg: &Config, c: &Case, e: f64, hide: Hide) -> Vec<Item> {
    let bd = &c.board;
    let on = |r: &Rect| Rect::new(c.bx + r.x, -c.by + r.y, r.w, r.h);
    let mut v: Vec<Item> = Vec::new();
    let mut add = |comp: Comp, kind: Kind, r: Rect, layer: Layer| {
        if !hide.hides(comp) {
            v.push(Item { comp, kind, r: moved(r, layer, cfg, e) });
        }
    };
    let (l, h) = (c.l / 2.0, c.h / 2.0);
    add(Comp::Case, Kind::Case, Rect::new(-l, -h, c.l, c.h), Layer::Frame);
    add(Comp::Glass, Kind::Glass, Rect::new(-l, -h, c.l, c.h), Layer::Frame);
    add(Comp::Front, Kind::Front, Rect::new(l + 1.0, -h, 14.0, c.h), Layer::Front);
    add(Comp::Top, Kind::Top, Rect::new(-l + 18.0, -h - 6.0, c.l - 54.0, 5.0), Layer::Top);
    let rf = c.rear_fan();
    add(Comp::Fans, Kind::Fan(true), around(rf[0], rf[1], FAN_T, 120.0), Layer::FanRear);
    if !cfg.aio || cfg.top {
        for (y, size) in model::front_fans(c, cfg.form) {
            add(Comp::Fans, Kind::Fan(true), around(l - WALL - FAN_T / 2.0, y, FAN_T, size), Layer::FanFront);
        }
    }
    add(Comp::Cables, Kind::Cables, on(&Rect::new(bd.w + 6.0, bd.atx24.y - 4.0, 18.0, bd.atx24.h + 8.0)), Layer::Frame);
    let pc = layout::psu_center(c);
    add(Comp::Cables, Kind::Cables, around(pc[0] + PSU[0] / 2.0 + 30.0, pc[1] + 4.0, 56.0, 44.0), Layer::Frame);
    if cfg.shroud {
        add(Comp::Shroud, Kind::Shroud, Rect::new(-l + WALL, -c.shroud_y, c.l - 2.0 * WALL, layout::SHROUD_H), Layer::Shroud);
    }
    add(Comp::Psu, Kind::Psu, around(pc[0], pc[1], PSU[0], PSU[1]), Layer::Psu);
    for i in 0..cfg.hdd as usize {
        let p = layout::hdd_center(c, i);
        // De bakerste diskene stikker fram i stabelen.
        let back = if i >= 2 { -14.0 } else { 0.0 };
        add(Comp::Hdd, Kind::Hdd, around(p[0] + back, p[1] + if i >= 2 { 5.0 } else { 0.0 }, HDD[0], HDD[1]), Layer::Hdd(i as u8));
    }
    for i in (0..cfg.ssd as usize).rev() {
        let p = layout::ssd_center(c, i);
        let o = if i == 2 { 9.0 } else { 0.0 };
        add(Comp::Ssd, Kind::Ssd, around(p[0] + o, p[1] + o, SSD[0], SSD[1]), Layer::Ssd(i as u8));
    }
    add(Comp::Board, Kind::Board, on(&Rect::new(0.0, 0.0, bd.w, bd.h)), Layer::Board);
    let pad = |r: &Rect, p: f64| Rect::new(r.x - p, r.y - p, r.w + 2.0 * p, r.h + 2.0 * p);
    let mut fixed = |comp: Comp, r: &Rect| add(comp, Kind::Fixed, on(r), Layer::Board);
    for r in &bd.chokes {
        fixed(Comp::Power, r);
    }
    for (x, y, r) in &bd.caps {
        fixed(Comp::Power, &Rect::new(x - r, y - r, 2.0 * r, 2.0 * r));
    }
    for r in &bd.vrm {
        fixed(Comp::Vrm, r);
    }
    fixed(Comp::Socket, &bd.socket);
    fixed(Comp::Chipset, &bd.chipset);
    bd.dimm.iter().for_each(|r| fixed(Comp::DimmSlots, r));
    bd.x16.iter().chain(&bd.x1).for_each(|r| fixed(Comp::Pcie, r));
    bd.m2.iter().for_each(|r| fixed(Comp::M2, &Rect::new(r.x - 3.0, r.y, 7.0, r.h)));
    bd.sata.iter().for_each(|r| fixed(Comp::Sata, r));
    fixed(Comp::Atx24, &bd.atx24);
    bd.eps.iter().for_each(|r| fixed(Comp::Eps, r));
    fixed(Comp::Battery, &Rect::new(bd.battery.0 - 10.5, bd.battery.1 - 10.5, 21.0, 21.0));
    fixed(Comp::Audio, &Rect::new(bd.audio.x + 4.0, bd.audio.y + 4.0, 12.0, 12.0));
    for (x, y, r) in &bd.audio_caps {
        fixed(Comp::Audio, &Rect::new(x - r, y - r, 2.0 * r, 2.0 * r));
    }
    fixed(Comp::Bios, &pad(&bd.bios, 0.0));
    bd.headers.iter().for_each(|r| fixed(Comp::Headers, r));
    fixed(Comp::Io, &bd.io);
    let s = bd.socket;
    add(Comp::Cpu, Kind::Cpu, on(&Rect::new(s.cx() - 19.5, s.cy() - 22.5, 39.0, 45.0)), Layer::Cpu);
    for (i, r) in bd.m2.iter().enumerate() {
        if i < cfg.nvme as usize {
            add(Comp::Nvme, Kind::Nvme, on(&Rect::new(r.x, r.y + 0.5, 80.0, 22.0)), Layer::Nvme);
        }
        add(Comp::M2, Kind::Cover, on(&Rect::new(r.x + 3.6, r.y + 0.3, r.w - 7.0, 22.4)), Layer::M2Cover);
    }
    for (i, slot) in model::ram_slots(cfg).into_iter().enumerate() {
        let r = bd.dimm[slot];
        add(Comp::Ram, Kind::Ram, on(&Rect::new(r.cx() - 3.6, r.cy() - 66.5, 7.2, 133.0)), Layer::Ram(i as u8));
    }
    if cfg.gpu_fans > 0 {
        let g = layout::gpu_center(c, cfg);
        let s = layout::gpu_size(cfg.gpu_fans);
        add(Comp::Gpu, Kind::Gpu, around(g[0], g[1], s[0], s[2]), Layer::Gpu);
    }
    let k = c.socket();
    if cfg.aio {
        let r = layout::radiator(cfg.radiator);
        let place = layout::rad_place(c, cfg).m;
        let at = |x: f64, z: f64| {
            let p = place.transform_point3(glam::Vec3::new(x as f32, 0.0, z as f32));
            (f64::from(p.x), f64::from(p.y))
        };
        let gap = (RAD_T + FAN_T) / 2.0;
        let start = -(r.fan * (r.fans as f64 - 1.0)) / 2.0;
        for i in 0..r.fans {
            for (comp, layer, z) in [(Comp::Push, Layer::Push, -gap), (Comp::Pull, Layer::Pull, gap)] {
                if comp == Comp::Pull && !cfg.push_pull {
                    continue;
                }
                let (x, y) = at(start + r.fan * i as f64, z);
                add(comp, Kind::Fan(!cfg.top), if cfg.top { around(x, y, r.fan, FAN_T) } else { around(x, y, FAN_T, r.fan) }, layer);
            }
        }
        let (x, y) = at(0.0, 0.0);
        add(Comp::Radiator, Kind::Radiator(!cfg.top), if cfg.top { around(x, y, r.len, RAD_T) } else { around(x, y, RAD_T, r.len) }, Layer::Rad);
        let hose = hose_path(cfg, c, e);
        if !hide.hides(Comp::Hoses) {
            let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
            for p in &hose {
                lo = (lo.0.min(p.0), lo.1.min(p.1));
                hi = (hi.0.max(p.0), hi.1.max(p.1));
            }
            v.push(Item { comp: Comp::Hoses, kind: Kind::Hoses, r: Rect::new(lo.0, lo.1, hi.0 - lo.0, hi.1 - lo.1) });
        }
        if !hide.hides(Comp::Pump) {
            v.push(Item { comp: Comp::Pump, kind: Kind::Pump, r: moved(around(k[0], k[1], 72.0, 72.0), Layer::Cooler, cfg, e) });
        }
    } else {
        add(Comp::AirCooler, Kind::Tower, Rect::new(k[0] - 24.6, -k[1] - 62.4, 24.6 * 2.0 + FAN_T + 0.6, 124.8), Layer::Cooler);
    }
    v
}

/// Midtlinjen mellom de to slangene, fra pumpen til radiatoren.
fn hose_path(cfg: &Config, c: &Case, e: f64) -> Vec<(f64, f64)> {
    let k = c.socket();
    let pump = moved(around(k[0], k[1], 72.0, 72.0), Layer::Cooler, cfg, e);
    let r = layout::radiator(cfg.radiator);
    let m = layout::rad_place(c, cfg).m;
    let p = m.transform_point3(glam::Vec3::new((r.len / 2.0 - 9.4) as f32, 0.0, 0.0));
    let end = moved(around(f64::from(p.x), f64::from(p.y), 0.0, 0.0), Layer::Rad, cfg, e);
    let half = RAD_T / 2.0;
    let (b, d) = if cfg.top { ((end.x, end.y + half), (0.0, 1.0)) } else { ((end.x - half, end.y), (-1.0, 0.0)) };
    let a = (pump.x + pump.w - 3.0, pump.cy());
    let dist = (a.0 - b.0).hypot(a.1 - b.1);
    let (ka, kb) = (dist * 0.42, (dist * 0.34).max(46.0));
    let (p1, p2) = ((a.0 + ka, a.1 - 6.0), (b.0 + d.0 * kb, b.1 + d.1 * kb));
    (0..=36)
        .map(|i| {
            let t = f64::from(i) / 36.0;
            let u = 1.0 - t;
            let f = |a: f64, p: f64, q: f64, b: f64| a * u * u * u + 3.0 * p * u * u * t + 3.0 * q * u * t * t + b * t * t * t;
            (f(a.0, p1.0, p2.0, b.0), f(a.1, p1.1, p2.1, b.1))
        })
        .collect()
}

/// Delen under et punkt (millimeter, y nedover), øverst først.
pub fn hit(cfg: &Config, c: &Case, e: f64, hide: Hide, x: f64, y: f64) -> Option<Comp> {
    for it in items(cfg, c, e, hide).iter().rev() {
        let inside = match it.kind {
            // Rammen rundt glasset; resten av ruten slipper pekeren gjennom.
            Kind::Glass => {
                let r = it.r;
                r.contains(x, y) && !Rect::new(r.x + 13.0, r.y + 13.0, r.w - 26.0, r.h - 26.0).contains(x, y)
            }
            Kind::Hoses => hose_path(cfg, c, e).windows(2).any(|w| {
                let (a, b) = (w[0], w[1]);
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
                (x - a.0 - t * dx).hypot(y - a.1 - t * dy) < 11.0
            }),
            Kind::Pump => (x - it.r.cx()).hypot(y - it.r.cy()) < it.r.w / 2.0,
            _ => it.r.contains(x, y),
        };
        if inside {
            return Some(it.comp);
        }
    }
    None
}

/// Rammen rundt det som tegnes.
fn bounds(items: &[Item]) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for i in items {
        x0 = x0.min(i.r.x);
        y0 = y0.min(i.r.y);
        x1 = x1.max(i.r.x + i.r.w);
        y1 = y1.max(i.r.y + i.r.h);
    }
    if x1 < x0 { Rect::new(-100.0, -100.0, 200.0, 200.0) } else { Rect::new(x0, y0, x1 - x0, y1 - y0) }
}

// ---------------------------------------------------------------- tegning

#[derive(Clone, Copy)]
pub struct Look {
    pub bg: [f64; 3],
    pub accent: [f64; 3],
    /// Aksentlyset, svart når det er av.
    pub light: [f64; 3],
}

fn rgb(cr: &Context, h: u32, a: f64) {
    cr.set_source_rgba(f64::from((h >> 16) & 255) / 255.0, f64::from((h >> 8) & 255) / 255.0, f64::from(h & 255) / 255.0, a);
}

fn rr(cr: &Context, r: &Rect, rad: f64) {
    let rad = rad.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    cr.new_sub_path();
    cr.arc(r.x + r.w - rad, r.y + rad, rad, -PI / 2.0, 0.0);
    cr.arc(r.x + r.w - rad, r.y + r.h - rad, rad, 0.0, PI / 2.0);
    cr.arc(r.x + rad, r.y + r.h - rad, rad, PI / 2.0, PI);
    cr.arc(r.x + rad, r.y + rad, rad, PI, 1.5 * PI);
    cr.close_path();
}

fn block(cr: &Context, r: &Rect, rad: f64, fill: u32, edge: u32) {
    rr(cr, r, rad);
    rgb(cr, fill, 1.0);
    let _ = cr.fill_preserve();
    rgb(cr, edge, 1.0);
    cr.set_line_width(0.8);
    let _ = cr.stroke();
}

fn line(cr: &Context, x0: f64, y0: f64, x1: f64, y1: f64) {
    cr.move_to(x0, y0);
    cr.line_to(x1, y1);
    let _ = cr.stroke();
}

fn dot(cr: &Context, x: f64, y: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(x, y, r, 0.0, TAU);
    let _ = cr.fill();
}

/// Tekst midt på `y`, krympet til bredden.
#[allow(clippy::too_many_arguments)]
fn say(cr: &Context, s: &str, x: f64, y: f64, size: f64, max: f64, bold: bool, align: f64) {
    use gtk::cairo::{FontSlant, FontWeight};
    // Det smale mellomrommet finnes ikke i alle skrifter.
    let s = &s.replace('\u{202f}', " ");
    cr.select_font_face("Ubuntu Sans", FontSlant::Normal, if bold { FontWeight::Bold } else { FontWeight::Normal });
    cr.set_font_size(size);
    let w = cr.text_extents(s).map_or(0.0, |e| e.x_advance());
    if w > max && w > 0.0 {
        cr.set_font_size(size * max / w);
    }
    let w = w.min(max);
    let mid = cr.text_extents("H").map_or(0.0, |e| e.y_bearing() + e.height() / 2.0);
    cr.move_to(x - w * align, y - mid);
    let _ = cr.show_text(s);
}

struct Paint<'a> {
    cr: &'a Context,
    cfg: &'a Config,
    c: &'a Case,
    labels: &'a Labels,
    look: Look,
    lcd: Option<&'a str>,
    board: Option<&'a ImageSurface>,
}

impl Paint<'_> {
    fn steel(&self) -> (u32, u32, u32) {
        match self.cfg.color.as_str() {
            "black" => (0x1c1e20, 0x3b3f44, 0x141517),
            "white" => (0xd4d7da, 0xf2f3f4, 0x3a3d41),
            _ => (0x43474d, 0x6d737b, 0x212427),
        }
    }

    /// Lyset, eller en dempet diffusor når det er av.
    fn light(&self) {
        let l = self.look.light;
        if l.iter().any(|v| *v > 0.02) {
            self.cr.set_source_rgb(l[0], l[1], l[2]);
        } else {
            rgb(self.cr, 0x7d838b, 1.0);
        }
    }

    fn item(&self, it: &Item) {
        let (cr, r) = (self.cr, &it.r);
        let (steel, edge, inner) = self.steel();
        match it.kind {
            Kind::Case => {
                block(cr, r, 5.0, steel, edge);
                let hole = Rect::new(r.x + WALL, r.y + WALL, r.w - 2.0 * WALL, r.h - 2.0 * WALL);
                block(cr, &hole, 3.0, inner, inner);
                // Føttene og sporene bak.
                rgb(cr, 0x0f1011, 1.0);
                for x in [r.x + 24.0, r.x + r.w - 68.0] {
                    rr(cr, &Rect::new(x, r.y + r.h, 44.0, 12.0), 3.0);
                    let _ = cr.fill();
                }
                // Gjennomføringene i platen.
                for (y, h) in model::grommets(self.c) {
                    rr(cr, &around(self.c.bx + self.c.board.w + 15.0, y, 15.0, h), 6.0);
                    let _ = cr.fill();
                }
            }
            Kind::Glass => {
                rgb(cr, 0xcfe0f2, 0.5);
                cr.set_line_width(1.0);
                rr(cr, &Rect::new(r.x + 6.5, r.y + 6.5, r.w - 13.0, r.h - 13.0), 3.0);
                let _ = cr.stroke();
                for (x, y) in [(13.0, 13.0), (r.w - 13.0, 13.0), (13.0, r.h - 13.0), (r.w - 13.0, r.h - 13.0)] {
                    rgb(cr, 0x8d949c, 1.0);
                    dot(cr, r.x + x, r.y + y, 5.0);
                    rgb(cr, 0x26292d, 1.0);
                    dot(cr, r.x + x, r.y + y, 1.8);
                }
            }
            Kind::Front => {
                block(cr, r, 4.0, steel, edge);
                rgb(cr, 0x0e0f10, 0.75);
                let mut y = r.y + 10.0;
                while y < r.y + r.h - 8.0 {
                    dot(cr, r.x + 5.0, y, 1.3);
                    dot(cr, r.x + 9.0, y + 2.4, 1.3);
                    y += 4.8;
                }
            }
            Kind::Top => {
                block(cr, r, 1.5, 0x25282b, edge);
                rgb(cr, 0x90979f, 0.6);
                cr.set_line_width(0.5);
                let mut x = r.x + 5.0;
                while x < r.x + r.w - 4.0 {
                    line(cr, x, r.y + 1.2, x, r.y + r.h - 1.2);
                    x += 3.4;
                }
            }
            Kind::Fan(tall) => {
                let white = self.cfg.color == "white";
                block(cr, r, 2.5, if white { 0xc9ccd0 } else { 0x2b2e32 }, if white { 0xf0f1f2 } else { 0x5c626a });
                let _ = cr.save();
                cr.translate(r.cx(), r.cy());
                if tall {
                    cr.rotate(PI / 2.0);
                }
                let (len, t) = if tall { (r.h, r.w) } else { (r.w, r.h) };
                rgb(cr, if white { 0x9ba0a6 } else { 0x15171a }, 1.0);
                rr(cr, &Rect::new(-len / 2.0 + 6.0, -t / 2.0 + 4.0, len - 12.0, t - 8.0), 2.0);
                let _ = cr.fill();
                rgb(cr, if white { 0xe9ebed } else { 0x8b929a }, 0.9);
                cr.set_line_width(2.0);
                for i in 0..7 {
                    let x = -len / 2.0 + 12.0 + (len - 24.0) * f64::from(i) / 6.0;
                    if x.abs() > 16.0 {
                        line(cr, x - 4.0, t / 2.0 - 6.0, x + 4.0, -t / 2.0 + 6.0);
                    }
                }
                rgb(cr, if white { 0xe9ebed } else { 0x474c52 }, 1.0);
                rr(cr, &Rect::new(-17.0, -t / 2.0 + 5.5, 34.0, t - 11.0), 2.0);
                let _ = cr.fill();
                self.light();
                cr.set_line_width(1.2);
                line(cr, -len / 2.0 + 8.0, t / 2.0 - 1.8, len / 2.0 - 8.0, t / 2.0 - 1.8);
                let _ = cr.restore();
            }
            Kind::Radiator(tall) => {
                let _ = cr.save();
                cr.translate(r.cx(), r.cy());
                if tall {
                    cr.rotate(-PI / 2.0);
                }
                let (len, t) = if tall { (r.h, r.w) } else { (r.w, r.h) };
                block(cr, &Rect::new(-len / 2.0, -t / 2.0, len, t), 4.0, 0x1b1d1f, 0x5c626a);
                let rad = layout::radiator(self.cfg.radiator);
                let core = rad.fan * rad.fans as f64 / 2.0 - 1.0;
                rgb(cr, 0x34383d, 1.0);
                cr.rectangle(-core, -t / 2.0 + 3.0, 2.0 * core, t - 6.0);
                let _ = cr.fill();
                rgb(cr, 0x9aa1a9, 0.8);
                cr.set_line_width(0.6);
                let mut x = -core + 1.5;
                let mut up = true;
                while x < core - 2.0 {
                    let (a, b) = if up { (-t / 2.0 + 3.5, t / 2.0 - 3.5) } else { (t / 2.0 - 3.5, -t / 2.0 + 3.5) };
                    line(cr, x, a, x + 2.6, b);
                    x += 2.6;
                    up = !up;
                }
                let _ = cr.restore();
            }
            Kind::Hoses => {
                let path = hose_path(self.cfg, self.c, self.explode());
                cr.set_line_cap(gtk::cairo::LineCap::Round);
                cr.set_line_join(gtk::cairo::LineJoin::Round);
                for side in [-6.6, 6.6] {
                    let pts: Vec<(f64, f64)> = (0..path.len())
                        .map(|i| {
                            let (a, b) = (path[i.saturating_sub(1)], path[(i + 1).min(path.len() - 1)]);
                            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                            let l = dx.hypot(dy).max(1e-6);
                            (path[i].0 - dy / l * side, path[i].1 + dx / l * side)
                        })
                        .collect();
                    for (w, col) in [(11.4, 0x60666e), (9.8, 0x212326), (2.0, 0x3f444a)] {
                        rgb(cr, col, 1.0);
                        cr.set_line_width(w);
                        cr.move_to(pts[0].0, pts[0].1);
                        pts[1..].iter().for_each(|p| cr.line_to(p.0, p.1));
                        let _ = cr.stroke();
                    }
                }
            }
            Kind::Cables => {
                cr.set_line_width(2.2);
                let n = (r.h / 4.2) as i32;
                for i in 0..n {
                    rgb(cr, if i % 2 == 0 { 0x2f3338 } else { 0x43484e }, 1.0);
                    let y = r.y + 2.1 + 4.2 * f64::from(i);
                    line(cr, r.x, y, r.x + r.w, y);
                }
            }
            Kind::Shroud => {
                rr(cr, r, 3.0);
                rgb(cr, steel, 0.55);
                let _ = cr.fill_preserve();
                rgb(cr, edge, 1.0);
                cr.set_line_width(1.4);
                let _ = cr.stroke();
            }
            Kind::Psu => self.psu(r),
            Kind::Hdd => {
                block(cr, r, 2.5, 0x9fa5ab, 0xd5d9dd);
                rgb(cr, 0x595f66, 1.0);
                cr.rectangle(r.x + 2.0, r.y + r.h * 0.66, r.w - 4.0, 1.0);
                let _ = cr.fill();
                for x in [22.0, r.w / 2.0, r.w - 22.0] {
                    dot(cr, r.x + x, r.y + r.h * 0.82, 1.7);
                }
                rgb(cr, 0x202327, 1.0);
                say(cr, "3.5\" HDD", r.x + 9.0, r.y + r.h * 0.34, 10.0, r.w - 20.0, true, 0.0);
            }
            Kind::Ssd => {
                block(cr, r, 3.0, 0x565c63, 0x8d949c);
                block(cr, &Rect::new(r.x + 5.0, r.y + 7.0, r.w - 10.0, r.h - 18.0), 2.0, 0x1a1d21, 0x1a1d21);
                rgb(cr, 0x4e8df0, 1.0);
                cr.rectangle(r.x + 5.0, r.y + r.h - 26.0, r.w - 10.0, 3.0);
                let _ = cr.fill();
                rgb(cr, 0xf2f4f6, 1.0);
                say(cr, "SSD", r.x + 11.0, r.y + 24.0, 17.0, r.w - 22.0, true, 0.0);
                rgb(cr, 0xb7bdc4, 1.0);
                say(cr, "2.5\" SATA", r.x + 11.0, r.y + 40.0, 8.0, r.w - 22.0, false, 0.0);
            }
            Kind::Board => {
                if let Some(s) = self.board {
                    let _ = cr.save();
                    rr(cr, r, 2.0);
                    cr.clip();
                    cr.translate(r.x, r.y);
                    cr.scale(r.w / f64::from(s.width()), r.h / f64::from(s.height()));
                    let _ = cr.set_source_surface(s, 0.0, 0.0);
                    cr.source().set_filter(gtk::cairo::Filter::Good);
                    let _ = cr.paint();
                    let _ = cr.restore();
                }
            }
            Kind::Fixed => self.fixed(it.comp, r),
            Kind::Cpu => {
                block(cr, r, 1.2, if self.cfg.green { 0x14603a } else { 0x24272b }, 0x5c626a);
                let i = Rect::new(r.cx() - 16.4, r.cy() - 19.0, 32.8, 38.0);
                block(cr, &i, 2.4, 0xb9bcbf, 0xe3e5e7);
                rgb(cr, 0x33363a, 1.0);
                let (v, m) = textures::short_cpu(&self.labels.cpu);
                let (a, b) = textures::two_lines(&m, 12);
                let mut y = r.cy() - if b.is_empty() { 5.0 } else { 8.0 };
                for (t, size) in [(v.as_str(), 6.4), (a.as_str(), 5.0), (b.as_str(), 5.0)] {
                    if !t.is_empty() {
                        say(cr, t, r.cx(), y, size, 29.0, true, 0.5);
                        y += 7.6;
                    }
                }
            }
            Kind::Ram => {
                block(cr, r, 1.0, 0x5a6067, 0x9aa1a9);
                rgb(cr, 0x33373c, 1.0);
                for i in 0..9 {
                    cr.rectangle(r.x + 0.8, r.y + 9.0 + 13.6 * f64::from(i), r.w - 1.6, 6.0);
                }
                let _ = cr.fill();
                self.light();
                rr(cr, &Rect::new(r.cx() - 1.5, r.y + 4.0, 3.0, r.h - 8.0), 1.4);
                let _ = cr.fill();
            }
            Kind::Nvme => {
                block(cr, r, 0.8, if self.cfg.green { 0x14603a } else { 0x24272b }, 0x5c626a);
                rgb(cr, 0x0f1113, 1.0);
                for (x, w) in [(9.0, 13.0), (25.5, 9.0), (38.0, 16.0), (57.0, 16.0)] {
                    cr.rectangle(r.x + x, r.y + 4.0, w, r.h - 8.0);
                }
                let _ = cr.fill();
                rgb(cr, 0xf2f4f6, 1.0);
                say(cr, "NVMe", r.x + 27.0, r.cy(), 9.0, 46.0, true, 0.0);
            }
            Kind::Cover => {
                block(cr, r, 1.6, 0x4a4f56, 0x868d95);
                rgb(cr, 0x2a2d31, 1.0);
                for i in 0..5 {
                    cr.rectangle(r.x + 4.0 + 2.8 * f64::from(i), r.y + 2.0, 1.1, r.h - 4.0);
                }
                let _ = cr.fill();
                rgb(cr, 0xd6d9dc, 1.0);
                say(cr, "M.2", r.x + 24.0, r.cy(), 9.0, 40.0, true, 0.0);
            }
            Kind::Gpu => self.gpu(r),
            Kind::Pump => {
                let (x, y, k) = (r.cx(), r.cy(), r.w / 2.0);
                rgb(cr, 0xa9aeb4, 1.0);
                for i in 0..4 {
                    let a = PI / 4.0 + PI / 2.0 * f64::from(i);
                    cr.set_line_width(9.0);
                    cr.set_line_cap(gtk::cairo::LineCap::Round);
                    line(cr, x, y, x + a.cos() * 44.0, y + a.sin() * 44.0);
                }
                rgb(cr, 0x2b2e32, 1.0);
                for i in 0..4 {
                    let a = PI / 4.0 + PI / 2.0 * f64::from(i);
                    dot(cr, x + a.cos() * 44.0, y + a.sin() * 44.0, 3.2);
                }
                rgb(cr, 0x5c626a, 1.0);
                dot(cr, x, y, k);
                rgb(cr, 0x17191b, 1.0);
                dot(cr, x, y, k - 1.0);
                self.light();
                cr.set_line_width(2.4);
                cr.new_sub_path();
                cr.arc(x, y, k - 4.6, 0.0, TAU);
                let _ = cr.stroke();
                if let Some(t) = self.lcd {
                    rgb(cr, 0xf4f5f6, 1.0);
                    say(cr, t, x, y - 2.0, 17.0, k * 1.4, true, 0.5);
                    rgb(cr, 0xa8adb3, 1.0);
                    say(cr, "CPU", x, y + 13.0, 7.0, k, true, 0.5);
                }
            }
            Kind::Tower => {
                let fins = Rect::new(r.x, r.y, 49.2, r.h);
                block(cr, &fins, 2.0, 0x2a2d31, 0x868d95);
                rgb(cr, 0x4d535a, 1.0);
                cr.set_line_width(0.8);
                for i in 1..12 {
                    let x = fins.x + fins.w * f64::from(i) / 12.0;
                    line(cr, x, fins.y + 3.0, x, fins.y + fins.h - 3.0);
                }
                for i in 0..6 {
                    let x = fins.cx() - 15.0 + 6.0 * f64::from(i);
                    let o = 34.0 + 13.0 * f64::from((i + 1) % 2);
                    for s in [-1.0, 1.0] {
                        rgb(cr, 0xc7784f, 1.0);
                        dot(cr, x, fins.cy() + s * o, 3.0);
                        rgb(cr, 0xf0b08c, 1.0);
                        dot(cr, x - 0.7, fins.cy() + s * o - 0.7, 1.0);
                    }
                }
                self.item(&Item { comp: it.comp, kind: Kind::Fan(true), r: Rect::new(r.x + 49.8, r.cy() - 60.0, FAN_T, 120.0) });
            }
        }
    }

    fn explode(&self) -> f64 {
        EXPLODE.with(Cell::get)
    }

    fn psu(&self, r: &Rect) {
        let cr = self.cr;
        block(cr, r, 3.0, 0x202327, 0x6d737b);
        // Viftegitteret øverst, bryteren og strøminntaket bak.
        rgb(cr, 0x8b929a, 1.0);
        cr.set_line_width(1.2);
        let mut x = r.x + 14.0;
        while x < r.x + r.w - 12.0 {
            line(cr, x, r.y + 3.0, x + 5.0, r.y + 3.0);
            x += 8.0;
        }
        block(cr, &Rect::new(r.x - 3.0, r.y + 18.0, 3.0, 20.0), 0.8, 0x0e0f10, 0x8b929a);
        block(cr, &Rect::new(r.x - 2.4, r.y + 48.0, 2.4, 24.0), 0.8, 0x0e0f10, 0x8b929a);
        for i in 0..3 {
            block(cr, &Rect::new(r.x + r.w, r.y + 14.0 + 22.0 * f64::from(i), 3.0, 15.0), 0.6, 0x0e0f10, 0x595f66);
        }
        let l = Rect::new(r.x + 14.0, r.y + 14.0, r.w - 28.0, r.h - 28.0);
        block(cr, &l, 2.0, 0x141618, 0x3b3f44);
        rgb(cr, 0xe8b93c, 1.0);
        cr.rectangle(l.x, l.y, 3.0, l.h);
        let _ = cr.fill();
        rgb(cr, 0xf4f5f6, 1.0);
        let name = if self.labels.psu.trim().is_empty() { "PSU" } else { self.labels.psu.trim() };
        say(cr, name, l.x + 9.0, l.y + 14.0, 13.0, l.w - 15.0, true, 0.0);
        rgb(cr, 0xe8b93c, 1.0);
        say(cr, &format!("{} W", self.labels.psu_w), l.x + 9.0, l.y + 39.0, 22.0, l.w - 15.0, true, 0.0);
    }

    fn gpu(&self, r: &Rect) {
        let cr = self.cr;
        // Bakplaten øverst, kretskortet under, og dekselet med lyslisten.
        block(cr, &Rect::new(r.x - 4.0, r.y - 2.0, 4.0, r.h + 4.0), 0.6, 0xb4b8bb, 0xe3e5e7);
        block(cr, &Rect::new(r.x, r.y + 5.0, r.w, r.h - 5.0), 5.0, 0x222529, 0x5c626a);
        rgb(cr, if self.cfg.green { 0x14603a } else { 0x0f1113 }, 1.0);
        cr.rectangle(r.x + 2.0, r.y + 4.0, r.w - 26.0, 2.6);
        let _ = cr.fill();
        block(cr, &Rect::new(r.x + 1.0, r.y, r.w - 2.0, 4.0), 1.2, 0x71767d, 0xa9aeb4);
        let px = r.cx() + layout::gpu_size(self.cfg.gpu_fans)[0] * 0.17;
        block(cr, &Rect::new(px - 19.0, r.y + 7.0, 38.0, 8.0), 1.0, 0x0e0f10, 0x595f66);
        rgb(cr, 0xe6e8ea, 1.0);
        let (v, m) = textures::short_gpu(&self.labels.gpu);
        let name = format!("{v} {m}");
        say(cr, name.trim(), r.x + 20.0, r.y + 25.0, 15.0, px - 30.0 - r.x, true, 0.0);
        self.light();
        rr(cr, &Rect::new(r.x + 20.0, r.y + 37.5, r.w - 42.0, 2.6), 1.3);
        let _ = cr.fill();
        // Viftene stikker så vidt fram under dekselet.
        let n = f64::from(self.cfg.gpu_fans);
        let step = (r.w - 10.0) / n;
        rgb(cr, 0x474c52, 1.0);
        for i in 0..self.cfg.gpu_fans {
            let x = r.x + 6.0 + step * (f64::from(i) + 0.5);
            rr(cr, &Rect::new(x - 44.0, r.y + r.h - 5.0, 88.0, 3.0), 1.4);
        }
        let _ = cr.fill();
    }

    /// Delene som sitter fast på hovedkortet.
    fn fixed(&self, comp: Comp, r: &Rect) {
        let cr = self.cr;
        match comp {
            Comp::Vrm => {
                block(cr, r, 2.0, 0x4a4f56, 0x868d95);
                rgb(cr, 0x2a2d31, 1.0);
                let tall = r.h > r.w;
                let len = r.w.max(r.h);
                let n = (len / 7.4) as i32;
                for i in 1..n {
                    let k = len * f64::from(i) / f64::from(n);
                    if tall {
                        cr.rectangle(r.x + 1.2, r.y + k - 1.2, r.w - 2.4, 2.4);
                    } else {
                        cr.rectangle(r.x + k - 1.2, r.y + 1.2, 2.4, r.h - 2.4);
                    }
                }
                let _ = cr.fill();
            }
            Comp::Power if r.w > 7.0 => {
                block(cr, r, 1.0, 0x42464c, 0x7a8088);
                rgb(cr, 0xc9ccd0, 1.0);
                say(cr, "R15", r.cx(), r.cy(), 3.4, 7.0, true, 0.5);
            }
            Comp::Power => {
                rgb(cr, 0xb9bcc0, 1.0);
                dot(cr, r.cx(), r.cy(), r.w / 2.0);
                rgb(cr, 0x1a1c1e, 1.0);
                cr.new_sub_path();
                cr.arc(r.cx(), r.cy(), r.w / 2.0 - 0.3, -PI / 2.0, PI / 2.0);
                let _ = cr.fill();
            }
            Comp::Socket => {
                block(cr, r, 2.0, 0x15171a, 0x5c626a);
                rgb(cr, 0xa7abb0, 1.0);
                cr.set_line_width(4.4);
                rr(cr, &Rect::new(r.x + 3.4, r.y + 4.0, r.w - 6.8, r.h - 8.0), 2.0);
                let _ = cr.stroke();
                rgb(cr, 0xd1a94e, 0.9);
                for i in 0..13 {
                    for j in 0..16 {
                        let (x, y) = (r.x + 9.5 + (r.w - 19.0) * f64::from(i) / 12.0, r.y + 11.0 + (r.h - 22.0) * f64::from(j) / 15.0);
                        cr.rectangle(x - 0.6, y - 0.6, 1.2, 1.2);
                    }
                }
                let _ = cr.fill();
            }
            Comp::Chipset => {
                block(cr, r, 2.5, 0x4a4f56, 0x868d95);
                rgb(cr, 0x2a2d31, 1.0);
                for i in 0..4 {
                    cr.rectangle(r.x + 3.0 + 2.6 * f64::from(i), r.y + 3.0, 1.0, r.h - 6.0);
                }
                let _ = cr.fill();
                rgb(cr, 0xd6d9dc, 1.0);
                say(cr, self.labels.chipset.trim(), r.x + 14.0 + (r.w - 14.0) / 2.0, r.cy(), 10.0, r.w - 20.0, true, 0.5);
            }
            Comp::DimmSlots | Comp::Pcie => {
                let first = comp == Comp::Pcie && r.w > 60.0 && (r.y + self.c.by - self.c.board.x16[0].y).abs() < 0.5;
                block(cr, r, 0.8, 0x141618, if first { 0xb4b8bb } else { 0x4a4f56 });
                rgb(cr, 0x3b3f44, 1.0);
                if r.h > r.w {
                    cr.rectangle(r.cx() - 0.6, r.y + 7.0, 1.2, r.h - 14.0);
                } else {
                    cr.rectangle(r.x + 2.0, r.cy() - 0.7, r.w - 4.0, 1.4);
                }
                let _ = cr.fill();
            }
            Comp::Atx24 | Comp::Eps => {
                block(cr, r, 1.0, 0x141618, 0x7a8088);
                rgb(cr, 0x474c52, 1.0);
                let (nx, ny) = if comp == Comp::Atx24 { (2, 12) } else { (4, 2) };
                for i in 0..nx {
                    for j in 0..ny {
                        let (px, py) = (r.w / f64::from(nx), r.h / f64::from(ny));
                        cr.rectangle(r.x + px * (f64::from(i) + 0.2), r.y + py * (f64::from(j) + 0.2), px * 0.6, py * 0.6);
                    }
                }
                let _ = cr.fill();
            }
            Comp::Sata => {
                block(cr, r, 1.0, 0x141618, 0x7a8088);
                rgb(cr, 0x474c52, 1.0);
                cr.rectangle(r.x + r.w - 3.0, r.y + 2.0, 1.6, r.h - 4.0);
                let _ = cr.fill();
            }
            Comp::Battery => {
                rgb(cr, 0x17191b, 1.0);
                dot(cr, r.cx(), r.cy(), 11.6);
                rgb(cr, 0xc9ccce, 1.0);
                dot(cr, r.cx(), r.cy(), 10.0);
                rgb(cr, 0x33363a, 1.0);
                say(cr, "+", r.cx(), r.cy() - 5.0, 6.0, 10.0, true, 0.5);
                say(cr, "CR2032", r.cx(), r.cy() + 1.6, 4.2, 17.0, true, 0.5);
            }
            Comp::Audio if r.w > 10.0 => {
                block(cr, r, 1.0, 0x71767d, 0xa9aeb4);
                rgb(cr, 0x1b1e21, 1.0);
                say(cr, "AUDIO", r.cx(), r.cy(), 3.0, r.w - 1.5, true, 0.5);
            }
            Comp::Audio => {
                rgb(cr, 0xd8b15a, 1.0);
                dot(cr, r.cx(), r.cy(), r.w / 2.0);
                rgb(cr, 0x7d6026, 1.0);
                dot(cr, r.cx(), r.cy(), r.w * 0.16);
            }
            Comp::Bios => {
                block(cr, r, 0.6, 0x141618, 0xb4b8bb);
            }
            Comp::Headers => {
                block(cr, r, 0.6, 0x141618, 0x595f66);
                rgb(cr, 0xd8b15a, 1.0);
                let (nx, ny) = (((r.w / 2.6) as i32).max(1), ((r.h / 2.6) as i32).max(1));
                for i in 0..nx {
                    for j in 0..ny {
                        cr.rectangle(r.x + r.w * (f64::from(i) + 0.5) / f64::from(nx) - 0.4, r.y + r.h * (f64::from(j) + 0.5) / f64::from(ny) - 0.4, 0.8, 0.8);
                    }
                }
                let _ = cr.fill();
            }
            Comp::Io => {
                block(cr, r, 3.0, 0x25282b, 0x5c626a);
                let _ = cr.save();
                cr.translate(r.cx() - 1.0, r.cy());
                cr.rotate(-PI / 2.0);
                rgb(cr, 0xd9dcdf, 1.0);
                say(cr, self.labels.board.trim(), 0.0, 0.0, 9.0, r.h - 16.0, true, 0.5);
                let _ = cr.restore();
                self.light();
                cr.rectangle(r.x + r.w - 4.0, r.y + 6.0, 1.4, r.h - 12.0);
                let _ = cr.fill();
            }
            _ => block(cr, r, 1.0, 0x26292d, 0x5c626a),
        }
    }
}

thread_local! {
    /// Glideren i tegningen som pågår (slangene bruker den).
    static EXPLODE: Cell<f64> = const { Cell::new(0.0) };
}

// ---------------------------------------------------------------- widgeten

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cam {
    x: f64,
    y: f64,
    /// Piksler per millimeter.
    k: f64,
}

struct State {
    cfg: Config,
    case: Case,
    labels: Labels,
    look: Look,
    lcd: Option<String>,
    explode: f64,
    goal: f64,
    hide: Hide,
    hover: Option<Comp>,
    selected: Option<Comp>,
    focus: Option<Comp>,
    zoom: f64,
    pan: (f64, f64),
    cam: Option<Cam>,
    motion: Level,
    board: Option<ImageSurface>,
}

pub struct FlatPc {
    pub area: gtk::DrawingArea,
    s: RefCell<State>,
    pub on_hover: crate::widgets::Slot<dyn Fn(Option<Comp>, f32, f32)>,
    pub on_pick: crate::widgets::Slot<dyn Fn(Option<Comp>, bool)>,
    pub on_wake: crate::widgets::Slot<dyn Fn()>,
    moved: Cell<bool>,
    drag: Cell<(f64, f64)>,
    last_click: Cell<(i64, Option<Comp>)>,
}

impl FlatPc {
    pub fn new() -> Rc<FlatPc> {
        let area = gtk::DrawingArea::new();
        area.set_hexpand(true);
        area.set_vexpand(true);
        area.set_focusable(true);
        area.set_focus_on_click(true);
        area.add_css_class("pc-view");
        area.set_accessible_role(gtk::AccessibleRole::Application);
        area.update_property(&[
            gtk::accessible::Property::Label(tr!("PC-en i 2D, sett fra siden")),
            gtk::accessible::Property::RoleDescription(tr!("2D-visning")),
        ]);
        let cfg = Config::resolve(&Default::default(), &Found::default());
        let f = Rc::new(FlatPc {
            area,
            s: RefCell::new(State {
                case: layout::case(cfg.form),
                cfg,
                labels: Labels::default(),
                look: Look { bg: [0.086, 0.094, 0.106], accent: [0.3, 0.55, 1.0], light: [0.0; 3] },
                lcd: None,
                explode: 0.0,
                goal: 0.0,
                hide: Hide::None,
                hover: None,
                selected: None,
                focus: None,
                zoom: 1.0,
                pan: (0.0, 0.0),
                cam: None,
                motion: Level::Full,
                board: None,
            }),
            on_hover: RefCell::new(None),
            on_pick: RefCell::new(None),
            on_wake: RefCell::new(None),
            moved: Cell::new(false),
            drag: Cell::new((0.0, 0.0)),
            last_click: Cell::new((0, None)),
        });
        f.wire();
        f
    }

    fn change(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.s.borrow_mut());
        self.area.queue_draw();
        if let Some(w) = self.on_wake.borrow().as_ref() {
            w();
        }
    }

    pub fn set_setup(&self, cfg: &Config, labels: &Labels) {
        let same = {
            let s = self.s.borrow();
            s.cfg == *cfg && s.labels == *labels
        };
        if same {
            return;
        }
        self.change(|s| {
            s.case = layout::case(cfg.form);
            s.cfg = cfg.clone();
            s.labels = labels.clone();
            s.board = None;
        });
    }

    pub fn set_look(&self, look: Look) {
        self.change(|s| s.look = look);
    }

    pub fn set_lcd(&self, t: Option<String>) {
        if self.s.borrow().lcd != t {
            self.change(|s| s.lcd = t);
        }
    }

    pub fn set_motion(&self, m: Level) {
        self.change(|s| s.motion = m);
    }

    pub fn set_explode(&self, e: f64, follow: bool) {
        self.change(|s| {
            s.goal = e.clamp(0.0, 1.0);
            if follow || s.motion != Level::Full {
                s.explode = s.goal;
            }
        });
    }

    pub fn set_hide(&self, h: Hide) {
        self.change(|s| {
            s.hide = h;
            s.focus = s.focus.filter(|c| !h.hides(*c));
        });
    }

    pub fn select(&self, c: Option<Comp>) {
        self.change(|s| s.selected = c);
    }

    pub fn set_hover(&self, c: Option<Comp>) {
        if self.s.borrow().hover != c {
            self.change(|s| s.hover = c);
        }
    }

    pub fn focus_on(&self, c: Option<Comp>) {
        self.change(|s| {
            s.focus = c;
            s.zoom = 1.0;
            s.pan = (0.0, 0.0);
        });
    }

    pub fn focused(&self) -> Option<Comp> {
        self.s.borrow().focus
    }

    pub fn zoom_by(&self, f: f64) {
        self.change(|s| s.zoom = (s.zoom * f).clamp(0.5, 9.0));
    }

    pub fn pan_by(&self, dx: f64, dy: f64) {
        self.change(|s| {
            let k = s.cam.map_or(1.0, |c| c.k);
            s.pan = (s.pan.0 - dx / k, s.pan.1 - dy / k);
        });
    }

    fn goal_cam(s: &State, w: f64, h: f64) -> Cam {
        let all = items(&s.cfg, &s.case, s.goal, s.hide);
        let (r, margin) = match s.focus {
            Some(f) => {
                let own: Vec<Item> = all.iter().copied().filter(|i| i.comp == f).collect();
                (bounds(&own), 0.55)
            }
            None => (bounds(&all), 0.92),
        };
        let k = (w * margin / r.w.max(40.0)).min(h * margin / r.h.max(40.0)).max(0.01);
        Cam { x: r.cx() + s.pan.0, y: r.cy() + s.pan.1, k: k * s.zoom }
    }

    /// Ett steg i glidningen. `true` så lenge det er mer å gjøre.
    pub fn advance(&self, dt: f64) -> bool {
        let (w, h) = (f64::from(self.area.width()), f64::from(self.area.height()));
        if w < 2.0 || h < 2.0 {
            return false;
        }
        let mut s = self.s.borrow_mut();
        let goal = FlatPc::goal_cam(&s, w, h);
        let full = s.motion == Level::Full;
        let mut busy = false;
        if (s.explode - s.goal).abs() > 1e-3 && full {
            let d = s.goal - s.explode;
            let step = (dt * 1.05).min(d.abs() * (1.0 - (-dt / 0.14).exp())).max(dt * 0.05).min(d.abs());
            s.explode += d.signum() * step;
            busy = true;
        } else {
            busy |= s.explode != s.goal;
            s.explode = s.goal;
        }
        let cam = s.cam.unwrap_or(goal);
        let far = (cam.x - goal.x).abs() * goal.k > 0.4 || (cam.y - goal.y).abs() * goal.k > 0.4 || (cam.k / goal.k - 1.0).abs() > 1e-3;
        if far && full {
            let t = 1.0 - (-dt / 0.13).exp();
            s.cam = Some(Cam { x: cam.x + (goal.x - cam.x) * t, y: cam.y + (goal.y - cam.y) * t, k: cam.k + (goal.k - cam.k) * t });
            busy = true;
        } else if s.cam != Some(goal) {
            s.cam = Some(goal);
            self.area.queue_draw();
        }
        if busy {
            self.area.queue_draw();
        }
        busy
    }

    fn draw(&self, cr: &Context, w: f64, h: f64) {
        let mut s = self.s.borrow_mut();
        if s.board.is_none() {
            s.board = textures::board_surface(&s.case.board, s.cfg.green, &s.labels, 5.0);
        }
        let cam = match (s.cam, s.motion) {
            (Some(c), Level::Full) => c,
            _ => FlatPc::goal_cam(&s, w, h),
        };
        s.cam = Some(cam);
        let s = &*s;
        cr.set_source_rgb(s.look.bg[0], s.look.bg[1], s.look.bg[2]);
        let _ = cr.paint();
        cr.translate(w / 2.0, h / 2.0);
        cr.scale(cam.k, cam.k);
        cr.translate(-cam.x, -cam.y);
        EXPLODE.with(|e| e.set(s.explode));
        let p = Paint { cr, cfg: &s.cfg, c: &s.case, labels: &s.labels, look: s.look, lcd: s.lcd.as_deref(), board: s.board.as_ref() };
        let list = items(&s.cfg, &s.case, s.explode, s.hide);
        for it in &list {
            p.item(it);
        }
        let a = s.look.accent;
        for (c, strong) in [(s.hover, false), (s.selected, true)] {
            let Some(c) = c else { continue };
            if !strong && s.selected == Some(c) {
                continue;
            }
            for it in list.iter().filter(|i| i.comp == c) {
                cr.set_line_width((if strong { 2.4 } else { 1.4 }) / cam.k);
                match it.kind {
                    Kind::Hoses => {
                        let path = hose_path(&s.cfg, &s.case, s.explode);
                        cr.set_line_width(17.0);
                        cr.set_source_rgba(a[0], a[1], a[2], if strong { 0.45 } else { 0.25 });
                        cr.move_to(path[0].0, path[0].1);
                        path[1..].iter().for_each(|p| cr.line_to(p.0, p.1));
                        let _ = cr.stroke();
                        continue;
                    }
                    Kind::Pump => {
                        cr.new_sub_path();
                        cr.arc(it.r.cx(), it.r.cy(), it.r.w / 2.0 + 1.0, 0.0, TAU);
                    }
                    _ => {
                        let r = it.r;
                        rr(cr, &Rect::new(r.x - 0.8, r.y - 0.8, r.w + 1.6, r.h + 1.6), 3.0);
                    }
                }
                if !matches!(it.kind, Kind::Case | Kind::Glass) {
                    cr.set_source_rgba(a[0], a[1], a[2], if strong { 0.2 } else { 0.1 });
                    let _ = cr.fill_preserve();
                }
                cr.set_source_rgba(a[0], a[1], a[2], if strong { 1.0 } else { 0.8 });
                let _ = cr.stroke();
            }
        }
    }

    /// Delen under et punkt i widgetens koordinater.
    pub fn pick_at(&self, x: f64, y: f64) -> Option<Comp> {
        let s = self.s.borrow();
        let cam = s.cam?;
        let (w, h) = (f64::from(self.area.width()), f64::from(self.area.height()));
        hit(&s.cfg, &s.case, s.explode, s.hide, (x - w / 2.0) / cam.k + cam.x, (y - h / 2.0) / cam.k + cam.y)
    }

    fn wire(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        self.area.set_draw_func(move |_, cr, ww, h| {
            if let Some(f) = w.upgrade() {
                f.draw(cr, f64::from(ww), f64::from(h));
            }
        });
        let w = Rc::downgrade(self);
        self.area.connect_resize(move |_, _, _| {
            if let Some(f) = w.upgrade() {
                f.s.borrow_mut().cam = None;
            }
        });
        let drag = gtk::GestureDrag::new();
        let w = Rc::downgrade(self);
        drag.connect_drag_begin(move |_, _, _| {
            if let Some(f) = w.upgrade() {
                f.area.grab_focus();
                f.moved.set(false);
                f.drag.set((0.0, 0.0));
            }
        });
        let w = Rc::downgrade(self);
        drag.connect_drag_update(move |_, dx, dy| {
            let Some(f) = w.upgrade() else { return };
            if !f.moved.get() && dx.hypot(dy) < 4.0 {
                return;
            }
            f.moved.set(true);
            let (lx, ly) = f.drag.replace((dx, dy));
            f.pan_by(dx - lx, dy - ly);
            let mut s = f.s.borrow_mut();
            let (ww, h) = (f64::from(f.area.width()), f64::from(f.area.height()));
            s.cam = Some(FlatPc::goal_cam(&s, ww, h));
        });
        let w = Rc::downgrade(self);
        drag.connect_drag_end(move |g, _, _| {
            let Some(f) = w.upgrade() else { return };
            if f.moved.get() {
                return;
            }
            let Some((x, y)) = g.start_point() else { return };
            let c = f.pick_at(x, y);
            let now = glib::monotonic_time();
            let (t, before) = f.last_click.get();
            let double = now - t < 400_000 && before == c;
            f.last_click.set((if double { 0 } else { now }, c));
            if let Some(cb) = f.on_pick.borrow().as_ref() {
                cb(c, double);
            }
        });
        self.area.add_controller(drag);
        let motion = gtk::EventControllerMotion::new();
        let w = Rc::downgrade(self);
        motion.connect_motion(move |_, x, y| {
            let Some(f) = w.upgrade() else { return };
            if f.moved.get() && f.area.has_css_class("dragging") {
                return;
            }
            let c = f.pick_at(x, y);
            f.set_hover(c);
            if let Some(cb) = f.on_hover.borrow().as_ref() {
                cb(c, x as f32, y as f32);
            }
        });
        let w = Rc::downgrade(self);
        motion.connect_leave(move |_| {
            let Some(f) = w.upgrade() else { return };
            f.set_hover(None);
            if let Some(cb) = f.on_hover.borrow().as_ref() {
                cb(None, 0.0, 0.0);
            }
        });
        self.area.add_controller(motion);
        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        let w = Rc::downgrade(self);
        scroll.connect_scroll(move |_, _, dy| {
            let Some(f) = w.upgrade() else { return glib::Propagation::Proceed };
            f.zoom_by((-dy * 0.16).exp());
            glib::Propagation::Stop
        });
        self.area.add_controller(scroll);
        self.area.set_cursor(gdk::Cursor::from_name("default", None).as_ref());
    }
}
