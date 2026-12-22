//! 2D-visningen: kabinettet i tverrsnitt sett fra siden, tegnet med cairo ut
//! fra de samme målene som 3D-modellen. Hver del er en flate med en tegning
//! og en egen treffflate, så alt som kan velges i 3D, kan velges her.
//!
//! Eksploderingen går i planet: radiatoren og viftene opp eller ut gjennom fronten eller bakveggen,
//! strømforsyningen ut bak, skjermkortet ned og kjøleren til siden, så
//! prosessoren synes. En komponent som er åpnet, vises som en plantegning
//! (`inside::paint`).

use super::layout::{self, Case, FAN_T, Form, HDD, Layer, PSU, RAD_T, Rect, SSD, WALL};
use super::inside::{self, Inside};
use super::guide::{Id, Play};
use super::parts::Comp;
use super::{Mount, guide2d, solo};
use super::{Config, Fans, Found, Heat, Hide, Labels, Target, Wheels, flow, heat, model, spin, textures};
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
    pub target: Target,
    pub kind: Kind,
    pub r: Rect,
    pub layer: Layer,
}

/// Hvor mye lenger ut fronten må når 2,5"-diskene står i flere lag.
fn ssd_room(cfg: &Config) -> f64 {
    76.0 * (f64::from(cfg.ssd.div_ceil(2)) - 1.0).max(0.0)
}

/// Hvor et lag flyttes i planet ved 100 % (x mot fronten, y nedover).
fn travel(layer: Layer, cfg: &Config) -> (f64, f64) {
    let front = cfg.mount == Mount::Front;
    let more = ssd_room(cfg);
    match layer {
        Layer::Front => (if front { 205.0 } else { 75.0 } + more, 0.0),
        Layer::Top => (0.0, if cfg.aio && cfg.mount == Mount::Top { -160.0 } else { -45.0 }),
        // Trekk pakken forbi pumpen i snittet, med pull-viften ytterst.
        Layer::Push if cfg.mount == Mount::Rear => (-210.0, 0.0),
        Layer::Rad if cfg.mount == Mount::Rear => (-254.0, 0.0),
        Layer::Pull if cfg.mount == Mount::Rear => (-298.0, 0.0),
        Layer::Push => if cfg.mount == Mount::Top { (0.0, -46.0) } else { (165.0 + more, 0.0) },
        Layer::Rad => if cfg.mount == Mount::Top { (0.0, -83.0) } else { (122.0 + more, 0.0) },
        Layer::Pull => if cfg.mount == Mount::Top { (0.0, -120.0) } else { (80.0 + more, 0.0) },
        Layer::FanFront => (38.0 + more, 0.0),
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
        // Den bakre rekken går inn der strømforsyningen sto.
        Layer::Hdd(i) => (if usize::from(i) >= layout::hdd_rows(cfg.hdd) { -155.0 } else { 0.0 }, 72.0),
        Layer::Ssd(i) => (64.0 + 76.0 * f64::from(i / 2), 0.0),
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
    let mut put = |target: Target, kind: Kind, r: Rect, layer: Layer| {
        if !hide.hides(target.comp) {
            v.push(Item { target, kind, r: moved(r, layer, cfg, e), layer });
        }
    };
    let (l, h) = (c.l / 2.0, c.h / 2.0);
    put(Comp::Case.into(), Kind::Case, Rect::new(-l, -h, c.l, c.h), Layer::Frame);
    put(Comp::Glass.into(), Kind::Glass, Rect::new(-l, -h, c.l, c.h), Layer::Glass);
    put(Comp::Front.into(), Kind::Front, Rect::new(l + 1.0, -h, 14.0, c.h), Layer::Front);
    put(Comp::Top.into(), Kind::Top, Rect::new(-l + 18.0, -h - 6.0, c.l - 54.0, 5.0), Layer::Top);
    if cfg.mount != Mount::Rear {
        let rf = c.rear_fan();
        put(Comp::Fans.into(), Kind::Fan(true), around(rf[0], rf[1], FAN_T, 120.0), Layer::FanRear);
    }
    if cfg.mount != Mount::Front {
        for (y, size) in model::front_fans(c, cfg.form) {
            put(Comp::Fans.into(), Kind::Fan(true), around(l - WALL - FAN_T / 2.0, y, FAN_T, size), Layer::FanFront);
        }
    }
    put(Comp::Cables.into(), Kind::Cables, on(&Rect::new(bd.w + 6.0, bd.atx24.y - 4.0, 18.0, bd.atx24.h + 8.0)), Layer::Frame);
    let pc = layout::psu_center(c);
    put(Comp::Cables.into(), Kind::Cables, around(pc[0] + PSU[0] / 2.0 + 30.0, pc[1] + 4.0, 56.0, 44.0), Layer::Frame);
    if cfg.shroud {
        put(Comp::Shroud.into(), Kind::Shroud, Rect::new(-l + WALL, -c.shroud_y, c.l - 2.0 * WALL, layout::SHROUD_H), Layer::Shroud);
    }
    put(Comp::Psu.into(), Kind::Psu, around(pc[0], pc[1], PSU[0], PSU[1]), Layer::Psu);
    let rows = layout::hdd_rows(cfg.hdd);
    for i in (0..cfg.hdd as usize).rev() {
        let p = layout::hdd_center(c, cfg.hdd, i);
        // De bakerste diskene stikker fram i stabelen.
        let (dx, dy) = if i >= rows { (-14.0, 5.0) } else { (0.0, 0.0) };
        put(Target::new(Comp::Hdd, i as u8), Kind::Hdd, around(p[0] + dx, p[1] + dy, HDD[0], HDD[1]), Layer::Hdd(i as u8));
    }
    for i in 0..cfg.ssd as usize {
        let p = layout::ssd_center(c, i);
        let o = 8.0 * (i / 2) as f64;
        put(Target::new(Comp::Ssd, i as u8), Kind::Ssd, around(p[0] - o, p[1] + o, SSD[0], SSD[1]), Layer::Ssd(i as u8));
    }
    put(Comp::Board.into(), Kind::Board, on(&Rect::new(0.0, 0.0, bd.w, bd.h)), Layer::Board);
    let pad = |r: &Rect, p: f64| Rect::new(r.x - p, r.y - p, r.w + 2.0 * p, r.h + 2.0 * p);
    let mut fixed = |comp: Comp, r: &Rect| put(comp.into(), Kind::Fixed, on(r), Layer::Board);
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
    put(Comp::Cpu.into(), Kind::Cpu, on(&Rect::new(s.cx() - 19.5, s.cy() - 22.5, 39.0, 45.0)), Layer::Cpu);
    for (i, r) in bd.m2.iter().enumerate() {
        if i < cfg.nvme as usize {
            put(Target::new(Comp::Nvme, i as u8), Kind::Nvme, on(&Rect::new(r.x, r.y + 0.5, 80.0, 22.0)), Layer::Nvme);
        }
        put(Comp::M2.into(), Kind::Cover, on(&Rect::new(r.x + 3.6, r.y + 0.3, r.w - 7.0, 22.4)), Layer::M2Cover);
    }
    for (i, slot) in model::ram_slots(cfg).into_iter().enumerate() {
        let r = bd.dimm[slot];
        put(Target::new(Comp::Ram, i as u8), Kind::Ram, on(&Rect::new(r.cx() - 3.6, r.cy() - 66.5, 7.2, 133.0)), Layer::Ram(i as u8));
    }
    if cfg.gpu_fans > 0 {
        let g = layout::gpu_center(c, cfg);
        let s = layout::gpu_size(cfg.gpu_fans);
        put(Comp::Gpu.into(), Kind::Gpu, around(g[0], g[1], s[0], s[2]), Layer::Gpu);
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
                put(comp.into(), Kind::Fan(cfg.mount != Mount::Top), if cfg.mount == Mount::Top { around(x, y, r.fan, FAN_T) } else { around(x, y, FAN_T, r.fan) }, layer);
            }
        }
        let (x, y) = at(0.0, 0.0);
        put(Comp::Radiator.into(), Kind::Radiator(cfg.mount != Mount::Top), if cfg.mount == Mount::Top { around(x, y, r.len, RAD_T) } else { around(x, y, RAD_T, r.len) }, Layer::Rad);
        let hose = hose_path(cfg, c, e);
        if !hide.hides(Comp::Hoses) {
            let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
            for p in &hose {
                lo = (lo.0.min(p.0), lo.1.min(p.1));
                hi = (hi.0.max(p.0), hi.1.max(p.1));
            }
            v.push(Item { target: Comp::Hoses.into(), kind: Kind::Hoses, r: Rect::new(lo.0, lo.1, hi.0 - lo.0, hi.1 - lo.1), layer: Layer::Cooler });
        }
        if !hide.hides(Comp::Pump) {
            v.push(Item { target: Comp::Pump.into(), kind: Kind::Pump, r: moved(around(k[0], k[1], 72.0, 72.0), Layer::Cooler, cfg, e), layer: Layer::Cooler });
        }
    } else {
        put(Comp::AirCooler.into(), Kind::Tower, Rect::new(k[0] - 24.6, -k[1] - 62.4, 24.6 * 2.0 + FAN_T + 0.6, 124.8), Layer::Cooler);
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
    let (b, d) = match cfg.mount {
        Mount::Top => ((end.x, end.y + half), (0.0, 1.0)),
        Mount::Rear => ((end.x + half, end.y), (1.0, 0.0)),
        Mount::Front => ((end.x - half, end.y), (-1.0, 0.0)),
    };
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
#[cfg(test)]
pub fn hit(cfg: &Config, c: &Case, e: f64, hide: Hide, x: f64, y: f64) -> Option<Target> {
    hit_in(&items(cfg, c, e, hide), cfg, c, e, x, y)
}

pub fn hit_in(list: &[Item], cfg: &Config, c: &Case, e: f64, x: f64, y: f64) -> Option<Target> {
    for it in list.iter().rev() {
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
            return Some(it.target);
        }
    }
    None
}

/// Står det meste av en flate bak dem som tegnes etter den?
fn hidden(r: &Rect, over: &[Item]) -> bool {
    let cut = |a: f64, b: f64, c: f64, d: f64| (b.min(d) - a.max(c)).max(0.0);
    over.iter().filter(|o| !matches!(o.kind, Kind::Hoses)).any(|o| cut(r.x, r.x + r.w, o.r.x, o.r.x + o.r.w) * cut(r.y, r.y + r.h, o.r.y, o.r.y + o.r.h) > 0.5 * r.w * r.h)
}

/// Rammen rundt det som tegnes.
pub(super) fn hull(rects: impl Iterator<Item = Rect>) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for r in rects {
        x0 = x0.min(r.x);
        y0 = y0.min(r.y);
        x1 = x1.max(r.x + r.w);
        y1 = y1.max(r.y + r.h);
    }
    if x1 < x0 { Rect::new(-100.0, -100.0, 200.0, 200.0) } else { Rect::new(x0, y0, x1 - x0, y1 - y0) }
}

// ---------------------------------------------------------------- tegning

#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    pub bg: [f64; 3],
    pub accent: [f64; 3],
    /// Aksentlyset, svart når det er av.
    pub light: [f64; 3],
}

/// Hva fargene i en del blir til i den termiske visningen.
#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Own,
    /// Ingen måling: dempet grått.
    Grey,
    /// Fargen til den målte temperaturen.
    Heat([f32; 3]),
}

thread_local! {
    /// Tonen til delen som tegnes. Alle fargene i den går gjennom [`rgb`].
    static TONE: Cell<Tone> = const { Cell::new(Tone::Own) };
}

pub(super) fn rgb(cr: &Context, h: u32, a: f64) {
    let c = [16, 8, 0].map(|s| f64::from((h >> s) & 255) / 255.0);
    let c = match TONE.with(Cell::get) {
        Tone::Own => c,
        Tone::Grey => [heat::grey(c); 3],
        Tone::Heat(t) => heat::tint(c, t),
    };
    cr.set_source_rgba(c[0], c[1], c[2], a);
}

pub(super) fn rr(cr: &Context, r: &Rect, rad: f64) {
    let rad = rad.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    cr.new_sub_path();
    cr.arc(r.x + r.w - rad, r.y + rad, rad, -PI / 2.0, 0.0);
    cr.arc(r.x + r.w - rad, r.y + r.h - rad, rad, 0.0, PI / 2.0);
    cr.arc(r.x + rad, r.y + r.h - rad, rad, PI / 2.0, PI);
    cr.arc(r.x + rad, r.y + rad, rad, PI, 1.5 * PI);
    cr.close_path();
}

pub(super) fn block(cr: &Context, r: &Rect, rad: f64, fill: u32, edge: u32) {
    rr(cr, r, rad);
    rgb(cr, fill, 1.0);
    let _ = cr.fill_preserve();
    rgb(cr, edge, 1.0);
    cr.set_line_width(0.8);
    let _ = cr.stroke();
}

pub(super) fn line(cr: &Context, x0: f64, y0: f64, x1: f64, y1: f64) {
    cr.move_to(x0, y0);
    cr.line_to(x1, y1);
    let _ = cr.stroke();
}

pub(super) fn dot(cr: &Context, x: f64, y: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(x, y, r, 0.0, TAU);
    let _ = cr.fill();
}

/// Tekst midt på `y`, krympet til bredden.
#[allow(clippy::too_many_arguments)]
pub(super) fn say(cr: &Context, s: &str, x: f64, y: f64, size: f64, max: f64, bold: bool, align: f64) {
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

/// Så lenge må utsnittet stå før det ferdige bildet tegnes (s).
const SETTLE: f64 = 0.15;

/// Kretskortet ferdig forminsket, og matrisen og bildet det er laget av.
#[derive(Default)]
struct Shrunk(Option<([f64; 6], usize, ImageSurface, f64, f64)>);

/// Kretskortet i den størrelsen det vises. Forminskingen er det dyreste i hele
/// tegningen, så den deles på flere tråder og gjøres bare når størrelsen eller
/// plassen er en annen. Pikslene er de samme som når cairo gjør det i ett.
fn shrink(c: &mut Shrunk, s: &ImageSurface, m: gtk::cairo::Matrix, room: (i32, i32)) -> Option<(ImageSurface, f64, f64)> {
    let key = [m.xx(), m.yx(), m.xy(), m.yy(), m.x0(), m.y0()];
    let id = s.to_raw_none().addr();
    if let Some((k, i, done, x, y)) = &c.0
        && *k == key
        && *i == id
    {
        return Some((done.clone(), *x, *y));
    }
    let (sw, sh, stride, format) = (s.width(), s.height(), s.stride(), s.format());
    let (x1, y1) = m.transform_point(f64::from(sw), f64::from(sh));
    let (x0, y0) = ((m.x0().floor() as i32 - 1).max(0), (m.y0().floor() as i32 - 1).max(0));
    let (w, h) = ((x1.ceil() as i32 + 1).min(room.0) - x0, (y1.ceil() as i32 + 1).min(room.1) - y0);
    if w < 1 || h < 1 {
        return None;
    }
    let mut data = None;
    s.with_data(|src| {
        let src: &[u8] = src;
        data = textures::raster(w, h, if h > 200 { 6 } else { 1 }, false, &|cr| {
            // SAFETY: `src` lever ut `raster`, og flaten brukes bare som kilde.
            let Ok(s) = (unsafe { ImageSurface::create_for_data_unsafe(src.as_ptr().cast_mut(), format, sw, sh, stride) }) else { return };
            cr.translate(-f64::from(x0), -f64::from(y0));
            cr.transform(gtk::cairo::Matrix::new(key[0], key[1], key[2], key[3], key[4], key[5]));
            let _ = cr.set_source_surface(&s, 0.0, 0.0);
            cr.source().set_filter(gtk::cairo::Filter::Good);
            let _ = cr.paint();
        });
    })
    .ok()?;
    let done = ImageSurface::create_for_data(data?, gtk::cairo::Format::ARgb32, w, h, w * 4).ok()?;
    c.0 = Some((key, id, done.clone(), f64::from(x0), f64::from(y0)));
    Some((done, f64::from(x0), f64::from(y0)))
}

pub(super) struct Paint<'a> {
    pub cr: &'a Context,
    pub cfg: &'a Config,
    c: &'a Case,
    pub labels: &'a Labels,
    look: Look,
    pub lcd: Option<&'a str>,
    board: Option<&'a ImageSurface>,
    /// Det forminskede kretskortet, når det tegnes rett i piksler, og målene.
    shrunk: Option<&'a RefCell<Shrunk>>,
    /// `board` er i halv størrelse, og farten teller mer enn kantene.
    rough: bool,
    room: (i32, i32),
    /// Temperaturene, når den termiske visningen er på.
    heat: Option<&'a Heat>,
}

/// Tegner en del i tonen den har i den termiske visningen.
fn toned(heat: Option<&Heat>, t: Target, f: impl FnOnce()) {
    let tone = match heat {
        None => Tone::Own,
        Some(h) => h.of(t).map_or(Tone::Grey, |v| Tone::Heat(heat::color(v))),
    };
    TONE.with(|c| c.set(tone));
    f();
    TONE.with(|c| c.set(Tone::Own));
}

impl Paint<'_> {
    fn toned(&self, t: Target, f: impl FnOnce()) {
        toned(self.heat, t, f);
    }

    fn steel(&self) -> (u32, u32, u32) {
        match self.cfg.color.as_str() {
            "black" => (0x1c1e20, 0x3b3f44, 0x141517),
            "white" => (0xd4d7da, 0xf2f3f4, 0x3a3d41),
            _ => (0x43474d, 0x6d737b, 0x212427),
        }
    }

    /// Lyset, eller en dempet diffusor når det er av.
    pub fn light(&self) {
        let l = self.look.light;
        if self.heat.is_none() && l.iter().any(|v| *v > 0.02) {
            self.cr.set_source_rgb(l[0], l[1], l[2]);
        } else {
            rgb(self.cr, 0x7d838b, 1.0);
        }
    }

    pub fn item(&self, it: &Item) {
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
                let (name, size) = self.disk(it.target, 2);
                rgb(cr, 0x202327, 1.0);
                say(cr, if name.is_empty() { "3.5\" HDD" } else { name }, r.x + 7.0, r.y + r.h * 0.34, 10.0, r.w - 44.0, true, 0.0);
                say(cr, size, r.x + r.w - 6.0, r.y + r.h * 0.34, 8.6, 28.0, false, 1.0);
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
                say(cr, "2.5\" SATA", r.x + 11.0, r.y + 38.0, 8.0, r.w - 22.0, false, 0.0);
                let (name, size) = self.disk(it.target, 1);
                let (a, b) = textures::two_lines(name, 14);
                rgb(cr, 0xf2f4f6, 1.0);
                say(cr, &a, r.x + 11.0, r.y + 52.0, 7.6, r.w - 20.0, true, 0.0);
                say(cr, &b, r.x + 11.0, r.y + 61.5, 7.6, r.w - 20.0, true, 0.0);
                say(cr, size, r.x + 11.0, r.y + r.h - 17.0, 8.6, r.w - 22.0, true, 0.0);
            }
            Kind::Board => {
                if let Some(s) = self.board {
                    let _ = cr.save();
                    rr(cr, r, 2.0);
                    cr.clip();
                    cr.translate(r.x, r.y);
                    cr.scale(r.w / f64::from(s.width()), r.h / f64::from(s.height()));
                    let ready = self.shrunk.and_then(|c| shrink(&mut c.borrow_mut(), s, cr.matrix(), self.room));
                    if let Some((small, x, y)) = ready {
                        cr.identity_matrix();
                        let _ = cr.set_source_surface(&small, x, y);
                        cr.source().set_filter(gtk::cairo::Filter::Nearest);
                    } else {
                        let _ = cr.set_source_surface(s, 0.0, 0.0);
                        cr.source().set_filter(if self.rough { gtk::cairo::Filter::Bilinear } else { gtk::cairo::Filter::Good });
                    }
                    let _ = cr.paint();
                    let _ = cr.restore();
                }
            }
            Kind::Fixed => self.fixed(it.target.comp, r),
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
                let (name, _) = self.disk(it.target, 0);
                say(cr, if name.is_empty() { "NVMe" } else { name }, r.x + 10.0, r.cy(), 9.0, 64.0, true, 0.0);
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
                self.item(&Item { target: it.target, kind: Kind::Fan(true), r: Rect::new(r.x + 49.8, r.cy() - 60.0, FAN_T, 120.0), layer: it.layer });
            }
        }
    }

    /// Navnet og størrelsen på akkurat denne disken.
    fn disk(&self, t: Target, kind: usize) -> (&str, &str) {
        self.labels.disks[kind].get(t.unit as usize).map_or(("", ""), |d| (d.model.as_str(), d.size.as_str()))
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
    pub fn fixed(&self, comp: Comp, r: &Rect) {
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
                let first = comp == Comp::Pcie && r.w > 60.0 && [self.c.by, 0.0].iter().any(|o| (r.y + o - self.c.board.x16[0].y).abs() < 0.5);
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

/// Det det ferdige bildet er laget av.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Done {
    size: (f64, f64),
    scale: f64,
    cam: Cam,
    e: (f64, f64),
    fade: f64,
    rev: u64,
    rough: bool,
}

pub(super) struct State {
    cfg: Config,
    case: Case,
    labels: Labels,
    look: Look,
    lcd: Option<String>,
    explode: f64,
    goal: f64,
    hide: Hide,
    hover: Option<Target>,
    selected: Option<Target>,
    focus: Option<Target>,
    zoom: f64,
    pan: (f64, f64),
    cam: Option<Cam>,
    motion: Level,
    board: Option<ImageSurface>,
    /// Kretskortet i grått, laget første gang den termiske visningen trenger det.
    board_grey: Option<ImageSurface>,
    shrunk: RefCell<Shrunk>,
    /// Kretskortet i halv størrelse, og bildet det er laget av. Det brukes
    /// bare mens utsnittet er i bevegelse (`rough`).
    half: Option<(usize, ImageSurface)>,
    rough: bool,
    /// Hvor lenge utsnittet har stått siden, og når glideren sist ble dratt.
    still_for: f64,
    dragged: Option<std::time::Instant>,
    thermal: bool,
    airflow: bool,
    heat: Heat,
    /// Hvor langt pilene har gått (mm).
    phase: f64,
    /// Øker når innholdet er endret, så det ferdige bildet må lages på nytt.
    rev: u64,
    /// Alt som står stille, ferdig tegnet: markeringen og pilene legges oppå.
    done: Option<(Done, ImageSurface)>,
    /// Kameraets mål i en gitt størrelse; regnes bare ut når noe er endret.
    goal_at: Option<((f64, f64), Cam)>,
    /// Komponenten som er åpnet, og glideren i den.
    inner: Option<Inside>,
    inner_e: f64,
    inner_goal: f64,
    /// Overgangen når visningen bytter mellom kabinettet og en komponent.
    fade: f64,
    /// Trinnet i byggeveiledningen.
    guide: Option<Play>,
    /// Delen som vises alene, og utsnittet fra før.
    solo: Option<Target>,
    solo_stash: Option<(f64, (f64, f64), Option<Target>)>,
    wheels: Wheels,
}

impl State {
    /// Flatene som er med nå, der de står, og hvor langt hver er tonet inn.
    fn shown(&self, e: f64) -> Vec<(Item, f64)> {
        items(&self.cfg, &self.case, e, self.hide)
            .into_iter()
            .filter(|i| self.solo.is_none_or(|f| i.target == f || (solo::belongs(f, i.target) && self.guide.is_none_or(|g| g.shift(i.target.comp, i.layer, &self.cfg).is_some()))))
            .filter_map(|i| match &self.guide {
                Some(g) if self.solo.is_none() => guide2d::at(&i, g, &self.cfg, &self.case).map(|(r, a)| (Item { r, ..i }, a)),
                _ => Some((i, 1.0)),
            })
            .collect()
    }

    /// Smådelen er med når ingen annen vises alene.
    fn has(&self, sub: super::Sub) -> bool {
        self.solo.and_then(|t| t.sub).is_none_or(|s| s == sub)
    }

    fn new() -> State {
        let cfg = Config::resolve(&Default::default(), &Found::default());
        State {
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
            board_grey: None,
            shrunk: RefCell::default(),
            half: None,
            rough: false,
            still_for: 0.0,
            dragged: None,
            thermal: false,
            airflow: false,
            heat: Heat::default(),
            phase: f64::from(flow::SPACING) / 2.0,
            rev: 0,
            done: None,
            goal_at: None,
            inner: None,
            inner_e: 0.0,
            inner_goal: 1.0,
            fade: 1.0,
            guide: None,
            solo: None,
            solo_stash: None,
            wheels: Wheels::default(),
        }
    }
}

/// Et ferdig oppsett til målingen i `bench.rs`.
#[cfg(test)]
pub(super) fn bench_state(cfg: &Config, labels: &Labels, e: f64, open: Option<Target>, selected: Option<Target>) -> State {
    State {
        case: layout::case(cfg.form),
        cfg: cfg.clone(),
        labels: labels.clone(),
        lcd: Some("54 °C".into()),
        explode: e,
        goal: e,
        selected,
        inner: open.map(|t| inside::plan(t, cfg, labels)),
        inner_e: e,
        inner_goal: e,
        ..State::new()
    }
}

#[cfg(test)]
pub(super) fn bench_thermal(s: &mut State, heat: Heat) {
    (s.thermal, s.airflow, s.heat) = (true, true, heat);
}

/// Glemmer det ferdige bildet, så alt må tegnes.
#[cfg(test)]
pub(super) fn forget(s: &mut State) {
    s.done = None;
}

#[cfg(test)]
pub(super) fn set_rough(s: &mut State, on: bool) {
    s.rough = on;
}

/// Utsnittet i forhold til det ferdige, som mens glideren dras. 1: på plass.
#[cfg(test)]
pub(super) fn nudge(s: &mut State, f: f64, w: f64, h: f64) {
    let g = FlatPc::goal_cam(s, w, h);
    s.motion = Level::Full;
    s.cam = Some(Cam { k: g.k * f, ..g });
}

pub struct FlatPc {
    pub area: gtk::DrawingArea,
    s: RefCell<State>,
    pub on_hover: crate::widgets::Slot<dyn Fn(Option<Target>, f32, f32)>,
    pub on_pick: crate::widgets::Slot<dyn Fn(Option<Target>, bool)>,
    pub on_wake: crate::widgets::Slot<dyn Fn()>,
    moved: Cell<bool>,
    drag: Cell<(f64, f64)>,
    last_click: Cell<(i64, Option<Target>)>,
}

/// Tegner hele visningen, `w` × `h` logiske piksler. Med `scale` (piksler per
/// logisk piksel) tegnes alt som står stille, bare når det er endret.
pub(super) fn paint(s: &mut State, cr: &Context, w: f64, h: f64, scale: Option<f64>) {
    super::debug_count();
    let cam = match (s.cam, s.motion) {
        (Some(c), Level::Full) => c,
        _ => FlatPc::goal_cam(s, w, h),
    };
    s.cam = Some(cam);
    let view = |cr: &Context| {
        cr.translate(w / 2.0, h / 2.0);
        cr.scale(cam.k, cam.k);
        cr.translate(-cam.x, -cam.y);
    };
    let ready = scale.and_then(|scale| {
        let key = Done { size: (w, h), scale, cam, e: (s.explode, s.inner_e), fade: s.fade, rev: s.rev, rough: s.rough };
        if s.done.as_ref().is_none_or(|d| d.0 != key) {
            // En ny flate hver gang: GTK kan fortsatt holde på den forrige.
            let new = ImageSurface::create(gtk::cairo::Format::Rgb24, (w * scale).ceil() as i32, (h * scale).ceil() as i32).ok()?;
            let c = Context::new(&new).ok()?;
            c.scale(scale, scale);
            still(s, &c, view, Some((new.width(), new.height())));
            drop(c);
            s.done = Some((key, new));
        }
        let new = &s.done.as_ref()?.1;
        let _ = cr.save();
        cr.scale(1.0 / scale, 1.0 / scale);
        let _ = cr.set_source_surface(new, 0.0, 0.0);
        cr.source().set_filter(gtk::cairo::Filter::Nearest);
        let _ = cr.paint();
        let _ = cr.restore();
        Some(())
    });
    if ready.is_none() {
        let _ = cr.save();
        still(s, cr, view, None);
        let _ = cr.restore();
    }
    view(cr);
    if s.fade < 1.0 {
        return;
    }
    let s = &*s;
    match &s.inner {
        Some(k) => {
            FlatPc::draw_rotors(cr, s, k);
            FlatPc::mark_inner(cr, s, k);
        }
        None => {
            FlatPc::mark_whole(cr, s);
            if s.airflow && s.guide.is_none() && s.solo.is_none() && s.hide != Hide::Rest {
                stream(cr, &s.cfg, &s.case, s.explode, Some(s.phase));
            }
        }
    }
}

/// Bakgrunnen og alle delene. `room` er målene når `cr` tegner rett i piksler.
fn still(s: &mut State, cr: &Context, view: impl Fn(&Context), room: Option<(i32, i32)>) {
    if s.board.is_none() {
        s.board = textures::board_surface(&s.case.board, s.cfg.green, &s.labels, 5.0);
        s.board_grey = None;
        s.shrunk = RefCell::default();
    }
    if s.thermal && s.board_grey.is_none() {
        s.board_grey = s.board.as_ref().and_then(greyed);
    }
    let whole = if s.thermal { &s.board_grey } else { &s.board };
    let id = whole.as_ref().map_or(0, |b| b.to_raw_none().addr());
    if s.rough && room.is_some() && s.half.as_ref().is_none_or(|h| h.0 != id) {
        s.half = whole.as_ref().and_then(halved).map(|h| (id, h));
    }
    let s = &*s;
    cr.set_source_rgb(s.look.bg[0], s.look.bg[1], s.look.bg[2]);
    let _ = cr.paint();
    view(cr);
    EXPLODE.with(|e| e.set(s.explode));
    let whole = if s.thermal { s.board_grey.as_ref() } else { s.board.as_ref() };
    // I bevegelse tegnes det halve kortet rett inn; forminskingen lønner seg
    // bare når den kan brukes om igjen.
    let half = s.half.as_ref().filter(|_| s.rough && room.is_some()).map(|h| &h.1);
    let board = half.or(whole);
    let p = Paint { cr, cfg: &s.cfg, c: &s.case, labels: &s.labels, look: s.look, lcd: s.lcd.as_deref(), board, shrunk: room.filter(|_| half.is_none()).map(|_| &s.shrunk), rough: half.is_some(), room: room.unwrap_or_default(), heat: s.thermal.then_some(&s.heat) };
    if s.fade < 1.0 {
        cr.push_group();
    }
    match &s.inner {
        Some(k) => FlatPc::draw_inner(&p, s, k),
        None => {
            FlatPc::draw_whole(&p, s);
            if s.airflow && s.guide.is_none() && s.solo.is_none() && s.hide != Hide::Rest {
                stream(cr, &s.cfg, &s.case, s.explode, None);
            }
        }
    }
    if s.fade < 1.0 {
        let _ = cr.pop_group_to_source();
        let _ = cr.paint_with_alpha(s.fade);
    }
}

/// Et bilde i den dempede gråtonen til deler uten måling.
/// Bildet i halv størrelse: fire piksler blir til én.
fn halved(s: &ImageSurface) -> Option<ImageSurface> {
    let (w, h) = ((s.width() + 1) / 2, (s.height() + 1) / 2);
    let out = ImageSurface::create(s.format(), w, h).ok()?;
    let cr = Context::new(&out).ok()?;
    cr.scale(f64::from(w) / f64::from(s.width()), f64::from(h) / f64::from(s.height()));
    cr.set_source_surface(s, 0.0, 0.0).ok()?;
    cr.source().set_filter(gtk::cairo::Filter::Good);
    cr.paint().ok()?;
    drop(cr);
    Some(out)
}

fn greyed(s: &ImageSurface) -> Option<ImageSurface> {
    let mut out = ImageSurface::create(gtk::cairo::Format::Rgb24, s.width(), s.height()).ok()?;
    let c = Context::new(&out).ok()?;
    c.set_source_surface(s, 0.0, 0.0).ok()?;
    c.paint().ok()?;
    drop(c);
    out.flush();
    for p in out.data().ok()?.as_chunks_mut::<4>().0 {
        let g = heat::grey([p[2], p[1], p[0]].map(|v| f64::from(v) / 255.0));
        let g = (g * 255.0).round() as u8;
        *p = [g, g, g, 255];
    }
    Some(out)
}

/// Punktene på strømningslinjene i planet, når glideren står på `e`.
fn stream_lines(cfg: &Config, c: &Case, e: f64) -> Vec<Vec<flow::Point>> {
    flow::streams(c, cfg)
        .iter()
        .map(|s| {
            let pts: Vec<(glam::Vec3, f64)> = s
                .iter()
                .map(|w| {
                    let r = moved(Rect::new(w.p[0], -w.p[1], 0.0, 0.0), w.layer, cfg, e);
                    (glam::Vec3::new(r.x as f32, r.y as f32, 0.0), w.warm)
                })
                .collect();
            flow::curve(&pts, 7.0)
        })
        .collect()
}

/// Luftstrømmen: linjer med piler, som i 3D. Linjene står i det ferdige
/// bildet; bare pilene (`phase`) tegnes for hvert steg.
fn stream(cr: &Context, cfg: &Config, c: &Case, e: f64, phase: Option<f64>) {
    let at = |p: &flow::Point| (f64::from(p.p.x), f64::from(p.p.y));
    let paint = |w: f32, a: f64| {
        let c = heat::air(f64::from(w)).map(f64::from);
        cr.set_source_rgba(c[0], c[1], c[2], a);
    };
    let _ = cr.save();
    cr.set_line_cap(gtk::cairo::LineCap::Butt);
    cr.set_line_join(gtk::cairo::LineJoin::Round);
    for l in stream_lines(cfg, c, e).iter().filter(|l| l.len() > 2) {
        let Some(phase) = phase else {
            // En mørk kant skiller linjen fra lyse deler bak.
            cr.set_source_rgba(0.0, 0.0, 0.0, 0.34);
            cr.set_line_width(4.6);
            l.iter().for_each(|p| cr.line_to(at(p).0, at(p).1));
            let _ = cr.stroke();
            cr.set_line_width(1.5);
            let step = |p: &flow::Point| (p.warm * 24.0) as i32;
            let mut i = 0;
            while i + 1 < l.len() {
                let mut j = i + 1;
                while j + 1 < l.len() && step(&l[j]) == step(&l[i]) {
                    j += 1;
                }
                paint(l[i].warm, 0.75);
                l[i..=j].iter().for_each(|p| cr.line_to(at(p).0, at(p).1));
                let _ = cr.stroke();
                i = j;
            }
            continue;
        };
        let (gap, half) = (f64::from(flow::SPACING), f64::from(flow::HALF) * 0.86);
        let end = f64::from(l[l.len() - 1].along);
        let mut s = phase.rem_euclid(gap);
        let mut i = 1;
        while s < end {
            while i + 1 < l.len() && f64::from(l[i].along) < s {
                i += 1;
            }
            let (a, b) = (&l[i - 1], &l[i]);
            let ((ax, ay), (bx, by)) = (at(a), at(b));
            let k = ((s - f64::from(a.along)) / f64::from(b.along - a.along).max(1e-6)).clamp(0.0, 1.0);
            let n = (bx - ax).hypot(by - ay).max(1e-6);
            let (dx, dy) = ((bx - ax) / n, (by - ay) / n);
            let (x, y) = (ax + (bx - ax) * k, ay + (by - ay) * k);
            let edge = (s.min(end - s) / 26.0).clamp(0.0, 1.0);
            let back = half * 1.15;
            for (w, dark) in [(5.0, true), (2.6, false)] {
                if dark {
                    cr.set_source_rgba(0.0, 0.0, 0.0, 0.34 * edge);
                } else {
                    paint(b.warm, edge);
                }
                cr.set_line_width(w);
                cr.move_to(x - dx * back - dy * half, y - dy * back + dx * half);
                cr.line_to(x, y);
                cr.line_to(x - dx * back + dy * half, y - dy * back - dx * half);
                let _ = cr.stroke();
            }
            s += gap;
        }
    }
    let _ = cr.restore();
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
        let f = Rc::new(FlatPc {
            area,
            s: RefCell::new(State::new()),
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

    /// Innholdet er endret: alt tegnes på nytt.
    fn change(&self, f: impl FnOnce(&mut State)) {
        self.touch(|s| {
            s.rev += 1;
            f(s);
        });
    }

    /// Noe oppå bildet, eller utsnittet, er endret.
    fn touch(&self, f: impl FnOnce(&mut State)) {
        {
            let mut s = self.s.borrow_mut();
            s.goal_at = None;
            f(&mut s);
        }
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
            if let Some(k) = s.inner.take() {
                s.inner = Some(inside::plan(k.target, &s.cfg, &s.labels));
            }
        });
    }

    pub fn set_look(&self, look: Look) {
        if self.s.borrow().look != look {
            self.change(|s| s.look = look);
        }
    }

    /// Termisk visning og luftstrøm.
    pub fn set_layers(&self, thermal: bool, airflow: bool) {
        let old = {
            let s = self.s.borrow();
            (s.thermal, s.airflow)
        };
        if old != (thermal, airflow) {
            self.change(|s| (s.thermal, s.airflow) = (thermal, airflow));
        }
    }

    /// De siste målte temperaturene, i hele grader.
    pub fn set_heat(&self, h: &Heat) {
        if self.s.borrow().heat == *h {
            return;
        }
        if self.s.borrow().thermal {
            self.change(|s| s.heat.clone_from(h));
        } else {
            self.s.borrow_mut().heat.clone_from(h);
        }
    }

    /// Viftene slik de er målt. Bildet vekkes bare når en som sto, skal gå.
    pub fn show_fans(&self, f: &Fans) {
        let start = {
            let mut s = self.s.borrow_mut();
            s.wheels.fans != *f && s.wheels.set(f) && s.inner.is_some()
        };
        if start && let Some(f) = self.on_wake.borrow().as_ref() {
            f();
        }
    }

    pub fn set_lcd(&self, t: Option<String>) {
        if self.s.borrow().lcd != t {
            self.change(|s| s.lcd = t);
        }
    }

    pub fn set_motion(&self, m: Level) {
        if self.s.borrow().motion != m {
            self.touch(|s| s.motion = m);
        }
    }

    /// Glideren: den for hele PC-en, eller den for komponenten som er åpnet.
    pub fn set_explode(&self, e: f64, follow: bool) {
        self.touch(|s| {
            let jump = follow || s.motion != Level::Full;
            let (cur, goal) = if s.inner.is_some() { (&mut s.inner_e, &mut s.inner_goal) } else { (&mut s.explode, &mut s.goal) };
            *goal = e.clamp(0.0, 1.0);
            if jump {
                *cur = *goal;
                // Dras glideren, er det farten som teller; det ferdige bildet
                // kommer når den står.
                let now = std::time::Instant::now();
                s.rough |= s.dragged.is_some_and(|t| now.duration_since(t).as_secs_f64() < SETTLE);
                s.dragged = Some(now);
                s.still_for = 0.0;
            }
        });
    }

    /// Åpner en komponent (`None`: tilbake til hele PC-en).
    pub fn open(&self, t: Option<Target>, e: f64) {
        self.change(|s| {
            s.inner = t.map(|t| inside::plan(t, &s.cfg, &s.labels));
            let full = s.motion == Level::Full;
            s.inner_goal = e.clamp(0.0, 1.0);
            s.inner_e = if full { 0.0 } else { s.inner_goal };
            s.fade = if full { 0.0 } else { 1.0 };
            s.focus = None;
            s.hover = None;
            s.zoom = 1.0;
            s.pan = (0.0, 0.0);
            s.cam = None;
        });
    }

    pub fn set_hide(&self, h: Hide) {
        self.change(|s| {
            s.hide = h;
            s.focus = s.focus.filter(|t| !h.hides(t.comp));
        });
    }

    pub fn select(&self, c: Option<Target>) {
        if self.s.borrow().selected != c {
            self.touch(|s| s.selected = c);
        }
    }

    pub fn set_hover(&self, c: Option<Target>) {
        if self.s.borrow().hover != c {
            self.touch(|s| s.hover = c);
        }
    }

    pub fn focus_on(&self, c: Option<Target>) {
        self.touch(|s| {
            s.focus = c;
            s.zoom = 1.0;
            s.pan = (0.0, 0.0);
        });
    }

    pub fn focused(&self) -> Option<Target> {
        self.s.borrow().focus
    }

    /// Går til et trinn i byggeveiledningen, eller ut av den.
    pub fn set_guide(&self, step: Option<(Id, bool)>) {
        self.change(|s| {
            s.guide = step.map(|(id, apart)| Play::new(id, apart, s.motion == Level::Full));
            s.focus = None;
        });
    }

    pub fn guide(&self) -> Option<Play> {
        self.s.borrow().guide
    }

    /// Setter delene i trinnet der glideren står.
    pub fn put_guide(&self, t: f64) {
        self.change(|s| {
            if let Some(g) = s.guide.as_mut() {
                g.put(t);
            }
        });
    }

    /// Viser én del alene, eller går tilbake til det samme utsnittet.
    pub fn set_solo(&self, t: Option<Target>) {
        if self.s.borrow().solo == t {
            return;
        }
        self.change(|s| {
            if t.is_some() && s.solo.is_none() {
                s.solo_stash = Some((s.zoom, s.pan, s.focus));
            }
            s.solo = t;
            (s.zoom, s.pan, s.focus) = match s.solo_stash.take_if(|_| t.is_none()) {
                Some(old) => old,
                None => (1.0, (0.0, 0.0), None),
            };
            s.hover = None;
            s.fade = if s.motion == Level::Full { 0.0 } else { 1.0 };
            s.cam = None;
        });
    }

    /// Vanlig utsnitt igjen.
    pub fn reset_zoom(&self) {
        self.change(|s| (s.zoom, s.pan) = (1.0, (0.0, 0.0)));
    }

    pub fn zoom_by(&self, f: f64) {
        self.touch(|s| s.zoom = (s.zoom * f).clamp(0.5, 9.0));
    }

    pub fn pan_by(&self, dx: f64, dy: f64) {
        self.touch(|s| {
            let k = s.cam.map_or(1.0, |c| c.k);
            s.pan = (s.pan.0 - dx / k, s.pan.1 - dy / k);
        });
    }

    fn goal_cam(s: &State, w: f64, h: f64) -> Cam {
        let (r, margin) = if let Some(k) = &s.inner {
            let own = |f: Option<super::Sub>| k.parts.iter().filter(move |p| f.is_none_or(|x| p.sub == x)).map(|p| inside::paint::place(k, p, s.inner_goal));
            match s.focus.and_then(|t| t.sub) {
                Some(f) => {
                    // En liten del vises med litt av det rundt.
                    let r = hull(own(Some(f)));
                    let pad = (k.w.max(k.h) * 0.16 - r.w.max(r.h) / 2.0).max(0.0);
                    (Rect::new(r.x - pad, r.y - pad, r.w + 2.0 * pad, r.h + 2.0 * pad), 0.62)
                }
                None if s.solo.is_some() => (hull(own(s.solo.and_then(|t| t.sub))), 0.62),
                None => (hull(own(None)), 0.9),
            }
        } else if s.solo.is_some() {
            (hull(s.shown(s.goal).iter().map(|i| i.0.r)), 0.7)
        } else if let Some(g) = s.guide.filter(|_| s.focus.is_none()) {
            (guide2d::reach(&items(&s.cfg, &s.case, 0.0, Hide::None), &g, &s.cfg, &s.case), 0.86)
        } else {
            let all = items(&s.cfg, &s.case, s.goal, s.hide);
            match s.focus {
                Some(f) => (hull(all.iter().filter(|i| i.target == f).map(|i| i.r)), 0.55),
                None => {
                    let r = hull(all.iter().map(|i| i.r));
                    if s.airflow && s.guide.is_none() && s.solo.is_none() && s.hide != Hide::Rest {
                        let lines = stream_lines(&s.cfg, &s.case, s.goal);
                        (hull(lines.iter().flatten().map(|p| Rect::new(f64::from(p.p.x), f64::from(p.p.y), 0.0, 0.0)).chain([r])), 0.94)
                    } else {
                        (r, 0.92)
                    }
                }
            }
        };
        let min = if s.inner.is_some() { 4.0 } else { 40.0 };
        // Stien ligger øverst når noe er åpnet.
        let top = if s.inner.is_some() { 38.0f64.min(h * 0.2) } else { 0.0 };
        let k = (w * margin / r.w.max(min)).min((h - top) * margin / r.h.max(min)).max(0.01) * s.zoom;
        Cam { x: r.cx() + s.pan.0, y: r.cy() + s.pan.1 - top / 2.0 / k, k }
    }

    /// Ett steg i glidningen. `true` så lenge det er mer å gjøre.
    pub fn advance(&self, dt: f64) -> bool {
        let (w, h) = (f64::from(self.area.width()), f64::from(self.area.height()));
        if w < 2.0 || h < 2.0 {
            return false;
        }
        let mut s = self.s.borrow_mut();
        let goal = match s.goal_at {
            Some((size, g)) if size == (w, h) => g,
            _ => FlatPc::goal_cam(&s, w, h),
        };
        s.goal_at = Some(((w, h), goal));
        let full = s.motion == Level::Full;
        let mut busy = false;
        let mut glide = |cur: &mut f64, goal: f64| {
            if (*cur - goal).abs() > 1e-3 && full {
                let d = goal - *cur;
                let step = (dt * 1.05).min(d.abs() * (1.0 - (-dt / 0.14).exp())).max(dt * 0.05).min(d.abs());
                *cur += d.signum() * step;
                busy = true;
            } else {
                busy |= *cur != goal;
                *cur = goal;
            }
        };
        let (g, ig) = (s.goal, s.inner_goal);
        glide(&mut s.explode, g);
        glide(&mut s.inner_e, ig);
        if s.guide.as_mut().is_some_and(|g| g.tick(dt, full)) {
            s.rev += 1;
            busy = true;
        }
        let mut moving = busy;
        if s.fade < 1.0 {
            s.fade = if full { (s.fade + dt / 0.3).min(1.0) } else { 1.0 };
            busy = true;
        }
        let cam = s.cam.unwrap_or(goal);
        let far = (cam.x - goal.x).abs() * goal.k > 0.4 || (cam.y - goal.y).abs() * goal.k > 0.4 || (cam.k / goal.k - 1.0).abs() > 1e-3;
        if far && full {
            let t = 1.0 - (-dt / 0.13).exp();
            s.cam = Some(Cam { x: cam.x + (goal.x - cam.x) * t, y: cam.y + (goal.y - cam.y) * t, k: cam.k + (goal.k - cam.k) * t });
            busy = true;
            moving = true;
        } else if s.cam != Some(goal) {
            s.cam = Some(goal);
            self.area.queue_draw();
        }
        // I kabinettet ses viftene fra kanten; rundt går de bare i det som er åpnet.
        let mut shown = [false; spin::SLOTS];
        if let Some(k) = &s.inner {
            inside::paint::rotors(k, s.inner_e).iter().filter(|r| s.has(r.0)).for_each(|r| shown[r.1] = true);
        }
        busy |= s.wheels.step(dt as f32, full, &shown);
        // Pilene går jevnt bare ved full bevegelse; ellers står de.
        if s.airflow && s.guide.is_none() && s.solo.is_none() && full && s.inner.is_none() && s.hide != Hide::Rest {
            s.phase = (s.phase + f64::from(flow::SPEED) * dt).rem_euclid(f64::from(flow::SPACING));
            busy = true;
        }
        if moving && full {
            s.rough = true;
            s.still_for = 0.0;
        } else if s.rough {
            s.still_for += dt;
            if s.still_for >= SETTLE {
                s.rough = false;
                self.area.queue_draw();
            }
        }
        if busy {
            self.area.queue_draw();
        }
        busy || s.rough
    }

    fn draw(&self, cr: &Context, w: f64, h: f64) {
        // Med brutt skala ville det ferdige bildet blitt uskarpt.
        let scale = self.area.native().and_then(|n| n.surface()).map(|s| s.scale()).filter(|s| s.fract() == 0.0);
        paint(&mut self.s.borrow_mut(), cr, w, h, scale);
    }

    /// Det som er valgt eller pekt på, svakeste markering først.
    fn marks(s: &State) -> Vec<(Target, bool)> {
        [(s.hover.filter(|h| s.selected != Some(*h)), false), (s.selected, true)].into_iter().filter_map(|(t, on)| t.map(|t| (t, on))).collect()
    }

    fn mark(cr: &Context, s: &State, strong: bool, fill: bool) {
        let a = s.look.accent;
        cr.set_line_width((if strong { 2.4 } else { 1.4 }) / s.cam.map_or(1.0, |c| c.k));
        if fill {
            cr.set_source_rgba(a[0], a[1], a[2], if strong { 0.2 } else { 0.1 });
            let _ = cr.fill_preserve();
        }
        cr.set_source_rgba(a[0], a[1], a[2], if strong { 1.0 } else { 0.8 });
        let _ = cr.stroke();
    }

    fn draw_inner(p: &Paint, s: &State, k: &Inside) {
        let mut drives = 0;
        for q in &k.parts {
            let t = heat::sensor(k.target.with(q.sub), drives);
            drives += usize::from(q.sub == super::Sub::BrdNvme);
            if !s.has(q.sub) { continue; }
            p.toned(t, || inside::paint::part(p, k, q, &inside::paint::place(k, q, s.inner_e)));
        }
    }

    /// Viftene som har gått siden det ferdige bildet ble tegnet.
    fn draw_rotors(cr: &Context, s: &State, k: &Inside) {
        for (sub, slot, dir, r) in inside::paint::rotors(k, s.inner_e) {
            let turn = f64::from(s.wheels.angle[slot] - spin::REST[slot]) * dir;
            if turn != 0.0 && s.has(sub) {
                toned(s.thermal.then_some(&s.heat), k.target.with(sub), || inside::paint::rotor(cr, &r, turn));
            }
        }
    }

    fn mark_inner(cr: &Context, s: &State, k: &Inside) {
        if s.solo.is_some() { return; }
        for (t, strong) in FlatPc::marks(s) {
            for q in k.parts.iter().filter(|q| Some(q.sub) == t.sub) {
                let r = inside::paint::place(k, q, s.inner_e);
                if q.look == inside::Look::Arm {
                    inside::paint::arm_path(cr, q, &r);
                } else if inside::paint::round(q.look) && (r.w - r.h).abs() < 0.5 {
                    cr.new_sub_path();
                    cr.arc(r.cx(), r.cy(), r.w / 2.0 + 0.3, 0.0, TAU);
                } else {
                    let g = 0.3;
                    rr(cr, &Rect::new(r.x - g, r.y - g, r.w + 2.0 * g, r.h + 2.0 * g), 1.2);
                }
                // Store flater får bare en ramme, så det som ligger på dem, synes.
                FlatPc::mark(cr, s, strong, r.w * r.h < k.w * k.h * 0.8);
            }
        }
    }

    fn draw_whole(p: &Paint, s: &State) {
        let cr = p.cr;
        let shown = s.shown(s.explode);
        for (it, alpha) in &shown {
            if *alpha < 1.0 {
                cr.push_group();
                p.toned(it.target, || p.item(it));
                let _ = cr.pop_group_to_source();
                let _ = cr.paint_with_alpha(*alpha);
            } else {
                p.toned(it.target, || p.item(it));
            }
        }
        let list: Vec<Item> = shown.into_iter().map(|i| i.0).collect();
        if let Some(h) = p.heat {
            for (i, it) in list.iter().enumerate() {
                let Some(v) = h.of(it.target).filter(|_| hidden(&it.r, &list[i + 1..])) else { continue };
                // Den målte delen ligger bak en annen: formen skinner gjennom.
                let c = heat::color(v).map(f64::from);
                rr(p.cr, &it.r, 2.0);
                p.cr.set_source_rgba(c[0], c[1], c[2], 0.42);
                let _ = p.cr.fill_preserve();
                p.cr.set_source_rgba(c[0], c[1], c[2], 0.95);
                p.cr.set_line_width(1.6);
                let _ = p.cr.stroke();
            }
        }
    }

    fn mark_whole(cr: &Context, s: &State) {
        if s.solo.is_some() || (s.guide.is_none() && s.selected.is_none() && s.hover.is_none()) {
            return;
        }
        let shown = s.shown(s.explode);
        let list: Vec<Item> = shown.into_iter().map(|i| i.0).collect();
        if let Some(g) = &s.guide {
            // Delene i trinnet har samme ramme som det du peker på.
            for it in list.iter().filter(|i| guide2d::now(i, g, &s.cfg) && s.selected != Some(i.target)) {
                FlatPc::outline(cr, s, it, false);
            }
            guide2d::cues(cr, &items(&s.cfg, &s.case, 0.0, Hide::None), g, &s.cfg, &s.case, s.look.accent, 1.0 / s.cam.map_or(1.0, |c| c.k));
        }
        for (t, strong) in FlatPc::marks(s) {
            for it in list.iter().filter(|i| i.target == t) {
                FlatPc::outline(cr, s, it, strong);
            }
        }
    }

    /// Rammen rundt en del som er valgt, pekt på eller med i trinnet.
    fn outline(cr: &Context, s: &State, it: &Item, strong: bool) {
        let a = s.look.accent;
        match it.kind {
            Kind::Hoses => {
                let path = hose_path(&s.cfg, &s.case, s.explode);
                cr.set_line_width(17.0);
                cr.set_source_rgba(a[0], a[1], a[2], if strong { 0.45 } else { 0.25 });
                cr.move_to(path[0].0, path[0].1);
                path[1..].iter().for_each(|p| cr.line_to(p.0, p.1));
                let _ = cr.stroke();
                return;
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
        FlatPc::mark(cr, s, strong, !matches!(it.kind, Kind::Case | Kind::Glass));
    }

    /// Delen under et punkt i widgetens koordinater.
    pub fn pick_at(&self, x: f64, y: f64) -> Option<Target> {
        let s = self.s.borrow();
        let cam = s.cam?;
        let (w, h) = (f64::from(self.area.width()), f64::from(self.area.height()));
        let (x, y) = ((x - w / 2.0) / cam.k + cam.x, (y - h / 2.0) / cam.k + cam.y);
        match &s.inner {
            Some(k) => inside::paint::hit(k, s.inner_e, x, y).filter(|sub| s.has(*sub)).map(|sub| k.target.with(sub)),
            None => hit_in(&s.shown(s.explode).into_iter().map(|i| i.0).collect::<Vec<_>>(), &s.cfg, &s.case, s.explode, x, y),
        }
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
