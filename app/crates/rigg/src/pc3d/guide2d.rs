//! Byggeveiledningen i 2D: de samme trinnene som i 3D, tegnet på snittet av
//! kabinettet. Deler som går i planet, glir inn. Deler som går rett mot
//! hovedkortet, kommer mot deg: de er litt større til de er på plass.

use super::flat::{Item, Kind, hull};
use super::guide::{self, Id, Play};
use super::layout::{Case, Layer, Rect};
use super::{Comp, Config};
use gtk::cairo::Context;
use std::f64::consts::PI;

/// Hvor mye større en del er mens den er nærmest deg.
const NEAR: f64 = 0.28;

fn scaled(r: Rect, mid: (f64, f64), k: f64) -> Rect {
    Rect::new(mid.0 + (r.x - mid.0) * k, mid.1 + (r.y - mid.1) * k, r.w * k, r.h * k)
}

/// Flaten slik den står i trinnet, og hvor langt den er tonet inn. `None` når
/// den kommer senere.
pub fn at(it: &Item, p: &Play, cfg: &Config, c: &Case) -> Option<(Rect, f64)> {
    let comp = it.target.comp;
    let v = p.shift(comp, it.layer, cfg)?;
    if p.id == Id::Mount && p.takes(comp, it.layer, cfg) {
        let b = &c.board;
        let mid = (c.bx + b.w / 2.0, -c.by + b.h / 2.0);
        return Some((scaled(it.r, mid, 1.0 + NEAR * v[2] / guide::PARK), 1.0));
    }
    if guide::id_of(comp, it.layer, cfg) != p.id {
        return Some((it.r, 1.0));
    }
    let far = guide::from(it.layer, cfg)[2];
    // På benken står alt like langt ute, så bare veien i trinnet teller.
    let z = v[2] - if p.id.bench() { guide::PARK } else { 0.0 };
    let k = if far > 0.0 { 1.0 + NEAR * z / far } else if far < 0.0 { 1.0 - 0.06 * z / far } else { 1.0 };
    let r = Rect::new(it.r.x + v[0], it.r.y - v[1], it.r.w, it.r.h);
    Some((scaled(r, (r.cx(), r.cy()), k), p.seen))
}

/// Flaten hører til trinnet som vises. Bakplaten synes ikke forfra, så da er
/// det kabinettet som markeres.
pub fn now(it: &Item, p: &Play, cfg: &Config) -> bool {
    p.takes(it.target.comp, it.layer, cfg) || (p.id == Id::Back && it.target.comp == Comp::Case)
}

/// Hele veien delene går, og pilen utenfor dem, til utsnittet.
pub fn reach(items: &[Item], p: &Play, cfg: &Config, c: &Case) -> Rect {
    let mut all: Vec<Rect> = Vec::new();
    for t in [0.0, 1.0] {
        let q = Play { t, ..*p };
        all.extend(items.iter().filter_map(|i| at(i, &q, cfg, c)).map(|r| r.0));
    }
    for (home, out) in guide::groups(p.id, cfg).iter().filter_map(|g| ends(items, g, p, cfg, c)) {
        let way = (out.cx() - home.cx(), out.cy() - home.cy());
        let dist = way.0.hypot(way.1);
        if dist > SLIDE {
            let far = GAP + arrow_len(dist);
            all.push(Rect::new(out.x + way.0 / dist * far, out.y + way.1 / dist * far, out.w, out.h));
        }
    }
    hull(all.into_iter())
}

/// Delene i en gruppe: på plass og lengst ute.
fn ends(items: &[Item], g: &[Layer], p: &Play, cfg: &Config, c: &Case) -> Option<(Rect, Rect)> {
    let rect = |t: f64| hull(items.iter().filter(|i| cued(i, g, p)).filter_map(|i| at(i, &Play { t, ..*p }, cfg, c)).map(|r| r.0));
    items.iter().any(|i| cued(i, g, p)).then(|| (rect(1.0), rect(0.0)))
}

/// Flaten er med i gruppen pilen gjelder.
fn cued(i: &Item, g: &[Layer], p: &Play) -> bool {
    if p.id == Id::Mount { matches!(i.kind, Kind::Board) } else { g.contains(&i.layer) && !matches!(i.target.comp, Comp::Cables | Comp::Hoses) }
}

/// Går en del lenger enn dette i planet, glir den inn. Ellers går den mot
/// hovedkortet.
const SLIDE: f64 = 60.0;
/// Mellomrommet mellom delen og pilen.
const GAP: f64 = 7.0;
fn arrow_len(dist: f64) -> f64 {
    (dist * 0.34).clamp(20.0, 46.0)
}

/// Pilene og de stiplede linjene. `u` er én piksel i millimeter.
pub fn cues(cr: &Context, items: &[Item], p: &Play, cfg: &Config, c: &Case, accent: [f64; 3], u: f64) {
    let _ = cr.save();
    cr.set_source_rgba(accent[0], accent[1], accent[2], 0.95 * p.hint());
    for g in guide::groups(p.id, cfg) {
        let Some((home, out)) = ends(items, &g, p, cfg, c) else { continue };
        let here = hull(items.iter().filter(|i| cued(i, &g, p)).filter_map(|i| at(i, p, cfg, c)).map(|r| r.0));
        let way = (out.cx() - home.cx(), out.cy() - home.cy());
        let dist = way.0.hypot(way.1);
        if dist > SLIDE {
            slide(cr, &home, &out, &here, (way.0 / dist, way.1 / dist), dist, p.apart, u);
        } else {
            press(cr, &home, p.apart, u);
        }
    }
    let _ = cr.restore();
}

/// Delen glir i planet: to stiplede linjer langs veien og en pil ved delen.
#[allow(clippy::too_many_arguments)]
fn slide(cr: &Context, home: &Rect, out: &Rect, here: &Rect, d: (f64, f64), dist: f64, apart: bool, u: f64) {
    cr.set_line_width(1.6 * u);
    cr.set_dash(&[6.0 * u, 4.0 * u], 0.0);
    let flat = d.0.abs() > d.1.abs();
    for far in [false, true] {
        let edge = |r: &Rect| if flat { (if d.0 > 0.0 { r.x } else { r.x + r.w }, if far { r.y + r.h } else { r.y }) } else { (if far { r.x + r.w } else { r.x }, if d.1 > 0.0 { r.y } else { r.y + r.h }) };
        let (a, b) = (edge(home), edge(out));
        cr.move_to(a.0, a.1);
        cr.line_to(b.0, b.1);
        let _ = cr.stroke();
    }
    cr.set_dash(&[], 0.0);
    // Pilen står utenfor delen og følger den.
    let half = if flat { here.w } else { here.h } / 2.0;
    let len = arrow_len(dist);
    let near = (here.cx() + d.0 * (half + GAP), here.cy() + d.1 * (half + GAP));
    let away = (near.0 + d.0 * len, near.1 + d.1 * len);
    let (tip, tail) = if apart { (away, near) } else { (near, away) };
    block_arrow(cr, tail, tip, 0.2 * len);
}

/// Delen går rett mot hovedkortet: en pil fra hvert hjørne mot plassen.
fn press(cr: &Context, home: &Rect, apart: bool, u: f64) {
    let len = (home.w.min(home.h) * 0.3).clamp(9.0, 26.0);
    cr.set_line_width(1.8 * u);
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let k = std::f64::consts::FRAC_1_SQRT_2;
        let at = |o: f64| (home.cx() + sx * (home.w / 2.0 + o * k), home.cy() + sy * (home.h / 2.0 + o * k));
        let (near, far) = (at(2.0 + 2.0 * u), at(2.0 + 2.0 * u + len));
        let (tail, tip) = if apart { (near, far) } else { (far, near) };
        thin_arrow(cr, tail, tip, (len * 0.42).min(7.0 * u.max(1.0)));
    }
}

fn thin_arrow(cr: &Context, tail: (f64, f64), tip: (f64, f64), head: f64) {
    let a = (tail.1 - tip.1).atan2(tail.0 - tip.0);
    cr.move_to(tail.0, tail.1);
    cr.line_to(tip.0, tip.1);
    for s in [-1.0, 1.0] {
        cr.move_to(tip.0, tip.1);
        cr.line_to(tip.0 + head * (a + s * PI / 5.0).cos(), tip.1 + head * (a + s * PI / 5.0).sin());
    }
    let _ = cr.stroke();
}

fn block_arrow(cr: &Context, tail: (f64, f64), tip: (f64, f64), r: f64) {
    let (dx, dy) = (tip.0 - tail.0, tip.1 - tail.1);
    let len = dx.hypot(dy).max(1e-6);
    let (dx, dy) = (dx / len, dy / len);
    let neck = (tip.0 - dx * len * 0.42, tip.1 - dy * len * 0.42);
    let side = |p: (f64, f64), w: f64| (p.0 - dy * w, p.1 + dx * w);
    let pts = [side(tail, r * 0.38), side(neck, r * 0.38), side(neck, r), tip, side(neck, -r), side(neck, -r * 0.38), side(tail, -r * 0.38)];
    cr.move_to(pts[0].0, pts[0].1);
    pts[1..].iter().for_each(|p| cr.line_to(p.0, p.1));
    cr.close_path();
    let _ = cr.fill();
}
