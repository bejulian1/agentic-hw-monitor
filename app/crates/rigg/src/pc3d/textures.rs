//! Teksturene til PC-modellen, tegnet med cairo: hovedkortets kretskort
//! (loddemaske i svart eller grønn, kobberbaner, gjennomføringer, puter,
//! småkomponenter og silketrykk) og et atlas med etiketter. Navnene på
//! hovedkortet, prosessoren og skjermkortet er de som er lest av maskinen;
//! navnet på strømforsyningen er brukerens eget. Ingen bildefiler.

use super::layout::{Board, Rect};
use super::{Config, Labels};
use crate::lys3d::textures as lettering;
use crate::lys3d::mesh::UvRect;
use gtk::cairo::{self, Context, Format, ImageSurface};
use std::f64::consts::{PI, TAU};

/// Hvilken teksturplass bildet hører til (indeksen i skyggeleggeren).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tex {
    Board,
    Atlas,
    Lcd,
    /// Diskene og smådelene (`tags.rs`).
    Tags,
}

pub struct Image {
    pub tex: Tex,
    pub w: i32,
    pub h: i32,
    /// RGBA, ikke forhåndsmultiplisert, nederste rad først.
    pub rgba: Vec<u8>,
}

const MONO: &str = "Ubuntu Sans Mono";
pub(super) const SANS: &str = "Ubuntu Sans";
pub(super) const ATLAS: f64 = 2048.0;
/// Piksler per millimeter på hovedkortet.
pub const BOARD_PX: f64 = 8.0;

fn region(name: &str) -> [f64; 4] {
    match name {
        "psu" => [0.0, 0.0, 928.0, 384.0],
        "gpuback" => [936.0, 0.0, 1050.0, 315.0],
        "gpuside" => [936.0, 320.0, 960.0, 120.0],
        "cpu" => [0.0, 450.0, 448.0, 525.0],
        "pins" => [1550.0, 450.0, 400.0, 500.0],
        "ram" => [0.0, 1050.0, 504.0, 168.0],
        "m2" => [1144.0, 1050.0, 480.0, 160.0],
        "io" => [0.0, 1270.0, 560.0, 120.0],
        "chipset" => [568.0, 1270.0, 320.0, 320.0],
        "cr2032" => [896.0, 1270.0, 256.0, 256.0],
        "hub" => [1160.0, 1270.0, 160.0, 160.0],
        "choke" => [1328.0, 1270.0, 100.0, 100.0],
        "audio" => [1436.0, 1270.0, 160.0, 160.0],
        "bios" => [1604.0, 1270.0, 160.0, 120.0],
        _ => [2000.0, 2000.0, 40.0, 40.0],
    }
}

/// Uv-rektangelet for en etikett (v opp).
pub fn region_uv(name: &str) -> UvRect {
    let [x, y, w, h] = region(name);
    [((x + 1.0) / ATLAS) as f32, (1.0 - (y + h - 1.0) / ATLAS) as f32, ((x + w - 1.0) / ATLAS) as f32, (1.0 - (y + 1.0) / ATLAS) as f32]
}

pub fn board_uv() -> UvRect {
    [0.0, 0.0, 1.0, 1.0]
}

// ---------------------------------------------------------------- hjelpere

pub(super) fn hex(cr: &Context, h: u32) {
    hexa(cr, h, 1.0);
}

pub(super) fn hexa(cr: &Context, h: u32, a: f64) {
    cr.set_source_rgba(f64::from((h >> 16) & 255) / 255.0, f64::from((h >> 8) & 255) / 255.0, f64::from(h & 255) / 255.0, a);
}

pub(super) fn fill_rect(cr: &Context, x: f64, y: f64, w: f64, h: f64) {
    cr.rectangle(x, y, w, h);
    let _ = cr.fill();
}

fn circle(cr: &Context, x: f64, y: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(x, y, r, 0.0, TAU);
    let _ = cr.fill();
}

pub(super) fn ring(cr: &Context, x: f64, y: f64, r: f64, w: f64) {
    cr.new_sub_path();
    cr.set_line_width(w);
    cr.arc(x, y, r, 0.0, TAU);
    let _ = cr.stroke();
}

fn round_rect(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w.abs() / 2.0).min(h.abs() / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    cr.close_path();
}

/// Tekst midtstilt loddrett på `y`; `align` 0 venstre, 0,5 midt, 1 høyre.
#[allow(clippy::too_many_arguments)]
pub(super) fn text(cr: &Context, s: &str, x: f64, y: f64, size: f64, family: &str, bold: bool, align: f64) -> f64 {
    // Det smale mellomrommet finnes ikke i alle skrifter.
    let s = &s.replace('\u{202f}', " ");
    lettering::text_at(cr, s, x, y, size, family, bold, align)
}

/// Største skriftstørrelse opp til `size` der teksten får plass i `max`.
pub(super) fn fit_text(s: &str, max: f64, size: f64, bold: bool) -> f64 {
    let w = lettering::text_width(&s.replace('\u{202f}', " "), size, bold);
    if w > max { size * max / w } else { size }
}

/// Deler et navn på to linjer nær midten når det er langt.
pub fn two_lines(s: &str, max: usize) -> (String, String) {
    let s = s.trim();
    if s.chars().count() <= max {
        return (s.to_string(), String::new());
    }
    let mid = s.len() / 2;
    match s.char_indices().filter(|(_, c)| *c == ' ').map(|(i, _)| i).min_by_key(|i| i.abs_diff(mid)) {
        Some(i) => (s[..i].trim().to_string(), s[i..].trim().to_string()),
        None => (s.to_string(), String::new()),
    }
}

/// Prosessornavnet uten merker og pynt: produsent og modell.
pub fn short_cpu(name: &str) -> (String, String) {
    let clean = name.replace("(R)", "").replace("(TM)", "").replace("(tm)", "").replace(" CPU", "").replace(" Processor", "");
    let clean = clean.split('@').next().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
    // «8-Core» og lignende står i detaljene.
    let words: Vec<&str> = clean.split(' ').filter(|w| !w.ends_with("-Core") && !w.is_empty()).collect();
    match words.split_first() {
        Some((v, rest)) if ["AMD", "Intel"].contains(v) => ((*v).to_string(), rest.join(" ")),
        _ => (String::new(), words.join(" ")),
    }
}

/// Skjermkortnavnet delt i produsent, serie og modell.
pub fn short_gpu(name: &str) -> (String, String) {
    let n = name.trim();
    let n = n.strip_prefix("NVIDIA").unwrap_or(n).trim();
    match n.split_once("RTX").map(|x| ("RTX", x)).or_else(|| n.split_once("GTX").map(|x| ("GTX", x))) {
        Some((k, (a, b))) if !b.trim().is_empty() => (a.trim().to_string(), format!("{k} {}", b.trim())),
        _ => (String::new(), n.to_string()),
    }
}

pub(super) fn surface(w: i32, h: i32) -> Option<(ImageSurface, Context)> {
    let s = ImageSurface::create(Format::ARgb32, w, h).ok()?;
    let cr = Context::new(&s).ok()?;
    Some((s, cr))
}

/// En rad fra cairos ARGB32 (forhåndsmultiplisert, BGRA i minnet) til RGBA.
fn to_rgba(src: &[u8], dst: &mut [u8]) {
    let (src, dst) = (src.as_chunks::<4>().0, dst.as_chunks_mut::<4>().0);
    // Nesten alt er dekkende; da byttes bare rekkefølgen.
    if src.iter().fold(255, |a, p| a & p[3]) == 255 {
        for (d, p) in dst.iter_mut().zip(src) {
            *d = [p[2], p[1], p[0], 255];
        }
        return;
    }
    for (d, p) in dst.iter_mut().zip(src) {
        let a = u32::from(p[3]);
        if a == 0 {
            continue;
        }
        let un = |v: u8| if a == 255 { v } else { ((u32::from(v) * 255 + a / 2) / a).min(255) as u8 };
        *d = [un(p[2]), un(p[1]), un(p[0]), p[3]];
    }
}

/// Tegner et bilde i `n` vannrette bånd, hvert i sin tråd. Båndene er hele
/// piksler høye og tegnes med de samme kallene, så skjøtene ikke finnes.
/// `flip`: RGBA med nederste rad først (GL), ellers cairos eget format.
pub(super) fn raster(w: i32, h: i32, n: i32, flip: bool, draw: &(dyn Fn(&Context) + Sync)) -> Option<Vec<u8>> {
    let row = w as usize * 4;
    let mut out = vec![0u8; row * h as usize];
    let band = (h + n - 1) / n;
    let one = |i: usize, dst: &mut [u8]| -> Option<()> {
        let rows = (dst.len() / row) as i32;
        let top = if flip { h - i as i32 * band - rows } else { i as i32 * band };
        let (mut s, cr) = surface(w, rows)?;
        cr.translate(0.0, -f64::from(top));
        draw(&cr);
        drop(cr);
        s.flush();
        let stride = s.stride() as usize;
        let data = s.data().ok()?;
        let lines = data.chunks(stride).map(|l| &l[..row]);
        if flip {
            dst.chunks_exact_mut(row).rev().zip(lines).for_each(|(d, l)| to_rgba(l, d));
        } else {
            dst.chunks_exact_mut(row).zip(lines).for_each(|(d, l)| d.copy_from_slice(l));
        }
        Some(())
    };
    let ok = if n <= 1 {
        one(0, &mut out).is_some()
    } else {
        std::thread::scope(|s| {
            let one = &one;
            let jobs: Vec<_> = out.chunks_mut(row * band as usize).enumerate().map(|(i, d)| s.spawn(move || one(i, d).is_some())).collect();
            jobs.into_iter().fold(true, |a, j| a & j.join().unwrap_or(false))
        })
    };
    ok.then_some(out)
}

/// En tekstur på `w` × `h` piksler, tegnet av `draw`.
pub(super) fn image(tex: Tex, w: i32, h: i32, n: i32, draw: &(dyn Fn(&Context) + Sync)) -> Option<Image> {
    Some(Image { tex, w, h, rgba: raster(w, h, n, true, draw)? })
}

#[cfg(test)]
pub(super) fn finish_for_bench(mut s: ImageSurface) -> (i32, i32, Vec<u8>) {
    s.flush();
    let (w, h, stride) = (s.width(), s.height(), s.stride() as usize);
    let row = w as usize * 4;
    let mut out = vec![0u8; row * h as usize];
    let data = s.data().unwrap();
    out.chunks_exact_mut(row).zip(data.chunks(stride)).for_each(|(d, l)| to_rgba(&l[..row], d));
    drop(data);
    (w, h, out)
}

/// Fast tallrekke (xorshift), så kretskortet ser likt ut hver gang.
pub(super) struct Rng(pub u32);

impl Rng {
    pub fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        f64::from(self.0) / f64::from(u32::MAX)
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }
}

// ---------------------------------------------------------------- kretskortet

/// Fargene for en loddemaske.
pub struct Mask {
    pub base: u32,
    pub pour: u32,
    pub trace: u32,
    pub fine: u32,
    pub silk: u32,
}

pub fn mask(green: bool) -> Mask {
    if green {
        Mask { base: 0x0a3d22, pour: 0x0c4728, trace: 0x1e7044, fine: 0x145737, silk: 0xf0f4ef }
    } else {
        Mask { base: 0x121416, pour: 0x191c1f, trace: 0x3a4149, fine: 0x272c32, silk: 0xdfe3e6 }
    }
}

type P = (f64, f64);

/// `n` parallelle baner fra `a` til `b` med 45°-knekk. Banene ligger ved siden
/// av hverandre langs `da` i starten og `db` i enden (avstand per bane).
fn bus(cr: &Context, a: P, da: P, b: P, db: P, n: usize, bend: f64) {
    for i in 0..n {
        let k = i as f64;
        let (x0, y0) = (a.0 + da.0 * k, a.1 + da.1 * k);
        let (x1, y1) = (b.0 + db.0 * k, b.1 + db.1 * k);
        let (dx, dy) = (x1 - x0, y1 - y0);
        cr.move_to(x0, y0);
        if dy.abs() >= dx.abs() {
            // Rett, skrått, rett.
            let straight = (dy.abs() - dx.abs()) * bend * dy.signum();
            cr.line_to(x0, y0 + straight);
            cr.line_to(x1, y0 + straight + dx.abs() * dy.signum());
        } else {
            let straight = (dx.abs() - dy.abs()) * bend * dx.signum();
            cr.line_to(x0 + straight, y0);
            cr.line_to(x0 + straight + dy.abs() * dx.signum(), y1);
        }
        cr.line_to(x1, y1);
        let _ = cr.stroke();
    }
}

/// Lengdetilpasset bane: en rett linje med små bukter.
fn meander(cr: &Context, x0: f64, x1: f64, y: f64, amp: f64, from: f64, bumps: usize) {
    let r = 0.55;
    cr.move_to(x0, y);
    let mut x = x0 + (x1 - x0) * from;
    let s = (x1 - x0).signum();
    cr.line_to(x, y);
    for _ in 0..bumps {
        cr.line_to(x, y - amp);
        x += s * r * 1.6;
        cr.line_to(x, y - amp);
        cr.line_to(x, y);
        x += s * r * 1.6;
        cr.line_to(x, y);
    }
    cr.line_to(x1, y);
    let _ = cr.stroke();
}

fn via(cr: &Context, m: &Mask, x: f64, y: f64, r: f64) {
    hex(cr, m.trace);
    circle(cr, x, y, r);
    hexa(cr, 0x000000, 0.75);
    circle(cr, x, y, r * 0.45);
}

/// Liten motstand eller kondensator med tinnede ender.
fn smd(cr: &Context, x: f64, y: f64, w: f64, h: f64, body: u32) {
    let across = w >= h;
    hex(cr, 0xb8bcc0);
    fill_rect(cr, x - w / 2.0, y - h / 2.0, w, h);
    hex(cr, body);
    if across {
        fill_rect(cr, x - w * 0.26, y - h / 2.0, w * 0.52, h);
    } else {
        fill_rect(cr, x - w / 2.0, y - h * 0.26, w, h * 0.52);
    }
}

fn outline(cr: &Context, m: &Mask, r: &Rect, pad: f64) {
    hexa(cr, m.silk, 0.85);
    cr.set_line_width(0.28);
    cr.rectangle(r.x - pad, r.y - pad, r.w + 2.0 * pad, r.h + 2.0 * pad);
    let _ = cr.stroke();
}

/// Hele kretskortet, i millimeter med origo i øvre bakre hjørne.
pub fn draw_board(cr: &Context, b: &Board, green: bool, labels: &Labels) {
    let m = mask(green);
    let mut rng = Rng(0x5eed_1234);
    hex(cr, m.base);
    fill_rect(cr, 0.0, 0.0, b.w, b.h);
    cr.set_line_join(cairo::LineJoin::Round);
    cr.set_line_cap(cairo::LineCap::Round);

    // Kobberflater under masken: strømplanene ved VRM og langs kantene.
    hex(cr, m.pour);
    let s = b.socket;
    let vx = b.vrm[0].x - 2.0;
    round_rect(cr, vx, 15.0, s.x - vx - 2.5, s.y + s.h - 12.0, 3.0);
    let _ = cr.fill();
    round_rect(cr, vx, 15.0, s.x + s.w + 14.0 - vx, s.y - 18.0, 3.0);
    let _ = cr.fill();
    let c = b.chipset;
    round_rect(cr, c.x - 7.0, c.y - 7.0, c.w + 14.0, c.h + 14.0, 3.0);
    let _ = cr.fill();
    let a = b.audio;
    round_rect(cr, a.x - 1.5, a.y - 1.5, a.w + 3.0, a.h + 2.0, 2.0);
    let _ = cr.fill();
    if b.h > 200.0 {
        round_rect(cr, b.atx24.x - 12.0, b.atx24.y - 6.0, b.w - b.atx24.x + 10.0, b.atx24.h + 14.0, 3.0);
        let _ = cr.fill();
    }

    // Skillelinja rundt lyddelen: masken er åpnet i en smal stripe.
    hexa(cr, 0xd8b15a, 0.55);
    cr.set_line_width(0.45);
    cr.set_dash(&[1.2, 1.2], 0.0);
    cr.move_to(a.x + a.w + 3.0, a.y - 2.0);
    cr.line_to(a.x + a.w + 3.0, b.h - 1.5);
    let _ = cr.stroke();
    cr.set_dash(&[], 0.0);

    // ---- Kobberbaner ----
    let (sr, sb) = (s.x + s.w, s.y + s.h);
    // Minnebussen: tette grupper fra sokkelen til hvert spor, med lengdetilpasning.
    let last = b.dimm.last().map_or(sr, |d| d.x + d.w);
    let bytes = 8;
    let top = b.dimm.first().map_or(20.0, |d| d.y + 9.0);
    let bot = b.dimm.first().map_or(140.0, |d| d.y + d.h - 9.0);
    for g in 0..bytes {
        let y1 = top + (bot - top) * (g as f64 + 0.15) / bytes as f64;
        let y0 = s.y + 5.0 + (s.h - 10.0) * (g as f64 + 0.2) / bytes as f64;
        hex(cr, if g % 2 == 0 { m.trace } else { m.fine });
        cr.set_line_width(0.24);
        let x1 = b.dimm.first().map_or(sr + 10.0, |d| d.x - 1.0);
        bus(cr, (sr - 2.0, y0), (0.0, 0.62), (sr + (x1 - sr) * 0.72, y1), (0.0, 0.62), 11, 0.2);
        for i in 0..11 {
            let y = y1 + 0.62 * i as f64;
            let xs = sr + (x1 - sr) * 0.72;
            if i % 4 == 2 {
                meander(cr, xs, last, y, 0.42, 0.04, 2);
            } else {
                cr.move_to(xs, y);
                cr.line_to(last, y);
                let _ = cr.stroke();
            }
        }
    }
    // PCIe x16: seksten differensielle par rett ned fra sokkelen.
    if let Some(p) = b.x16.first() {
        cr.set_line_width(0.23);
        for i in 0..16 {
            let k = f64::from(i);
            hex(cr, if i % 2 == 0 { m.trace } else { m.fine });
            let x0 = s.x + 5.0 + k * 1.9;
            let x1 = p.x + 14.0 + k * 4.5;
            bus(cr, (x0, sb - 3.0), (0.5, 0.0), (x1, p.y - 0.4), (0.5, 0.0), 2, 0.25);
        }
    }
    // M.2: fire par fra sokkelen til det første sporet, resten fra brikkesettet.
    for (i, r) in b.m2.iter().enumerate() {
        hex(cr, m.trace);
        cr.set_line_width(0.22);
        if i == 0 {
            for k in 0..4 {
                let y = r.y + 4.0 + f64::from(k) * 3.6;
                bus(cr, (s.x + 1.0 - f64::from(k) * 1.3, sb - 1.0), (-0.45, 0.0), (r.x - 6.0 - f64::from(k), y), (0.0, 0.45), 2, 0.1);
                bus(cr, (r.x - 6.0 - f64::from(k), y), (0.0, 0.45), (r.x - 2.0, y), (0.0, 0.45), 2, 0.5);
            }
        } else {
            for k in 0..4 {
                let y = r.y + 3.4 + f64::from(k) * 4.0;
                bus(cr, (c.x + 2.0, c.y + 6.0 + f64::from(k) * 2.4 + 12.0 * i as f64), (0.0, 0.45), (r.x + r.w + 2.0, y), (0.0, 0.45), 2, 0.3);
                cr.move_to(r.x + r.w + 2.0, y);
                cr.line_to(r.x + 2.0, y);
                let _ = cr.stroke();
                cr.move_to(r.x + r.w + 2.0, y + 0.45);
                cr.line_to(r.x + 2.0, y + 0.45);
                let _ = cr.stroke();
            }
        }
    }
    // DMI mellom prosessor og brikkesett.
    hex(cr, m.trace);
    cr.set_line_width(0.24);
    if b.h > 200.0 {
        for k in 0..8 {
            bus(cr, (sr - 12.0 + f64::from(k) * 1.4, sb - 2.0), (0.5, 0.0), (c.x + 4.0 + f64::from(k) * 1.7, c.y + 1.0), (0.5, 0.0), 2, 0.62);
        }
    }
    // Brikkesett til SATA, sporene, hodene og lyden.
    for (i, r) in b.sata.iter().enumerate() {
        for k in 0..4 {
            hex(cr, if k % 2 == 0 { m.trace } else { m.fine });
            bus(cr, (c.x + c.w - 1.0, c.y + 5.0 + 9.0 * i as f64 + f64::from(k) * 1.6), (0.0, 0.45), (r.x, r.y + 3.0 + f64::from(k) * 2.9), (0.0, 0.45), 2, 0.35);
        }
    }
    for r in b.x16.iter().skip(1).chain(&b.x1) {
        hex(cr, m.fine);
        bus(cr, (c.x + 2.0, c.cy()), (0.0, 0.8), (r.x + r.w * 0.8, r.y + 1.0), (-1.1, 0.0), 10, 0.55);
    }
    for r in &b.headers {
        hex(cr, m.fine);
        cr.set_line_width(0.2);
        let n = ((r.w.max(r.h) / 2.2) as usize).min(12);
        let (bx, by) = (r.x + 1.0, if r.y > b.h / 2.0 { r.y } else { r.y + r.h });
        bus(cr, (c.cx().min(bx + 40.0), c.y + c.h * 0.8), (0.55, 0.0), (bx, by), (r.w / n.max(1) as f64, 0.0), n, 0.5);
    }
    // Fra lydbrikken til portene.
    hex(cr, m.trace);
    bus(cr, (a.x + 6.0, a.y + 4.0), (1.1, 0.0), (a.x + 4.0, b.io.y + b.io.h - 6.0), (1.1, 0.0), 8, 0.5);
    // Portene mot brikkesettet.
    hex(cr, m.fine);
    bus(cr, (b.io.x + b.io.w - 6.0, b.io.y + b.io.h - 8.0), (0.0, 0.7), (b.m2[0].x - 8.0, b.m2[0].cy() + 14.0), (-0.7, 0.0), 14, 0.3);

    // ---- Gjennomføringer ----
    for _ in 0..(b.w * b.h / 95.0) as usize {
        let (x, y) = (rng.range(3.0, b.w - 3.0), rng.range(3.0, b.h - 3.0));
        via(cr, &m, x, y, rng.range(0.28, 0.42));
    }
    let mut x = 2.0;
    while x < b.w {
        via(cr, &m, x, 1.3, 0.34);
        via(cr, &m, x, b.h - 1.3, 0.34);
        x += 3.4;
    }
    let mut y = 2.0;
    while y < b.h {
        via(cr, &m, 1.3, y, 0.34);
        via(cr, &m, b.w - 1.3, y, 0.34);
        y += 3.4;
    }
    // Termiske gjennomføringer under VRM.
    for r in &b.vrm {
        let mut y = r.y + 2.0;
        while y < r.y + r.h {
            let mut x = r.x + 2.0;
            while x < r.x + r.w {
                via(cr, &m, x, y, 0.36);
                x += 2.3;
            }
            y += 2.3;
        }
    }

    // ---- Småkomponenter ----
    let bodies = [0x2a2622, 0x8a6f4d, 0x1b1c1e, 0x9b8262];
    let busy = |x: f64, y: f64| {
        let pad = 2.2;
        let hit = |r: &Rect| x > r.x - pad && x < r.x + r.w + pad && y > r.y - pad && y < r.y + r.h + pad;
        hit(&b.socket) || hit(&b.io) || b.vrm.iter().any(hit) || b.dimm.iter().any(hit) || hit(&b.atx24) || b.eps.iter().any(hit) || b.x16.iter().any(hit) || b.x1.iter().any(hit) || hit(&b.chipset) || b.sata.iter().any(hit) || b.headers.iter().any(hit) || b.chokes.iter().any(hit) || hit(&Rect::new(b.battery.0 - 12.0, b.battery.1 - 12.0, 24.0, 24.0)) || hit(&b.bios) || b.caps.iter().chain(&b.audio_caps).any(|c| (x - c.0).hypot(y - c.1) < c.2 + pad)
    };
    // I grupper på rekke, som på et ekte kort.
    let mut made = 0;
    for _ in 0..900 {
        if made > (b.w * b.h / 620.0) as usize {
            break;
        }
        let (x, y) = (rng.range(5.0, b.w - 5.0), rng.range(5.0, b.h - 5.0));
        let n = 2 + (rng.next() * 5.0) as usize;
        let across = rng.next() > 0.5;
        let step = 1.75;
        let pos: Vec<P> = (0..n).map(|i| if across { (x + step * i as f64, y) } else { (x, y + step * i as f64) }).collect();
        if pos.iter().any(|p| busy(p.0, p.1) || p.0 > b.w - 3.0 || p.1 > b.h - 3.0) {
            continue;
        }
        let body = bodies[(rng.next() * bodies.len() as f64) as usize % bodies.len()];
        for p in &pos {
            let (w, h) = if across { (0.95, 1.8) } else { (1.8, 0.95) };
            smd(cr, p.0, p.1, w, h, body);
        }
        made += 1;
    }
    // Avkobling midt under sokkelen og langs PCIe-sporet.
    for i in 0..10 {
        for j in 0..4 {
            smd(cr, s.cx() - 9.0 + 2.0 * f64::from(i), s.cy() - 4.5 + 3.0 * f64::from(j), 1.0, 1.9, 0x8a6f4d);
        }
    }
    if let Some(p) = b.x16.first() {
        for i in 0..16 {
            smd(cr, p.x + 14.5 + 4.5 * f64::from(i), p.y - 3.0, 0.9, 1.6, 0x8a6f4d);
            smd(cr, p.x + 16.0 + 4.5 * f64::from(i), p.y - 3.0, 0.9, 1.6, 0x8a6f4d);
        }
    }

    // ---- Skruehull med tinnet ring ----
    for (x, y) in &b.holes {
        hex(cr, 0xc9ccce);
        circle(cr, *x, *y, 4.6);
        hex(cr, 0x9a9da0);
        for k in 0..12 {
            let t = f64::from(k) / 12.0 * TAU;
            circle(cr, x + t.cos() * 3.9, y + t.sin() * 3.9, 0.35);
        }
        hex(cr, 0x0a0a0b);
        circle(cr, *x, *y, 2.0);
    }

    silk(cr, b, &m, labels);
}

fn silk(cr: &Context, b: &Board, m: &Mask, labels: &Labels) {
    let s = b.socket;
    outline(cr, m, &s, 2.0);
    for r in b.vrm.iter().chain(&b.eps).chain(&b.sata).chain(std::iter::once(&b.atx24)).chain(&b.headers) {
        outline(cr, m, r, 0.8);
    }
    for r in b.x16.iter().chain(&b.x1) {
        outline(cr, m, r, 1.0);
    }
    outline(cr, m, &b.chipset, 1.4);
    outline(cr, m, &b.bios, 1.6);
    for r in &b.m2 {
        // Omrisset av modulen med skruepunktene for de vanlige lengdene.
        outline(cr, m, &Rect::new(r.x + 1.0, r.y + 0.5, r.w - 3.0, r.h - 1.0), 0.0);
        for (len, n) in [(30.0, "2230"), (42.0, "2242"), (60.0, "2260"), (80.0, "2280")] {
            if len < r.w {
                hexa(cr, m.silk, 0.7);
                ring(cr, r.x + len, r.cy(), 1.9, 0.25);
                text(cr, n, r.x + len, r.y + r.h - 3.0, 2.0, MONO, false, 0.5);
            }
        }
    }
    hexa(cr, m.silk, 0.9);
    ring(cr, b.battery.0, b.battery.1, 12.6, 0.3);
    text(cr, "+", b.battery.0 + 13.8, b.battery.1 - 9.0, 5.0, SANS, true, 0.5);
    text(cr, "BAT1", b.battery.0, b.battery.1 + 14.6, 2.4, MONO, true, 0.5);
    for (x, y, r) in b.caps.iter().chain(&b.audio_caps) {
        ring(cr, *x, *y, r + 0.55, 0.22);
    }

    // Betegnelsene.
    let lab = |t: &str, x: f64, y: f64, size: f64, align: f64| {
        hexa(cr, m.silk, 0.95);
        text(cr, t, x, y, size, MONO, true, align);
    };
    let rot = |t: &str, x: f64, y: f64, size: f64| {
        let _ = cr.save();
        cr.translate(x, y);
        cr.rotate(-PI / 2.0);
        hexa(cr, m.silk, 0.95);
        text(cr, t, 0.0, 0.0, size, MONO, true, 0.5);
        let _ = cr.restore();
    };
    let names = if b.dimm.len() == 2 { &["DIMM_A1", "DIMM_B1"][..] } else { &["DIMM_A1", "DIMM_A2", "DIMM_B1", "DIMM_B2"][..] };
    for (d, n) in b.dimm.iter().zip(names) {
        rot(n, d.cx() + 0.2, d.y + d.h + 8.0, 2.3);
    }
    for (i, r) in b.x16.iter().enumerate() {
        lab(&format!("PCIEX16_{}", i + 1), r.x + r.w + 11.0, r.cy() - 1.8, 2.7, 0.0);
    }
    for (i, r) in b.x1.iter().enumerate() {
        lab(&format!("PCIEX1_{}", i + 1), r.x + r.w + 3.0, r.cy(), 2.7, 0.0);
    }
    for (i, r) in b.m2.iter().enumerate() {
        lab(&format!("M.2_{}", i + 1), r.x + 8.0, r.y + 3.4, 3.0, 0.0);
    }
    rot("ATX_PWR", b.atx24.x - 2.6, b.atx24.cy(), 2.6);
    for (i, r) in b.eps.iter().enumerate() {
        lab(&format!("CPU_PWR{}", i + 1), r.cx(), r.y + r.h + 2.6, 2.3, 0.5);
    }
    for (i, r) in b.sata.iter().enumerate() {
        rot(&format!("SATA_{}{}", i * 2 + 1, i * 2 + 2), r.x - 2.4, r.cy(), 2.2);
    }
    lab("BIOS", b.bios.cx(), b.bios.y - 3.2, 2.2, 0.5);
    lab("AUDIO", b.audio.x + 5.0, b.audio.y + b.audio.h - 2.2, 2.6, 0.0);
    if b.h > 200.0 {
        for (r, n) in b.headers.iter().rev().zip(["CPU_FAN", "SYS_FAN", "F_USB3"]) {
            if r.h > r.w {
                rot(n, r.x - 2.2, r.cy(), 2.2);
            }
        }
        let bottom: Vec<&Rect> = b.headers.iter().filter(|r| r.y > b.h - 14.0).collect();
        for (r, n) in bottom.iter().zip(["CHA_FAN1", "F_USB1", "F_USB2", "CHA_FAN2", "F_PANEL"]) {
            lab(n, r.x, r.y - 2.6, 2.3, 0.0);
        }
    }

    // Navnet på kortet, lest fra maskinen, i det største ledige feltet.
    let (one, two) = (labels.board_vendor.trim(), labels.board.trim());
    if b.h > 200.0 {
        // Feltet mellom minnet og brikkesettet.
        let (x, y, w) = if b.h > 300.0 { (166.0, 176.5, 70.0) } else { (150.0, 176.5, 74.0) };
        // Feltet er fritt for loddeputer, så navnet står rent.
        hexa(cr, m.pour, 1.0);
        cr.rectangle(x - 2.0, y - 5.0, w + 4.0, 14.0);
        let _ = cr.fill();
        hexa(cr, m.silk, 0.95);
        if !two.is_empty() {
            let size = fit_text(two, w, 6.4, true);
            text(cr, two, x, y, size, SANS, true, 0.0);
        }
        if !one.is_empty() {
            let size = fit_text(one, w, 2.8, false);
            text(cr, one, x, y + 6.0, size, SANS, false, 0.0);
        }
    } else if !two.is_empty() {
        hexa(cr, m.silk, 0.95);
        let size = fit_text(two, 74.0, 4.6, true);
        text(cr, two, 46.0, 114.5, size, SANS, true, 0.0);
    }
}

fn board_size(b: &Board, px: f64) -> (i32, i32) {
    ((b.w * px).round().max(1.0) as i32, (b.h * px).round().max(1.0) as i32)
}

/// Klargjør teksten før tegningen deles opp i parallelle bånd.
pub(super) fn prepare_text(l: &Labels) {
    let names = [&l.board, &l.board_vendor, &l.cpu, &l.gpu, &l.chipset, &l.psu];
    let disks = l.disks.iter().flatten().flat_map(|d| [&d.model, &d.size]);
    lettering::prepare_labels(names.into_iter().chain(disks).map(String::as_str));
}

/// Hovedkortet som cairo-flate (`px` piksler per millimeter), til 2D.
pub fn board_surface(b: &Board, green: bool, labels: &Labels, px: f64) -> Option<ImageSurface> {
    prepare_text(labels);
    let (w, h) = board_size(b, px);
    let data = raster(w, h, 6, false, &|cr| {
        cr.scale(px, px);
        draw_board(cr, b, green, labels);
    })?;
    ImageSurface::create_for_data(data, Format::ARgb32, w, h, w * 4).ok()
}

// ---------------------------------------------------------------- etikettene

fn atlas(cr: &Context, cfg: &Config, l: &Labels) {
    let at = |name: &str, f: &dyn Fn(&Context, f64, f64)| {
        let [x, y, w, h] = region(name);
        let _ = cr.save();
        cr.rectangle(x, y, w, h);
        cr.clip();
        cr.translate(x, y);
        f(cr, w, h);
        let _ = cr.restore();
    };
    let bg = |cr: &Context, w: f64, h: f64, c: u32| {
        hex(cr, c);
        fill_rect(cr, 0.0, 0.0, w, h);
    };

    at("psu", &|cr, w, h| {
        bg(cr, w, h, 0x141618);
        hex(cr, 0xe8b93c);
        fill_rect(cr, 0.0, 0.0, 16.0, h);
        let name = if l.psu.trim().is_empty() { "PSU" } else { l.psu.trim() };
        hex(cr, 0xf4f5f6);
        let size = fit_text(name, w - 90.0, 92.0, true);
        text(cr, name, 54.0, 92.0, size, SANS, true, 0.0);
        hex(cr, 0xe8b93c);
        let ww = text(cr, &l.psu_w.to_string(), 52.0, 214.0, 132.0, SANS, true, 0.0);
        text(cr, "W", 52.0 + ww + 14.0, 232.0, 84.0, SANS, true, 0.0);
        // Tabellen nederst er bare linjer: appen kjenner ikke skinnene.
        hexa(cr, 0xf4f5f6, 0.35);
        cr.set_line_width(2.0);
        for i in 0..4 {
            let y = 300.0 + 20.0 * f64::from(i);
            cr.move_to(54.0, y);
            cr.line_to(w - 40.0, y);
            let _ = cr.stroke();
        }
        for i in 0..7 {
            let x = 54.0 + (w - 94.0) * f64::from(i) / 6.0;
            cr.move_to(x, 300.0);
            cr.line_to(x, 360.0);
            let _ = cr.stroke();
        }
    });

    let (gv, gm) = short_gpu(&l.gpu);
    at("gpuback", &|cr, w, h| {
        bg(cr, w, h, 0x71767d);
        // Skrå striper og navnet på kortet.
        hexa(cr, 0x2a2d31, 0.9);
        for i in 0..4 {
            let x = 6.0 + 26.0 * f64::from(i);
            cr.move_to(x + 60.0, 30.0);
            cr.line_to(x + 74.0, 30.0);
            cr.line_to(x + 14.0, h - 30.0);
            cr.line_to(x, h - 30.0);
            cr.close_path();
            let _ = cr.fill();
        }
        hex(cr, 0x1d2023);
        if !gm.is_empty() {
            let size = fit_text(&gm, w - 250.0, 150.0, true);
            text(cr, &gm, 200.0, if gv.is_empty() { h / 2.0 } else { h / 2.0 + 34.0 }, size, SANS, true, 0.0);
        }
        text(cr, &gv, 204.0, 70.0, 54.0, SANS, false, 0.0);
    });
    at("gpuside", &|cr, w, h| {
        bg(cr, w, h, 0x1d1e20);
        hex(cr, 0xe6e8ea);
        let full = format!("{gv} {gm}");
        let size = fit_text(full.trim(), w - 20.0, 84.0, true);
        text(cr, full.trim(), 6.0, h / 2.0, size, SANS, true, 0.0);
    });

    let (cv, cm) = short_cpu(&l.cpu);
    at("cpu", &|cr, w, h| {
        bg(cr, w, h, 0xc4c6c8);
        hexa(cr, 0x33363a, 0.88);
        let mut y = 92.0;
        if !cv.is_empty() {
            text(cr, &cv, w / 2.0, y, 84.0, SANS, true, 0.5);
            y += 92.0;
        }
        let (a, b) = two_lines(&cm, 12);
        for line in [a, b] {
            if !line.is_empty() {
                let size = fit_text(&line, w - 56.0, 62.0, true);
                text(cr, &line, w / 2.0, y, size, SANS, true, 0.5);
                y += 70.0;
            }
        }
        // En datamatrise uten innhold, som på ekte varmespredere.
        let mut rng = Rng(77);
        for i in 0..14 {
            for j in 0..14 {
                if i == 0 || j == 13 || rng.next() > 0.52 {
                    fill_rect(cr, w - 128.0 + f64::from(i) * 7.0, h - 128.0 + f64::from(j) * 7.0, 7.2, 7.2);
                }
            }
        }
        cr.move_to(28.0, h - 28.0);
        cr.line_to(76.0, h - 28.0);
        cr.line_to(28.0, h - 76.0);
        cr.close_path();
        let _ = cr.fill();
    });
    at("pins", &|cr, w, h| {
        bg(cr, w, h, 0x15171a);
        hex(cr, 0xd1a94e);
        let (nx, ny) = (33, 41);
        for i in 0..nx {
            for j in 0..ny {
                let (cx, cy) = ((f64::from(i) + 0.5) / f64::from(nx), (f64::from(j) + 0.5) / f64::from(ny));
                if (cx - 0.5).abs() < 0.16 && (cy - 0.5).abs() < 0.16 {
                    continue;
                }
                circle(cr, cx * w, cy * h, 3.5);
            }
        }
        hex(cr, 0x2a2d31);
        fill_rect(cr, w * 0.35, h * 0.35, w * 0.3, h * 0.3);
    });
    at("ram", &|cr, w, h| {
        bg(cr, w, h, 0x71767d);
        hex(cr, 0x1b1e21);
        text(cr, "DIMM", w / 2.0, h / 2.0 - 12.0, 84.0, SANS, true, 0.5);
        fill_rect(cr, w / 2.0 - 120.0, h - 36.0, 240.0, 6.0);
    });
    at("m2", &|cr, w, h| {
        bg(cr, w, h, 0x4a4e54);
        hex(cr, 0xd6d9dc);
        text(cr, "M.2", 20.0, h / 2.0, 78.0, SANS, true, 0.0);
        hexa(cr, 0xd6d9dc, 0.8);
        for i in 0..3 {
            fill_rect(cr, 200.0, h / 2.0 - 27.0 + 22.0 * f64::from(i), 240.0 - 60.0 * f64::from(i), 8.0);
        }
    });
    at("io", &|cr, w, h| {
        bg(cr, w, h, 0x1d1e20);
        hex(cr, 0xd9dcdf);
        let t = l.board.trim();
        if !t.is_empty() {
            let size = fit_text(t, w - 40.0, 62.0, true);
            text(cr, t, 20.0, h / 2.0, size, SANS, true, 0.0);
        }
    });
    at("chipset", &|cr, w, h| {
        bg(cr, w, h, 0x4a4e54);
        hex(cr, 0xd6d9dc);
        let t = l.chipset.trim();
        if t.is_empty() {
            // Uten kjent brikkesett: en nøytral brikke.
            cr.set_line_width(9.0);
            round_rect(cr, w * 0.28, h * 0.28, w * 0.44, h * 0.44, 14.0);
            let _ = cr.stroke();
            for i in 0..4 {
                let o = w * (0.35 + 0.1 * f64::from(i));
                for (x, y, ww, hh) in [(o - 4.0, h * 0.18, 8.0, h * 0.1), (o - 4.0, h * 0.72, 8.0, h * 0.1), (w * 0.18, o - 4.0, w * 0.1, 8.0), (w * 0.72, o - 4.0, w * 0.1, 8.0)] {
                    fill_rect(cr, x, y, ww, hh);
                }
            }
        } else {
            let size = fit_text(t, w - 40.0, 110.0, true);
            text(cr, t, w / 2.0, h / 2.0, size, SANS, true, 0.5);
        }
    });
    at("cr2032", &|cr, w, h| {
        bg(cr, w, h, 0xc9ccce);
        hexa(cr, 0x3a3d40, 0.9);
        ring(cr, w / 2.0, h / 2.0, w * 0.44, 3.0);
        text(cr, "+", w / 2.0, 64.0, 60.0, SANS, true, 0.5);
        text(cr, "CR2032", w / 2.0, h / 2.0 + 6.0, 46.0, SANS, true, 0.5);
        text(cr, "3V", w / 2.0, h / 2.0 + 54.0, 38.0, SANS, true, 0.5);
    });
    at("hub", &|cr, w, h| {
        bg(cr, w, h, 0x26292d);
        hexa(cr, 0xd6d9dc, 0.9);
        ring(cr, w / 2.0, h / 2.0, w * 0.4, 3.0);
        for k in 0..3 {
            let a = f64::from(k) / 3.0 * TAU;
            let _ = cr.save();
            cr.translate(w / 2.0, h / 2.0);
            cr.rotate(a);
            cr.move_to(6.0, 0.0);
            cr.curve_to(14.0, -30.0, 38.0, -34.0, 46.0, -12.0);
            cr.curve_to(34.0, -14.0, 18.0, -6.0, 6.0, 0.0);
            let _ = cr.fill();
            let _ = cr.restore();
        }
    });
    at("choke", &|cr, w, h| {
        bg(cr, w, h, 0x3b3d41);
        hexa(cr, 0xc9ccd0, 0.85);
        text(cr, "R15", w / 2.0, h / 2.0, 34.0, MONO, true, 0.5);
    });
    at("audio", &|cr, w, h| {
        bg(cr, w, h, 0x71767d);
        hex(cr, 0x1b1e21);
        text(cr, "HD", w / 2.0, 56.0, 56.0, SANS, true, 0.5);
        text(cr, "AUDIO", w / 2.0, 108.0, 36.0, SANS, true, 0.5);
    });
    at("bios", &|cr, w, h| {
        bg(cr, w, h, 0xf1f2ee);
        hex(cr, 0x23262a);
        text(cr, "BIOS", w / 2.0, h / 2.0, 52.0, SANS, true, 0.5);
    });
    let _ = cfg;
}

/// Skjermen på pumpen: siste målte prosessortemperatur, eller en ring uten
/// tall når ingen måling finnes.
pub fn lcd(value: Option<&str>, accent: [f32; 3]) -> Option<Image> {
    image(Tex::Lcd, 256, 256, 1, &|cr| {
        hex(cr, 0x08090a);
        fill_rect(cr, 0.0, 0.0, 256.0, 256.0);
        cr.set_source_rgba(f64::from(accent[0]), f64::from(accent[1]), f64::from(accent[2]), 0.9);
        ring(cr, 128.0, 128.0, 108.0, 5.0);
        if let Some(v) = value {
            hex(cr, 0xf4f5f6);
            let size = fit_text(v, 168.0, 74.0, true);
            text(cr, v, 128.0, 122.0, size, SANS, true, 0.5);
            hex(cr, 0xa8adb3);
            text(cr, "CPU", 128.0, 178.0, 30.0, SANS, true, 0.5);
        }
    })
}

/// Alle teksturene til et oppsett, tegnet samtidig.
pub fn all(cfg: &Config, b: &Board, l: &Labels) -> Vec<Image> {
    let a = ATLAS as i32;
    std::thread::scope(|s| {
        let marks = s.spawn(|| image(Tex::Atlas, a, a, 3, &|cr| atlas(cr, cfg, l)));
        let tags = s.spawn(|| image(Tex::Tags, a, a, 3, &|cr| super::tags::atlas(cr, l)));
        let (w, h) = board_size(b, BOARD_PX);
        let board = image(Tex::Board, w, h, 6, &|cr| {
            cr.scale(BOARD_PX, BOARD_PX);
            draw_board(cr, b, cfg.green, l);
        });
        [board, marks.join().ok().flatten(), tags.join().ok().flatten()].into_iter().flatten().collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn etiketter_med_egne_tegn_kan_tegnes_i_bakgrunnen() {
        let l = Labels { psu: "Strøm 650".into(), ..Labels::default() };
        prepare_text(&l);
        std::thread::spawn(move || {
            let (_, cr) = surface(240, 60).unwrap();
            let w = text(&cr, &l.psu, 0.0, 30.0, 20.0, SANS, true, 0.0);
            assert!(w > lettering::text_width("Strm 650", 20.0, true));
            assert_eq!(w, lettering::text_width(&l.psu, 20.0, true));
        }).join().unwrap();
    }

    #[test]
    fn etikettene_ligger_i_atlaset_uten_overlapp() {
        let names = ["psu", "gpuback", "gpuside", "cpu", "pins", "ram", "m2", "io", "chipset", "cr2032", "hub", "choke", "audio", "bios"];
        for (i, a) in names.iter().enumerate() {
            let [x, y, w, h] = region(a);
            assert!(x + w <= ATLAS && y + h <= ATLAS, "{a}");
            for b in &names[i + 1..] {
                let [p, q, r, s] = region(b);
                assert!(x + w <= p || p + r <= x || y + h <= q || q + s <= y, "{a} og {b}");
            }
        }
    }

    #[test]
    fn baandene_gir_det_samme_bildet_uten_skjoeter() {
        let b = super::super::layout::board(super::super::layout::Form::Itx);
        let draw = |cr: &Context| {
            cr.scale(2.0, 2.0);
            draw_board(cr, &b, false, &Labels { board: "Z690-I".into(), ..Labels::default() });
        };
        for flip in [false, true] {
            let whole = raster(340, 341, 1, flip, &draw).unwrap();
            assert!(whole.iter().any(|v| *v > 90));
            for n in [2, 6] {
                // Cairo runder av en kant eller to annerledes når utsnittet er
                // flyttet; det gir noen få piksler i skriften, aldri en skjøt.
                let got = raster(340, 341, n, flip, &draw).unwrap();
                let off = got.as_chunks::<4>().0.iter().zip(whole.as_chunks::<4>().0).filter(|(a, b)| a != b).count();
                assert!(off * 2000 < 340 * 341, "{n} bånd, snudd: {flip}: {off} piksler er ulike");
                let row = |y: usize| y * 340 * 4..(y + 1) * 340 * 4;
                let step = 341usize.div_ceil(n as usize);
                for y in (step..341).step_by(step).flat_map(|y| [y - 1, y]) {
                    let off = got[row(y)].iter().zip(&whole[row(y)]).filter(|(a, b)| a != b).count();
                    assert!(off < 12, "skjøt ved {y}: {off}");
                }
            }
        }
    }

    #[test]
    fn navnene_kortes_ned_uten_aa_finne_paa_noe() {
        assert_eq!(short_cpu("AMD Ryzen 7 5800X3D 8-Core Processor"), ("AMD".into(), "Ryzen 7 5800X3D".into()));
        assert_eq!(short_cpu("Intel(R) Core(TM) i7-9700K CPU @ 3.60GHz"), ("Intel".into(), "Core i7-9700K".into()));
        assert_eq!(short_cpu(""), (String::new(), String::new()));
        assert_eq!(short_gpu("NVIDIA GeForce RTX 3080"), ("GeForce".into(), "RTX 3080".into()));
        assert_eq!(short_gpu("Radeon RX 7800 XT"), (String::new(), "Radeon RX 7800 XT".into()));
        assert_eq!(two_lines("Ryzen 7 5800X3D", 12), ("Ryzen 7".into(), "5800X3D".into()));
    }

    #[test]
    fn begge_loddemaskene_tegnes_i_riktig_farge() {
        for form in [super::super::layout::Form::Atx, super::super::layout::Form::Matx, super::super::layout::Form::Itx] {
            let b = super::super::layout::board(form);
            let avg = |green: bool| {
                let mut s = board_surface(&b, green, &Labels::default(), 1.0).unwrap();
                let d = s.data().unwrap();
                let mut sum = [0u64; 3];
                for p in d.chunks_exact(4) {
                    for k in 0..3 {
                        sum[k] += u64::from(p[k]);
                    }
                }
                sum.map(|v| v as f64 / (d.len() / 4) as f64)
            };
            let (black, green) = (avg(false), avg(true));
            assert!(green[1] > green[0] * 1.3 && green[1] > green[2] * 1.3, "{form:?} grønn: {green:?}");
            assert!((black[0] - black[2]).abs() < 14.0 && black[1] < green[1], "{form:?} svart: {black:?}");
        }
    }
}
