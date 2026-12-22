//! Teksturene (port av `web/js/lys3d/textures.js`), tegnet med cairo i
//! stedet for canvas 2D: et etikettatlas for brikkene, braketten og
//! bakplaten (med åpninger i alfakanalen) og stripene for kjøleribben på
//! avstand. Kretskortets to sider tegnes i `pcbtex.rs`. Ingen bildefiler,
//! ingenting lastes ned.
//!
//! Tegnes én gang i en egen tråd ([`all`]) og lastes opp som RGBA8 med
//! mipmaps. Bildene er vendt (v opp), som `UNPACK_FLIP_Y` i demoen.

use super::layout::*;
use gtk::cairo::{self, Context, Format, ImageSurface};
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tex {
    Atlas,
    PcbFront,
    PcbBack,
    Bracket,
    Backplate,
    FinStripe,
    /// Driverkortet i viftemotoren.
    Motor,
}

pub struct Image {
    pub tex: Tex,
    pub w: i32,
    pub h: i32,
    /// RGBA, ikke forhåndsmultiplisert, nederste rad først.
    pub rgba: Vec<u8>,
    pub repeat: bool,
}

pub const MONO: &str = "Ubuntu Sans Mono";
pub const SANS: &str = "Ubuntu Sans";

pub const ATLAS: f64 = 1024.0;

fn region(name: &str) -> [f64; 4] {
    match name {
        "white" => [0.0, 0.0, 16.0, 16.0],
        "mem" => [16.0, 0.0, 280.0, 240.0],
        "die" => [300.0, 0.0, 254.0, 216.0],
        "sub" => [560.0, 0.0, 400.0, 400.0],
        "choke" => [16.0, 250.0, 200.0, 200.0],
        "ps" => [220.0, 250.0, 120.0, 100.0],
        "cap" => [220.0, 360.0, 128.0, 128.0],
        "hub" => [16.0, 500.0, 256.0, 256.0],
        "shunt" => [560.0, 410.0, 64.0, 128.0],
        "fuse" => [640.0, 410.0, 64.0, 128.0],
        "xtal" => [720.0, 410.0, 128.0, 100.0],
        "aux" => [860.0, 410.0, 96.0, 96.0],
        "mdrv" => [360.0, 410.0, 120.0, 120.0],
        // Én merking per krets, i samme rekkefølge som ICS.
        "ic0" => [16.0, 780.0, 128.0, 128.0],
        "ic1" => [150.0, 780.0, 128.0, 103.0],
        "ic2" => [284.0, 780.0, 128.0, 128.0],
        "ic3" => [418.0, 780.0, 128.0, 128.0],
        "ic4" => [552.0, 780.0, 128.0, 128.0],
        "ic5" => [686.0, 780.0, 128.0, 128.0],
        "ic6" => [820.0, 780.0, 128.0, 128.0],
        _ => [960.0, 960.0, 64.0, 64.0],
    }
}

/// Uv-rektangelet for en region i atlaset (v opp).
pub fn atlas_uv(name: &str, inset: f64) -> [f32; 4] {
    let [x, y, w, h] = region(name);
    [((x + inset) / ATLAS) as f32, (1.0 - (y + h - inset) / ATLAS) as f32, ((x + w - inset) / ATLAS) as f32, (1.0 - (y + inset) / ATLAS) as f32]
}

/// Et punkt i regionens kant (sidene på brikken får samme farge).
pub fn atlas_point(name: &str) -> [f32; 2] {
    let [x, y, _, _] = region(name);
    [((x + 3.0) / ATLAS) as f32, (1.0 - (y + 3.0) / ATLAS) as f32]
}

pub fn bracket_uv(y: f64, z: f64) -> [f32; 2] {
    [((z - BRACKET.z0) / (BRACKET.z1 - BRACKET.z0)) as f32, ((y - BRACKET.y0) / (BRACKET.y1 - BRACKET.y0)) as f32]
}

pub fn backplate_uv(x: f64, y: f64) -> [f32; 2] {
    let b = &BACKPLATE;
    [(1.0 - (x - b.x0) / (b.x1 - b.x0)) as f32, ((y - b.y0) / (b.y1 - b.y0)) as f32]
}

// ---------------------------------------------------------------- hjelpere

fn hex(cr: &Context, h: &str) {
    let n = u32::from_str_radix(h.trim_start_matches('#'), 16).unwrap_or(0);
    cr.set_source_rgb(((n >> 16) & 255) as f64 / 255.0, ((n >> 8) & 255) as f64 / 255.0, (n & 255) as f64 / 255.0);
}

fn rgba(cr: &Context, r: f64, g: f64, b: f64, a: f64) {
    cr.set_source_rgba(r / 255.0, g / 255.0, b / 255.0, a);
}

fn fill_rect(cr: &Context, x: f64, y: f64, w: f64, h: f64) {
    cr.rectangle(x, y, w, h);
    let _ = cr.fill();
}

pub fn circle(cr: &Context, x: f64, y: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(x, y, r, 0.0, TAU);
    let _ = cr.fill();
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

/// Ett tegn som omriss i størrelse 1, med tegnbredde og høyden av blekket.
struct Glyph {
    path: Vec<cairo::PathSegment>,
    advance: f64,
    top: f64,
    bottom: f64,
}

type Glyphs = std::collections::HashMap<(bool, bool, char), Glyph>;

/// Tegnene som omriss. Skriftene i cairo tåler ikke å brukes i en arbeidertråd
/// mens vinduet tegner tekst (FreeType-flaten kan bli lukket underveis, og da
/// krasjer appen). Teksturene bruker derfor bare disse omrissene.
static GLYPHS: std::sync::OnceLock<std::sync::RwLock<Glyphs>> = std::sync::OnceLock::new();

fn glyphs() -> &'static std::sync::RwLock<Glyphs> {
    GLYPHS.get_or_init(|| {
        let chars: Vec<_> = (' '..='~').chain("·µΩ°−–…".chars()).collect();
        std::sync::RwLock::new(outlines(&chars))
    })
}

/// Lager omrissene. Må kalles i hovedtråden før en arbeidertråd tegner tekst.
pub fn prepare_text() {
    glyphs();
}

/// Modellnavn og brukerens egne etiketter kan inneholde flere tegn.
/// Bare hovedtråden lager nye omriss, uten å holde skrivelåsen mens den tegner.
pub fn prepare_labels<'a>(labels: impl Iterator<Item = &'a str>) {
    let cache = glyphs();
    let mut missing: Vec<_> = {
        let all = cache.read().unwrap();
        labels.flat_map(str::chars)
            .filter(|c| !c.is_ascii() && !all.contains_key(&(false, false, *c)))
            .collect()
    };
    if !missing.is_empty() {
        missing.sort_unstable();
        missing.dedup();
        let extra = outlines(&missing);
        cache.write().unwrap().extend(extra);
    }
}

fn outlines(chars: &[char]) -> Glyphs {
    const EM: f64 = 200.0;
    let mut out = Glyphs::new();
    let Ok(s) = ImageSurface::create(Format::A8, 1, 1) else { return out };
    let Ok(cr) = Context::new(&s) else { return out };
    if let Ok(mut o) = cairo::FontOptions::new() {
        o.set_hint_style(cairo::HintStyle::None);
        o.set_hint_metrics(cairo::HintMetrics::Off);
        cr.set_font_options(&o);
    }
    cr.set_font_size(EM);
    for (family, mono) in [(MONO, true), (SANS, false)] {
        for bold in [false, true] {
            cr.select_font_face(family, cairo::FontSlant::Normal, if bold { cairo::FontWeight::Bold } else { cairo::FontWeight::Normal });
            for &c in chars {
                let t = c.to_string();
                let Ok(e) = cr.text_extents(&t) else { continue };
                cr.new_path();
                cr.move_to(0.0, 0.0);
                cr.text_path(&t);
                let unit = |(x, y): (f64, f64)| (x / EM, y / EM);
                let path = cr.copy_path().map(|p| {
                    p.iter()
                        .map(|s| match s {
                            cairo::PathSegment::MoveTo(a) => cairo::PathSegment::MoveTo(unit(a)),
                            cairo::PathSegment::LineTo(a) => cairo::PathSegment::LineTo(unit(a)),
                            cairo::PathSegment::CurveTo(a, b, c) => cairo::PathSegment::CurveTo(unit(a), unit(b), unit(c)),
                            cairo::PathSegment::ClosePath => cairo::PathSegment::ClosePath,
                        })
                        .collect()
                });
                out.insert((mono, bold, c), Glyph { path: path.unwrap_or_default(), advance: e.x_advance() / EM, top: e.y_bearing() / EM, bottom: (e.y_bearing() + e.height()) / EM });
            }
        }
    }
    out
}

pub fn text_width(s: &str, size: f64, bold: bool) -> f64 {
    let all = glyphs().read().unwrap();
    s.chars().filter_map(|c| all.get(&(false, bold, c))).map(|g| g.advance).sum::<f64>() * size
}

/// Tekst med canvas' `textBaseline = 'middle'` og `textAlign`.
#[allow(clippy::too_many_arguments)]
pub fn text_at(cr: &Context, s: &str, x: f64, y: f64, size: f64, family: &str, bold: bool, align: f64) -> f64 {
    let all = glyphs().read().unwrap();
    let glyphs: Vec<&Glyph> = s.chars().filter_map(|c| all.get(&(family == MONO, bold, c))).collect();
    let w: f64 = glyphs.iter().map(|g| g.advance).sum();
    let ink = |g: &&&Glyph| g.bottom > g.top;
    let top = glyphs.iter().filter(ink).map(|g| g.top).fold(0.0, f64::min);
    let bottom = glyphs.iter().filter(ink).map(|g| g.bottom).fold(f64::NEG_INFINITY, f64::max);
    let mid = if bottom.is_finite() { (top + bottom) / 2.0 } else { 0.0 };
    let mut at = x - w * size * align;
    let base = y - mid * size;
    cr.new_path();
    for g in glyphs {
        let p = |(px, py): (f64, f64)| (at + px * size, base + py * size);
        for s in &g.path {
            match *s {
                cairo::PathSegment::MoveTo(a) => {
                    let a = p(a);
                    cr.move_to(a.0, a.1);
                }
                cairo::PathSegment::LineTo(a) => {
                    let a = p(a);
                    cr.line_to(a.0, a.1);
                }
                cairo::PathSegment::CurveTo(a, b, c) => {
                    let (a, b, c) = (p(a), p(b), p(c));
                    cr.curve_to(a.0, a.1, b.0, b.1, c.0, c.1);
                }
                cairo::PathSegment::ClosePath => cr.close_path(),
            }
        }
        at += g.advance * size;
    }
    let _ = cr.fill();
    w * size
}

fn surface(w: i32, h: i32) -> (ImageSurface, Context) {
    let s = ImageSurface::create(Format::ARgb32, w, h).expect("cairo-flate");
    let cr = Context::new(&s).expect("cairo");
    (s, cr)
}

/// Fra cairos ARGB32 (forhåndsmultiplisert, BGRA i minnet) til RGBA, vendt.
fn finish(tex: Tex, s: ImageSurface, cr: Context, repeat: bool) -> Image {
    drop(cr);
    s.flush();
    let (w, h) = (s.width(), s.height());
    let stride = s.stride() as usize;
    let mut out = vec![0u8; (w * h * 4) as usize];
    let data = s.take_data().expect("bildedata");
    for y in 0..h as usize {
        let src = &data[y * stride..y * stride + w as usize * 4];
        let dy = h as usize - 1 - y;
        let dst = &mut out[dy * w as usize * 4..(dy + 1) * w as usize * 4];
        for (d, p) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
            let a = p[3] as u32;
            if a == 0 {
                d.copy_from_slice(&[0, 0, 0, 0]);
            } else {
                d[0] = ((p[2] as u32 * 255 + a / 2) / a).min(255) as u8;
                d[1] = ((p[1] as u32 * 255 + a / 2) / a).min(255) as u8;
                d[2] = ((p[0] as u32 * 255 + a / 2) / a).min(255) as u8;
                d[3] = a as u8;
            }
        }
    }
    Image { tex, w, h, rgba: out, repeat }
}

// ---------------------------------------------------------------- atlaset

fn make_atlas() -> Image {
    let n = ATLAS as i32;
    let (s, g) = surface(n, n);
    hex(&g, "#808080");
    fill_rect(&g, 0.0, 0.0, ATLAS, ATLAS);
    let mut r = Rng::new(7);
    let reg = |g: &Context, name: &str, fill: &str| -> [f64; 4] {
        let q = region(name);
        hex(g, fill);
        fill_rect(g, q[0], q[1], q[2], q[3]);
        q
    };
    reg(&g, "white", "#ffffff");
    reg(&g, "plain", "#ffffff");
    // GDDR6: matt svart med lasermerking og pinne 1-prikk.
    {
        let [x, y, w, h] = reg(&g, "mem", "#16171a");
        for _ in 0..900 {
            let a = 0.012 + r.next() * 0.02;
            rgba(&g, 255.0, 255.0, 255.0, a);
            fill_rect(&g, x + r.next() * w, y + r.next() * h, 2.0, 2.0);
        }
        hex(&g, "#26282c");
        circle(&g, x + 26.0, y + 26.0, 9.0);
        hex(&g, "#80848b");
        text_at(&g, "GDDR6 8Gb", x + 52.0, y + 74.0, 30.0, MONO, true, 0.0);
        text_at(&g, "14G  X2A41", x + 52.0, y + 118.0, 24.0, MONO, false, 0.0);
        text_at(&g, "BGA180 · 2042", x + 52.0, y + 156.0, 24.0, MONO, false, 0.0);
        hex(&g, "#6a6e75");
        text_at(&g, "8 Gb · 1.35 V", x + 52.0, y + 194.0, 20.0, MONO, false, 0.0);
    }
    // GPU-brikken: mørk, med svak struktur og kant.
    {
        let [x, y, w, h] = reg(&g, "die", "#34374c");
        let gr = cairo::LinearGradient::new(x, y, x + w, y + h);
        gr.add_color_stop_rgba(0.0, 0.44, 0.46, 0.66, 0.46);
        gr.add_color_stop_rgba(0.28, 0.53, 0.67, 0.78, 0.34);
        gr.add_color_stop_rgba(0.5, 0.0, 0.0, 0.0, 0.0);
        gr.add_color_stop_rgba(1.0, 0.38, 0.23, 0.47, 0.42);
        let _ = g.set_source(&gr);
        fill_rect(&g, x, y, w, h);
        rgba(&g, 160.0, 160.0, 190.0, 0.10);
        g.set_line_width(1.0);
        for i in 1..6 {
            let i = i as f64;
            g.rectangle(x + w * i / 12.0, y + h * i / 12.0, w - w * i / 6.0, h - h * i / 6.0);
            let _ = g.stroke();
        }
        rgba(&g, 200.0, 200.0, 220.0, 0.25);
        g.set_line_width(3.0);
        g.rectangle(x + 2.0, y + 2.0, w - 4.0, h - 4.0);
        let _ = g.stroke();
    }
    // Substratet: mørk grønnbrun, gylne merker og små kondensatorer.
    {
        let [x, y, w, h] = reg(&g, "sub", "#243f32");
        for _ in 0..1600 {
            let light = r.next() < 0.5;
            let a = 0.03 + r.next() * 0.05;
            if light {
                rgba(&g, 200.0, 190.0, 140.0, a);
            } else {
                rgba(&g, 0.0, 0.0, 0.0, a);
            }
            fill_rect(&g, x + r.next() * w, y + r.next() * h, 2.0, 2.0);
        }
        hex(&g, "#c9a24e");
        g.move_to(x + 14.0, y + 14.0);
        g.line_to(x + 44.0, y + 14.0);
        g.line_to(x + 14.0, y + 44.0);
        g.close_path();
        let _ = g.fill();
        for (cx, cy, vertical) in package_caps() {
            let px = x + w * (0.5 + (cx - GPU.cx) / GPU.sub);
            let py = y + h * (0.5 - (cy - GPU.cy) / GPU.sub);
            let (dw, dh) = if vertical { (4.0, 7.0) } else { (7.0, 4.0) };
            fill_rect(&g, px - dw, py - dh, 2.0 * dw, 2.0 * dh);
        }
        rgba(&g, 210.0, 205.0, 170.0, 0.55);
        text_at(&g, "GPU-545", x + 26.0, y + h - 30.0, 22.0, MONO, true, 0.0);
        text_at(&g, "A1  2042", x + w - 120.0, y + h - 30.0, 18.0, MONO, false, 0.0);
    }
    // Spole: grå metallkompositt med merking.
    {
        let [x, y, w, h] = reg(&g, "choke", "#3d4045");
        for _ in 0..1400 {
            let light = r.next() < 0.5;
            let a = 0.03 + r.next() * 0.05;
            if light {
                rgba(&g, 255.0, 255.0, 255.0, a);
            } else {
                rgba(&g, 0.0, 0.0, 0.0, a);
            }
            fill_rect(&g, x + r.next() * w, y + r.next() * h, 2.0, 2.0);
        }
        rgba(&g, 0.0, 0.0, 0.0, 0.35);
        g.set_line_width(4.0);
        g.rectangle(x + 6.0, y + 6.0, w - 12.0, h - 12.0);
        let _ = g.stroke();
        hex(&g, "#a7abb1");
        text_at(&g, "R22", x + w / 2.0, y + h / 2.0 - 6.0, 52.0, MONO, true, 0.5);
        hex(&g, "#8a8e94");
        text_at(&g, "2042", x + w / 2.0, y + h / 2.0 + 40.0, 22.0, MONO, false, 0.5);
    }
    // Effekttrinn (MOSFET).
    {
        let [x, y, w, h] = reg(&g, "ps", "#1a1b1e");
        hex(&g, "#6d7178");
        text_at(&g, "PS50", x + w / 2.0, y + h / 2.0 - 10.0, 22.0, MONO, true, 0.5);
        text_at(&g, "A21", x + w / 2.0, y + h / 2.0 + 16.0, 16.0, MONO, false, 0.5);
        hex(&g, "#2a2c30");
        circle(&g, x + 14.0, y + 14.0, 6.0);
    }
    // Polymerkondensator sett ovenfra.
    {
        let [x, y, w, h] = reg(&g, "cap", "#b9bdc2");
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let rg = cairo::RadialGradient::new(cx - 14.0, cy - 14.0, 4.0, cx, cy, w / 2.0);
        rg.add_color_stop_rgb(0.0, 0xd9 as f64 / 255.0, 0xdc as f64 / 255.0, 0xdf as f64 / 255.0);
        rg.add_color_stop_rgb(1.0, 0xa3 as f64 / 255.0, 0xa8 as f64 / 255.0, 0xae as f64 / 255.0);
        let _ = g.set_source(&rg);
        fill_rect(&g, x, y, w, h);
        rgba(&g, 40.0, 44.0, 50.0, 0.55);
        g.set_line_width(5.0);
        g.move_to(cx - w * 0.3, cy);
        g.line_to(cx + w * 0.3, cy);
        g.move_to(cx, cy - h * 0.3);
        g.line_to(cx, cy + h * 0.3);
        let _ = g.stroke();
        hex(&g, "#2b2f36");
        g.set_line_width(14.0);
        g.new_sub_path();
        g.arc(cx, cy, w / 2.0 - 8.0, PI * 0.75, PI * 1.25);
        let _ = g.stroke();
    }
    // Navet på viften.
    {
        let [x, y, w, h] = reg(&g, "hub", "#1f2226");
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let finish = cairo::LinearGradient::new(x, y, x + w, y + h);
        finish.add_color_stop_rgb(0.0, 0.29, 0.32, 0.35);
        finish.add_color_stop_rgb(0.65, 0.09, 0.10, 0.12);
        finish.add_color_stop_rgb(1.0, 0.22, 0.24, 0.26);
        let _ = g.set_source(&finish);
        circle(&g, cx, cy, w * 0.46);
        hex(&g, "#636b77");
        g.set_line_width(5.0);
        g.new_sub_path();
        g.arc(cx, cy, w * 0.42, 0.0, TAU);
        let _ = g.stroke();
        hex(&g, "#2c3036");
        g.set_line_width(2.0);
        g.new_sub_path();
        g.arc(cx, cy, w * 0.2, 0.0, TAU);
        let _ = g.stroke();
        hex(&g, "#a1aab3");
        g.set_line_width(8.0);
        g.set_line_join(cairo::LineJoin::Round);
        g.move_to(cx, cy - 41.0);
        g.line_to(cx + 36.0, cy + 30.0);
        g.line_to(cx - 36.0, cy + 30.0);
        g.close_path();
        let _ = g.stroke();
    }
    // Kretsene: egen merking per brikke.
    let chip = |g: &Context, name: &str, lines: [&str; 2]| {
        let [x, y, w, h] = reg(g, name, "#17181b");
        hex(g, "#2c2e33");
        circle(g, x + 15.0, y + 15.0, 6.0);
        hex(g, "#858a92");
        text_at(g, lines[0], x + w / 2.0, y + h / 2.0 - 9.0, 25.0, MONO, true, 0.5);
        text_at(g, lines[1], x + w / 2.0, y + h / 2.0 + 19.0, 17.0, MONO, false, 0.5);
    };
    for (i, lines) in [["PWM-8", "2042A"], ["SPI 8M", "BIOS"], ["PWM-2", "2041"], ["LED", "RGB3"], ["DC/DC", "3V3"], ["MON-3", "I2C"], ["PD", "USB-C"]].into_iter().enumerate() {
        chip(&g, &format!("ic{i}"), lines);
    }
    chip(&g, "mdrv", ["3-PH", "DRV"]);
    // Målemotstand, sikring, krystall og den lille spolen.
    {
        let [x, y, w, h] = reg(&g, "shunt", "#26272a");
        hex(&g, "#c4c7cb");
        let _ = g.save();
        g.translate(x + w / 2.0, y + h / 2.0);
        g.rotate(-PI / 2.0);
        text_at(&g, "R005", 0.0, 0.0, 36.0, MONO, true, 0.5);
        let _ = g.restore();
        let [x, y, w, h] = reg(&g, "fuse", "#d8d5c9");
        hex(&g, "#4b4a45");
        let _ = g.save();
        g.translate(x + w / 2.0, y + h / 2.0);
        g.rotate(-PI / 2.0);
        text_at(&g, "15A", 0.0, 0.0, 36.0, MONO, true, 0.5);
        let _ = g.restore();
        let [x, y, w, h] = reg(&g, "xtal", "#c9ccd0");
        hex(&g, "#4e5258");
        text_at(&g, "27.00", x + w / 2.0, y + h / 2.0, 34.0, MONO, true, 0.5);
        let [x, y, w, h] = reg(&g, "aux", "#35373c");
        hex(&g, "#9da2a9");
        text_at(&g, "2R0", x + w / 2.0, y + h / 2.0, 34.0, MONO, true, 0.5);
    }
    finish(Tex::Atlas, s, g, false)
}

// ---------------------------------------------------------------- braketten og bakplaten

fn cut(g: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let _ = g.save();
    g.set_operator(cairo::Operator::DestOut);
    g.set_source_rgba(0.0, 0.0, 0.0, 1.0);
    round_rect(g, x, y, w, h, r);
    let _ = g.fill();
    let _ = g.restore();
}

fn make_bracket() -> Image {
    let (w, h) = (512.0, 1024.0);
    let (s, g) = surface(w as i32, h as i32);
    let sx = w / (BRACKET.z1 - BRACKET.z0);
    let sy = h / (BRACKET.y1 - BRACKET.y0);
    hex(&g, "#ffffff");
    fill_rect(&g, 0.0, 0.0, w, h);
    let mut r = Rng::new(99);
    for _ in 0..3000 {
        let a = 0.02 + r.next() * 0.04;
        rgba(&g, 0.0, 0.0, 0.0, a);
        let (x, y, l) = (r.next() * w, r.next() * h, 6.0 + r.next() * 30.0);
        fill_rect(&g, x, y, 1.0, l);
    }
    g.set_matrix(cairo::Matrix::new(sx, 0.0, 0.0, -sy, -BRACKET.z0 * sx, BRACKET.y1 * sy));
    for p in &PORTS {
        cut(&g, p.z0 - 0.7, p.y0 - 0.7, p.z1 - p.z0 + 1.4, p.y1 - p.y0 + 1.4, p.r + 0.6);
    }
    for j in 0..15 {
        for i in 0..3 {
            let z0 = 11.0 + i as f64 * 7.6;
            let y0 = 6.0 + j as f64 * 6.6;
            cut(&g, z0, y0, 6.0, 4.0, 1.4);
        }
    }
    finish(Tex::Bracket, s, g, false)
}

fn make_backplate() -> Image {
    let (w, h) = (2048.0, 1024.0);
    let (s, g) = surface(w as i32, h as i32);
    let b = &BACKPLATE;
    let sx = w / (b.x1 - b.x0);
    let sy = h / (b.y1 - b.y0);
    hex(&g, "#ffffff");
    fill_rect(&g, 0.0, 0.0, w, h);
    let mut r = Rng::new(55);
    for _ in 0..9000 {
        let v = if r.next() < 0.5 { 0.0 } else { 255.0 };
        let a = 0.04 + r.next() * 0.08;
        rgba(&g, v, v, v, a);
        let (x, y, l) = (r.next() * w, r.next() * h, 20.0 + r.next() * 120.0);
        fill_rect(&g, x, y, l, 1.0);
    }
    g.set_matrix(cairo::Matrix::new(-sx, 0.0, 0.0, -sy, b.x1 * sx, b.y1 * sy));
    rgba(&g, 0.0, 0.0, 0.0, 0.38);
    g.set_line_width(0.6);
    for path in [&[(170.0, 8.0), (250.0, 8.0), (262.0, 20.0), (262.0, 92.0), (250.0, 104.0), (170.0, 104.0)][..], &[(150.0, 14.0), (150.0, 98.0)][..], &[(40.0, 104.0), (14.0, 104.0), (6.0, 96.0), (6.0, 16.0), (14.0, 8.0), (40.0, 8.0)][..]] {
        for (i, (x, y)) in path.iter().enumerate() {
            if i == 0 {
                g.move_to(*x, *y);
            } else {
                g.line_to(*x, *y);
            }
        }
    }
    let _ = g.stroke();
    rgba(&g, 255.0, 255.0, 255.0, 0.10);
    g.set_line_width(0.3);
    g.move_to(170.0, 8.6);
    g.line_to(250.0, 8.6);
    g.move_to(150.6, 14.0);
    g.line_to(150.6, 98.0);
    let _ = g.stroke();
    let wd = &b.win;
    rgba(&g, 0.0, 0.0, 0.0, 0.5);
    g.set_line_width(1.6);
    round_rect(&g, wd.x0, wd.y0, wd.x1 - wd.x0, wd.y1 - wd.y0, 4.0);
    let _ = g.stroke();
    cut(&g, wd.x0, wd.y0, wd.x1 - wd.x0, wd.y1 - wd.y0, 4.0);
    for i in 0..9 {
        let x = 176.0 + i as f64 * 8.6;
        rgba(&g, 0.0, 0.0, 0.0, 0.45);
        g.set_line_width(1.2);
        round_rect(&g, x, 30.0, 3.2, 52.0, 1.6);
        let _ = g.stroke();
        cut(&g, x, 30.0, 3.2, 52.0, 1.6);
    }
    finish(Tex::Backplate, s, g, false)
}

/// Kjøleribben på avstand: én periode (lamell + mellomrom), gjentatt.
fn make_fin_stripe(fill: f64) -> Image {
    let (s, g) = surface(64, 8);
    hex(&g, "#161b20");
    fill_rect(&g, 0.0, 0.0, 64.0, 8.0);
    let w = (64.0 * fill).round().max(2.0);
    hex(&g, "#bbc4cc");
    fill_rect(&g, 0.0, 0.0, w, 8.0);
    hex(&g, "#edf1f5");
    fill_rect(&g, w, 0.0, 2.0, 8.0);
    finish(Tex::FinStripe, s, g, true)
}

/// Alle teksturene (kjøres i en egen tråd).
pub fn all() -> Vec<Image> {
    vec![make_atlas(), super::pcbtex::image(false), super::pcbtex::image(true), make_bracket(), make_backplate(), make_fin_stripe(FINS.t / FINS.pitch)]
}

/// Teksturene til viftemotoren.
pub fn motor() -> Vec<Image> {
    vec![make_atlas(), super::pcbtex::motor_image()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omrissene_dekker_tegnene_og_har_fast_bredde_i_mono() {
        let g = glyphs().read().unwrap();
        let w = g[&(true, true, 'M')].advance;
        for c in "GDDR6·µ0".chars() {
            let glyph = &g[&(true, true, c)];
            assert!((glyph.advance - w).abs() < 1e-3, "{c}");
            assert!(glyph.path.len() > 3 && glyph.bottom > glyph.top, "{c}");
        }
        assert!(g[&(true, true, ' ')].path.len() < 3);
    }

    #[test]
    fn atlaset_er_vendt_med_v_opp() {
        let a = make_atlas();
        assert_eq!((a.w, a.h), (1024, 1024));
        // Regionen «white» står øverst til venstre i tegningen (v nær 1).
        // Etter vendingen er det de siste radene i dataene, som i WebGL med UNPACK_FLIP_Y.
        let uv = atlas_uv("white", 2.0);
        let x = (uv[0] * 1024.0) as usize + 1;
        let y = (uv[1] * 1024.0) as usize + 1;
        let i = (y * 1024 + x) * 4;
        assert_eq!(&a.rgba[i..i + 4], &[255, 255, 255, 255]);
        let p = atlas_point("mem");
        let j = ((p[1] * 1024.0) as usize * 1024 + (p[0] * 1024.0) as usize) * 4;
        // Matt svart (#16171a), med litt struktur.
        let px = &a.rgba[j..j + 4];
        assert!(px.iter().zip([0x16u8, 0x17, 0x1a, 255]).all(|(a, b)| a.abs_diff(b) <= 4), "minnebrikkens kant: {px:?}");
    }

    #[test]
    fn braketten_har_hull() {
        let b = make_bracket();
        assert!(b.rgba.chunks_exact(4).any(|p| p[3] == 0));
        assert!(b.rgba.chunks_exact(4).any(|p| p[3] == 255));
    }
}
