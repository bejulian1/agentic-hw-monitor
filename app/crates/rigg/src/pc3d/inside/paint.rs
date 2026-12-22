//! Smådelene i 2D: plantegningen av en åpnet komponent, med de samme delene
//! på de samme plassene som i 3D. Det som ligger over noe annet, løftes ut til
//! siden når komponenten åpnes.

use super::super::flat::{Item, Kind, Paint, block, dot, line, rgb, rr, say};
use super::super::layout::Rect;
use super::super::model::M;
use super::super::{Comp, Sub, spin, tags, textures};
use super::{HEAD, Inside, Look, PIVOT, PLATTER, Part};
use gtk::cairo::Context;
use std::f64::consts::{PI, TAU};

/// En del der den står når glideren er på `e`.
pub fn place(k: &Inside, p: &Part, e: f64) -> Rect {
    k.lifts.get(p.lift as usize).map_or(p.r, |l| l.shift(&p.r, e))
}

/// Delen under et punkt på planen: den øverste først.
pub fn hit(k: &Inside, e: f64, x: f64, y: f64) -> Option<Sub> {
    k.parts
        .iter()
        .rev()
        .find(|p| {
            let r = place(k, p, e);
            if p.look == Look::Arm {
                let ((ox, oy), (tx, ty)) = arm(p, &r);
                let t = (((x - ox) * (tx - ox) + (y - oy) * (ty - oy)) / ((tx - ox).powi(2) + (ty - oy).powi(2))).clamp(0.0, 1.0);
                return (x - ox - t * (tx - ox)).hypot(y - oy - t * (ty - oy)) <= 7.6 - 5.6 * t;
            }
            if round(p.look) && (r.w - r.h).abs() < 0.5 {
                (x - r.cx()).hypot(y - r.cy()) <= r.w / 2.0
            } else {
                r.contains(x, y)
            }
        })
        .map(|p| p.sub)
}

/// Dreiepunktet og spissen på lesearmen der delen står.
fn arm(p: &Part, r: &Rect) -> ((f64, f64), (f64, f64)) {
    let (dx, dy) = (r.x - p.r.x, r.y - p.r.y);
    ((PIVOT.0 + dx, PIVOT.1 + dy), (HEAD.0 + dx, HEAD.1 + dy))
}

/// Omrisset av armen, til markeringen.
pub fn arm_path(cr: &Context, p: &Part, r: &Rect) {
    let (o, t) = arm(p, r);
    let a = (t.1 - o.1).atan2(t.0 - o.0);
    cr.new_sub_path();
    cr.arc(o.0, o.1, 7.9, a + 1.35, a - 1.35 + TAU);
    cr.arc(t.0, t.1, 1.6, a - 1.35, a + 1.35);
    cr.close_path();
}

/// Runde deler treffes og merkes som sirkler.
pub fn round(l: Look) -> bool {
    matches!(l, Look::Toroid | Look::Can(_) | Look::Poly(_) | Look::Platters | Look::Hub | Look::Impeller | Look::Stator | Look::PumpTop | Look::House | Look::RadPorts | Look::Rotor(_))
}

fn disc(cr: &Context, r: &Rect, k: f64, fill: u32, edge: u32) {
    rgb(cr, edge, 1.0);
    dot(cr, r.cx(), r.cy(), r.w.min(r.h) / 2.0 * k);
    rgb(cr, fill, 1.0);
    dot(cr, r.cx(), r.cy(), (r.w.min(r.h) / 2.0 * k - 0.5).max(0.1));
}

fn hoop(cr: &Context, r: &Rect, k: f64, width: f64, col: u32) {
    rgb(cr, col, 1.0);
    cr.set_line_width(width);
    cr.new_sub_path();
    cr.arc(r.cx(), r.cy(), r.w.min(r.h) / 2.0 * k, 0.0, TAU);
    let _ = cr.stroke();
}

fn inset(r: &Rect, d: f64) -> Rect {
    Rect::new(r.x + d, r.y + d, (r.w - 2.0 * d).max(0.2), (r.h - 2.0 * d).max(0.2))
}

/// Loddrette streker, som finner og lameller sett ovenfra.
fn stripes(cr: &Context, r: &Rect, pitch: f64, width: f64, col: u32) {
    rgb(cr, col, 1.0);
    let n = (r.w / pitch).floor().max(1.0);
    for i in 0..n as usize {
        cr.rectangle(r.x + r.w * (i as f64 + 0.5) / n - width / 2.0, r.y, width, r.h);
    }
    let _ = cr.fill();
}

fn turned(cr: &Context, r: &Rect, f: impl Fn(&Rect)) {
    let _ = cr.save();
    cr.translate(r.cx(), r.cy());
    cr.rotate(PI / 2.0);
    f(&Rect::new(-r.h / 2.0, -r.w / 2.0, r.h, r.w));
    let _ = cr.restore();
}

fn board_color(p: &Paint, m: M) -> (u32, u32) {
    match m {
        M::PcbBrown => (0x5a4228, 0x8b6a45),
        M::Substrate => (0x1c5233, 0x3b8a5c),
        M::PcbBlue if !p.cfg.green => (0x14304f, 0x3a6da3),
        _ if p.cfg.green => (0x14603a, 0x3c9466),
        _ => (0x1f2226, 0x5c626a),
    }
}

/// En brikke eller spole med påskriften i to linjer.
fn marked(cr: &Context, r: &Rect, name: &str, rad: f64) {
    let Some((back, ink, a, b)) = tags::mark(name) else { return };
    block(cr, r, rad, back, 0x6d737b);
    rgb(cr, ink, 1.0);
    let size = (r.h * 0.3).min(r.w * 0.36);
    if b.is_empty() {
        say(cr, a, r.cx(), r.cy(), size, r.w * 0.84, true, 0.5);
    } else {
        say(cr, a, r.cx(), r.cy() - r.h * 0.1, size, r.w * 0.84, true, 0.5);
        say(cr, b, r.cx(), r.cy() + r.h * 0.22, size * 0.6, r.w * 0.76, false, 0.5);
    }
}

fn name_tag(p: &Paint, k: &Inside, r: &Rect, kind: usize, fallback: &str) {
    let cr = p.cr;
    let d = p.labels.disks[kind].get(k.target.unit as usize);
    let (name, size) = d.map_or((fallback, ""), |d| (d.model.as_str(), d.size.as_str()));
    let name = if name.is_empty() { fallback } else { name };
    rgb(cr, if kind == 2 { 0x202327 } else { 0xf2f4f6 }, 1.0);
    let s = (r.h * 0.2).min(r.w * 0.11);
    say(cr, name, r.x + r.w * 0.06, r.cy() - s * 0.75, s, r.w * 0.88, true, 0.0);
    say(cr, size, r.x + r.w * 0.06, r.cy() + s * 0.75, s * 0.85, r.w * 0.88, false, 0.0);
}

/// Tegner én del på plassen `r`.
/// Viften sett rett på, vridd `turn` fra der den står.
pub(in crate::pc3d) fn rotor(cr: &Context, r: &Rect, turn: f64) {
    disc(cr, r, 0.93, 0x15171a, 0x5c626a);
    rgb(cr, 0x474c52, 1.0);
    for i in 0..9 {
        let a = TAU * f64::from(i) / 9.0 + turn;
        let (r0, r1) = (r.w * 0.15, r.w * 0.44);
        cr.new_sub_path();
        cr.arc(r.cx(), r.cy(), r0, a - 0.25, a + 0.25);
        cr.arc_negative(r.cx(), r.cy(), r1, a + 0.72, a + 0.22);
        cr.close_path();
    }
    let _ = cr.fill();
    disc(cr, r, 0.34, 0x24272b, 0x8b929a);
}

/// Viftene i en åpnet komponent som ses rett på, uten noe foran: delen,
/// plassen i `spin` og rammen.
pub(in crate::pc3d) fn rotors(k: &Inside, e: f64) -> Vec<(Sub, usize, f64, Rect)> {
    let mut nth = 0;
    let mut out = Vec::new();
    for (i, q) in k.parts.iter().enumerate() {
        let (Look::Fan(_, dir) | Look::Rotor(dir)) = q.look else { continue };
        let slot = spin::slot(k.target.comp, None, nth);
        nth += 1;
        let r = place(k, q, e);
        let clear = |o: &Rect| o.x >= r.x + r.w || o.x + o.w <= r.x || o.y >= r.y + r.h || o.y + o.h <= r.y;
        if r.w >= r.h * 0.6 && k.parts[i + 1..].iter().all(|o| clear(&place(k, o, e))) {
            out.push((q.sub, slot, dir.signum(), r));
        }
    }
    out
}

pub(in crate::pc3d) fn part(p: &Paint, k: &Inside, q: &Part, r: &Rect) {
    let cr = p.cr;
    cr.set_line_cap(gtk::cairo::LineCap::Butt);
    match q.look {
        Look::Board(comp) => on_board(p, q, comp, r),
        Look::Pcb(m) => {
            let (fill, edge) = board_color(p, m);
            block(cr, r, if m == M::Substrate { 0.6 } else { 1.6 }, fill, edge);
            if m == M::PcbBrown {
                // Skillet mellom nettsiden og lavspenningssiden.
                rgb(cr, 0xe6e8ea, 0.7);
                cr.set_line_width(0.7);
                cr.set_dash(&[3.0, 2.2], 0.0);
                cr.move_to(r.x + 29.0, r.y + 99.0);
                cr.line_to(r.x + 93.0, r.y + 99.0);
                cr.line_to(r.x + 93.0, r.y + 61.0);
                cr.line_to(r.x + r.w - 2.0, r.y + 61.0);
                let _ = cr.stroke();
                cr.set_dash(&[], 0.0);
            }
        }
        Look::Tray => block(cr, r, 2.5, 0x17191b, 0x6d737b),
        Look::Cover => {
            block(cr, r, 2.5, 0x202327, 0x8b929a);
            disc(cr, r, 0.84, 0x0e0f10, 0x4a4f56);
            for i in 1..6 {
                hoop(cr, r, 0.14 * f64::from(i) + 0.08, 1.3, 0xa9aeb4);
            }
            for i in 0..4 {
                let a = PI / 4.0 + PI / 2.0 * f64::from(i);
                cr.set_line_width(1.5);
                line(cr, r.cx(), r.cy(), r.cx() + a.cos() * r.w * 0.47, r.cy() + a.sin() * r.w * 0.47);
            }
            disc(cr, r, 0.18, 0x141618, 0xa9aeb4);
        }
        Look::Inlet => {
            block(cr, &Rect::new(r.x, r.y + r.h - 27.0, 17.0, 26.0), 1.0, 0x0e0f10, 0x7a8088);
            block(cr, &Rect::new(r.x, r.y, 14.0, r.h - 29.0), 1.0, 0x141618, 0x7a8088);
            for (y, c) in [(0.40, 0x2c5fa8), (0.58, 0x2f8a42), (0.76, 0x3b3f44)] {
                rgb(cr, c, 1.0);
                cr.set_line_width(2.6);
                line(cr, r.x + 17.0, r.y + r.h * y, r.x + r.w, r.y + r.h * y);
            }
            rgb(cr, 0xd9b021, 1.0);
            cr.set_line_width(0.8);
            line(cr, r.x + 17.0, r.y + r.h * 0.58, r.x + r.w, r.y + r.h * 0.58);
        }
        Look::CommonMode => {
            block(cr, r, 1.0, 0x141618, 0x595f66);
            for i in 0..2 {
                let c = Rect::new(r.x + r.w * (0.08 + 0.46 * f64::from(i)), r.y + r.h * 0.08, r.w * 0.38, r.h * 0.84);
                block(cr, &c, 3.0, 0xb8643a, 0xe0966e);
                turned(cr, &c, |t| stripes(cr, &inset(t, 1.0), 2.0, 0.6, 0x7d3f22));
            }
            block(cr, &Rect::new(r.x + r.w * 0.04, r.cy() - r.h * 0.14, r.w * 0.92, r.h * 0.28), 1.0, 0x34363a, 0x6d737b);
        }
        Look::Film => {
            block(cr, r, 1.2, 0x9a9da1, 0xd0d3d6);
            turned(cr, r, |t| {
                rgb(cr, 0x26282b, 1.0);
                say(cr, "X2", t.cx(), t.cy(), t.h * 0.5, t.w * 0.8, true, 0.5);
            });
        }
        Look::YCap => block(cr, r, 1.6, 0x2d6fae, 0x79aee0),
        Look::Toroid => {
            disc(cr, r, 1.0, 0xb8643a, 0xe0966e);
            // Viklingene på tvers av ringen.
            rgb(cr, 0x7d3f22, 1.0);
            cr.set_line_width(r.w * 0.022);
            let (a0, a1) = (r.w * 0.17, r.w * 0.48);
            for i in 0..30 {
                let a = TAU * f64::from(i) / 30.0;
                line(cr, r.cx() + a.cos() * a0, r.cy() + a.sin() * a0, r.cx() + a.cos() * a1, r.cy() + a.sin() * a1);
            }
            disc(cr, r, 0.34, 0x33261a, 0x34363a);
        }
        Look::Can(name) => {
            disc(cr, r, 1.0, 0x191b22, 0x6d737b);
            disc(cr, r, 0.78, 0xb9bcc0, 0xe3e5e7);
            rgb(cr, 0x26282b, 1.0);
            if let Some((_, _, a, b)) = tags::mark(name) {
                say(cr, a, r.cx(), r.cy() - r.h * 0.06, r.h * 0.2, r.w * 0.6, true, 0.5);
                say(cr, b, r.cx(), r.cy() + r.h * 0.14, r.h * 0.11, r.w * 0.5, false, 0.5);
            }
        }
        Look::Sink => {
            let f = |t: &Rect| {
                block(cr, t, 0.8, 0x8f959b, 0xd5d9dd);
                stripes(cr, &Rect::new(t.x + 1.0, t.y + 0.8, t.w - 2.0, t.h * 0.5), 4.6, 1.4, 0x4d535a);
                for i in 0..(t.w / 17.0) as usize {
                    let n = (t.w / 17.0).floor();
                    let x = t.x + t.w * (i as f64 + 0.5) / n;
                    block(cr, &Rect::new(x - 5.0, t.y + t.h * 0.7, 10.0, t.h * 0.24), 0.4, 0x141618, 0x595f66);
                }
            };
            if r.w >= r.h { f(r) } else { turned(cr, r, f) }
        }
        Look::Chip(name) => marked(cr, r, name, 0.5),
        Look::Choke => marked(cr, r, "r22", 1.0),
        Look::Poly(m) => {
            disc(cr, r, 1.0, 0xb9bcc0, 0xe3e5e7);
            rgb(cr, match m { M::PolyRed => 0xa8322a, M::PolyPurple => 0x5e4390, _ => 0x1a1c1e }, 1.0);
            cr.new_sub_path();
            cr.arc(r.cx(), r.cy(), r.w * 0.44, -PI / 2.0, PI / 2.0);
            let _ = cr.fill();
        }
        Look::Trafo(name) => {
            block(cr, &Rect::new(r.x + r.w * 0.08, r.y, r.w * 0.84, r.h), 4.0, 0xcfa52e, 0xecd07c);
            marked(cr, &Rect::new(r.x, r.y + r.h * 0.16, r.w, r.h * 0.68), name, 1.4);
        }
        Look::DcDc => {
            let (fill, edge) = board_color(p, M::PcbBlue);
            block(cr, r, 0.5, fill, edge);
            for i in 0..2 {
                block(cr, &Rect::new(r.x + r.w * (0.14 + 0.44 * f64::from(i)), r.y + 1.0, r.w * 0.28, r.h - 2.0), 0.8, 0x3b3d41, 0x8b929a);
            }
        }
        Look::Modular => {
            let (fill, edge) = board_color(p, M::PcbBlue);
            block(cr, &Rect::new(r.x, r.y, 2.4, r.h), 0.5, fill, edge);
            for i in 0..5 {
                let h = r.h / 5.0;
                block(cr, &Rect::new(r.x + 2.6, r.y + 2.0 + h * f64::from(i), r.w - 2.8, h - 4.0), 0.8, 0x0e0f10, 0x7a8088);
            }
        }
        Look::Wires => {
            cr.set_line_width(1.9);
            for (i, c) in [0xd9b021, 0x3b3f44, 0xb52a22, 0xd9711c, 0x6d4396, 0x3b3f44].into_iter().enumerate() {
                rgb(cr, c, 1.0);
                let y = r.y + r.h * (i as f64 + 0.5) / 6.0;
                cr.move_to(r.x + 3.0 + 3.0 * i as f64, y);
                cr.curve_to(r.x + r.w * 0.5, y - 5.0, r.x + r.w * 0.7, y + 4.0, r.x + r.w, y);
                let _ = cr.stroke();
            }
        }
        Look::Fan(..) if r.w < r.h * 0.6 => p.item(&Item { target: Comp::AirCooler.into(), kind: Kind::Fan(true), r: *r, layer: super::super::Layer::Cooler }),
        Look::Fan(..) | Look::Rotor(_) => {
            if matches!(q.look, Look::Fan(..)) {
                block(cr, r, 3.0, 0x2b2e32, 0x7a8088);
            }
            rotor(cr, r, 0.0);
        }
        Look::Smd => {
            let (nx, ny) = (((r.w / 2.6) as i32).max(1), ((r.h / 1.9) as i32).max(1));
            for (o, c) in [(0.9, 0xb4b6b8), (0.5, 0x8a6f4d)] {
                rgb(cr, c, 1.0);
                for i in 0..nx {
                    for j in 0..ny {
                        cr.rectangle(r.x + r.w * (f64::from(i) + 0.5) / f64::from(nx) - o, r.y + r.h * (f64::from(j) + 0.5) / f64::from(ny) - 0.45, 2.0 * o, 0.9);
                    }
                }
                let _ = cr.fill();
            }
        }
        Look::Bga => {
            block(cr, r, 0.8, 0x1c5233, 0x3b8a5c);
            die(cr, &inset(r, r.w * 0.2));
        }
        Look::Die => die(cr, r),
        Look::Cache => block(cr, r, 0.3, 0xc4c8cd, 0xffffff),
        Look::Tim => {
            rr(cr, r, 0.6);
            rgb(cr, 0xb4b6b8, 0.55);
            let _ = cr.fill();
        }
        Look::Ihs => {
            block(cr, r, 2.4, 0xb9bcbf, 0xe3e5e7);
            rgb(cr, 0x33363a, 1.0);
            let (v, m) = textures::short_cpu(&p.labels.cpu);
            say(cr, &v, r.cx(), r.cy() - 4.0, 6.0, r.w * 0.84, true, 0.5);
            say(cr, &m, r.cx(), r.cy() + 4.0, 5.0, r.w * 0.84, true, 0.5);
        }
        Look::Gold => {
            rgb(cr, 0xd8b15a, 1.0);
            if r.w > r.h {
                stripes(cr, r, 1.7, 1.1, 0xd8b15a);
            } else {
                turned(cr, r, |t| stripes(cr, t, 1.7, 1.1, 0xd8b15a));
            }
        }
        Look::Spreader => {
            block(cr, r, 3.0, 0x4a4f56, 0x868d95);
            for (x, w) in [(6.0, 34.0), (r.w - 40.0, 34.0)] {
                stripes(cr, &Rect::new(r.x + x, r.y + 5.0, w, r.h - 9.0), 4.8, 2.4, 0x2f3338);
            }
            block(cr, &Rect::new(r.cx() - 24.0, r.cy() - 8.0, 48.0, 16.0), 1.0, 0x71767d, 0xa9aeb4);
            rgb(cr, 0x1b1e21, 1.0);
            say(cr, "RAM", r.cx(), r.cy(), 9.0, 40.0, true, 0.5);
        }
        Look::Light => {
            rr(cr, r, 2.0);
            p.light();
            let _ = cr.fill();
        }
        Look::Platters => {
            disc(cr, r, 1.0, 0xc9cdd1, 0xffffff);
            for i in 0..5 {
                hoop(cr, r, 0.42 + 0.12 * f64::from(i), 0.35, 0xa3a8ae);
            }
            // Glansen som viser at platen er blank.
            rgb(cr, 0xffffff, 0.35);
            for a in [-0.9, -0.9 + PI] {
                cr.move_to(r.cx(), r.cy());
                cr.arc(r.cx(), r.cy(), r.w * 0.49, a, a + 0.5);
                cr.close_path();
            }
            let _ = cr.fill();
        }
        Look::Hub => {
            disc(cr, r, 1.0, 0x9fa5ab, 0xe3e5e7);
            rgb(cr, 0x3b3f44, 1.0);
            for i in 0..6 {
                let a = TAU * f64::from(i) / 6.0;
                dot(cr, r.cx() + a.cos() * r.w * 0.33, r.cy() + a.sin() * r.w * 0.33, 1.6);
            }
            disc(cr, r, 0.36, 0x4a4f56, 0x868d95);
        }
        Look::Arm => {
            let (o, t) = arm(q, r);
            let l = (t.0 - o.0).hypot(t.1 - o.1);
            let n = (-(t.1 - o.1) / l, (t.0 - o.0) / l);
            for (c, w) in [(0xe3e5e7, 0.8), (0x9fa5ab, 0.0)] {
                rgb(cr, c, 1.0);
                cr.move_to(o.0 + n.0 * (7.0 + w), o.1 + n.1 * (7.0 + w));
                cr.line_to(t.0 + n.0 * (0.9 + w), t.1 + n.1 * (0.9 + w));
                cr.line_to(t.0 - n.0 * (0.9 + w), t.1 - n.1 * (0.9 + w));
                cr.line_to(o.0 - n.0 * (7.0 + w), o.1 - n.1 * (7.0 + w));
                cr.close_path();
                let _ = cr.fill();
            }
            rgb(cr, 0xe3e5e7, 1.0);
            dot(cr, o.0, o.1, 7.6);
            rgb(cr, 0x4a4f56, 1.0);
            dot(cr, o.0, o.1, 4.0);
        }
        Look::Head => block(cr, &Rect::new(r.cx() - 2.4, r.cy() - 1.9, 4.8, 3.8), 0.5, 0x141618, 0xd8b15a),
        Look::Coil => {
            block(cr, r, 4.0, 0xb4b8bb, 0xe3e5e7);
            let c = Rect::new(r.x + r.w * 0.24, r.y + r.h * 0.16, r.w * 0.7, r.h * 0.68);
            for i in 0..3 {
                rr(cr, &inset(&c, 1.6 * f64::from(i)), 6.0);
                rgb(cr, 0xb8643a, 1.0);
                cr.set_line_width(1.1);
                let _ = cr.stroke();
            }
        }
        Look::Casting => {
            block(cr, r, 4.0, 0x9fa5ab, 0xe3e5e7);
            let (dx, dy) = (r.x - q.r.x, r.y - q.r.y);
            rgb(cr, 0x6d737b, 1.0);
            dot(cr, PLATTER.0 + dx, PLATTER.1 + dy, PLATTER.2 + 1.8);
            rr(cr, &Rect::new(r.x + 3.4, r.y + 30.0, 60.0, r.h - 33.0), 4.0);
            let _ = cr.fill();
        }
        Look::Lid => {
            block(cr, r, 5.0, 0x8f959b, 0xd5d9dd);
            let t = Rect::new(r.x + 12.0, r.y + 9.0, r.w - 38.0, r.h - 18.0);
            block(cr, &t, 1.4, 0xe9eaec, 0xffffff);
            name_tag(p, k, &t, 2, "HDD");
        }
        Look::Conn => {
            block(cr, r, 0.8, 0x141618, 0x7a8088);
            let f = |t: &Rect| {
                stripes(cr, &Rect::new(t.x + t.w * 0.06, t.y + t.h * 0.25, t.w * 0.28, t.h * 0.5), 1.4, 0.8, 0xd8b15a);
                stripes(cr, &Rect::new(t.x + t.w * 0.42, t.y + t.h * 0.25, t.w * 0.52, t.h * 0.5), 1.4, 0.8, 0xd8b15a);
            };
            if r.w >= r.h { f(r) } else { turned(cr, r, f) }
        }
        Look::Shell(top) => {
            block(cr, r, 3.0, 0x565c63, 0x8d949c);
            if top {
                let t = Rect::new(r.x + 5.0, r.y + 7.0, r.w - 10.0, r.h - 16.0);
                block(cr, &t, 2.0, 0x1a1d21, 0x3b3f44);
                rgb(cr, 0x4e8df0, 1.0);
                cr.rectangle(t.x, t.y + t.h - 12.0, t.w, 3.0);
                let _ = cr.fill();
                name_tag(p, k, &t, 1, "SSD");
            } else {
                block(cr, &inset(r, 2.0), 2.0, 0x2a2d31, 0x3b3f44);
            }
        }
        Look::Shield => {
            block(cr, r, 1.6, 0x4a4f56, 0x868d95);
            stripes(cr, &Rect::new(r.x + 3.0, r.y + 2.0, 14.0, r.h - 4.0), 2.8, 1.1, 0x2a2d31);
            let t = Rect::new(r.x + 19.0, r.y + 3.0, r.w - 24.0, r.h - 6.0);
            block(cr, &t, 1.0, 0x17191c, 0x3b3f44);
            name_tag(p, k, &t, 0, "NVMe");
        }
        Look::Shroud => {
            block(cr, r, 6.0, 0x1d2023, 0x6d737b);
            let n = f64::from(p.cfg.gpu_fans.max(2));
            let step = (r.w - 8.0) / n;
            for i in 0..p.cfg.gpu_fans.max(2) {
                let c = Rect::new(r.x + 4.0 + step * f64::from(i), r.y, step, r.h);
                let d = if n > 2.5 { 93.0 } else { 98.0 };
                rgb(cr, 0x5c626a, 1.0);
                dot(cr, c.cx(), c.cy(), d / 2.0 + 0.8);
                rgb(cr, 0x0e0f10, 1.0);
                dot(cr, c.cx(), c.cy(), d / 2.0);
            }
        }
        Look::Back => {
            block(cr, r, 3.0, 0x71767d, 0xa9aeb4);
            block(cr, &Rect::new(r.x + r.w - 64.0, r.y + 14.0, 56.0, r.h - 28.0), 2.0, 0x2a2d31, 0x4a4f56);
            rgb(cr, 0x1b1e21, 1.0);
            let (v, m) = textures::short_gpu(&p.labels.gpu);
            say(cr, format!("{v} {m}").trim(), r.x + 16.0, r.cy(), 22.0, r.w - 96.0, true, 0.0);
        }
        Look::Ports => {
            block(cr, &Rect::new(r.x, r.y, 1.6, r.h), 0.4, 0xb4b8bb, 0xe3e5e7);
            for i in 0..4 {
                block(cr, &Rect::new(r.x + 1.6, r.y + 10.0 + 23.0 * f64::from(i), r.w - 1.6, 16.0), 0.8, 0xa7abb0, 0xe3e5e7);
            }
        }
        Look::Plug => {
            block(cr, r, 1.0, 0x0e0f10, 0x7a8088);
            stripes(cr, &Rect::new(r.x + 1.5, r.y + 2.0, r.w - 3.0, r.h - 5.0), 4.2, 2.6, 0x3b3f44);
        }
        Look::Fins | Look::AirFins => {
            block(cr, r, 1.0, 0x5a6067, 0xa9aeb4);
            if q.look == Look::Fins {
                stripes(cr, &inset(r, 1.0), 3.0, 1.0, 0xb4b8bb);
            } else {
                for i in 0..6 {
                    let x = r.cx() - 15.0 + 6.0 * f64::from(i);
                    let o = 34.0 + 13.0 * f64::from((i + 1) % 2);
                    for s in [-1.0, 1.0] {
                        rgb(cr, 0xc7784f, 1.0);
                        dot(cr, x, r.cy() + s * o, 3.0);
                    }
                }
            }
        }
        Look::HeatPipes => {
            block(cr, &Rect::new(r.x - 2.0, r.y, 52.0, r.h), 1.0, 0xc7784f, 0xf0b08c);
            for i in 0..4 {
                let y = r.y + r.h * (f64::from(i) + 0.5) / 4.0;
                for (w, c) in [(6.0, 0xa65c36), (3.6, 0xe0966e)] {
                    rgb(cr, c, 1.0);
                    cr.set_line_width(w);
                    line(cr, r.x - 20.0, y, r.x + r.w - 10.0, y);
                }
            }
        }
        Look::ColdPlate => {
            block(cr, r, 1.6, 0xc7784f, 0xf0b08c);
            hoop(cr, r, 0.78, 1.8, 0x26282a);
        }
        Look::MicroFins => {
            block(cr, r, 0.4, 0x7d3f22, 0xf0b08c);
            stripes(cr, r, 0.9, 0.36, 0xe0966e);
        }
        Look::House => {
            disc(cr, r, 1.0, 0x17191b, 0x6d737b);
            hoop(cr, r, 0.9, 1.2, 0x3b3f44);
            hoop(cr, r, 0.5, 2.0, 0x4a4f56);
            disc(cr, r, 0.16, 0x050606, 0x6d737b);
        }
        Look::Impeller => {
            disc(cr, r, 1.0, 0xc9c9c5, 0xffffff);
            rgb(cr, 0x7a8088, 1.0);
            cr.set_line_width(1.2);
            for i in 0..7 {
                let a = TAU * f64::from(i) / 7.0;
                let at = |k: f64, o: f64| (r.cx() + (a + o).cos() * r.w * k, r.cy() + (a + o).sin() * r.w * k);
                let (p0, p1, p2, p3) = (at(0.14, 0.0), at(0.26, 0.2), at(0.38, 0.5), at(0.48, 0.95));
                cr.move_to(p0.0, p0.1);
                cr.curve_to(p1.0, p1.1, p2.0, p2.1, p3.0, p3.1);
                let _ = cr.stroke();
            }
            disc(cr, r, 0.3, 0x2b2c2f, 0x6d737b);
        }
        Look::Stator => {
            disc(cr, r, 1.0, 0x1f2226, 0x5c626a);
            for i in 0..6 {
                let a = TAU * f64::from(i) / 6.0;
                rgb(cr, 0xb8643a, 1.0);
                cr.set_line_width(r.w * 0.15);
                line(cr, r.cx() + a.cos() * r.w * 0.17, r.cy() + a.sin() * r.w * 0.17, r.cx() + a.cos() * r.w * 0.43, r.cy() + a.sin() * r.w * 0.43);
            }
        }
        Look::PumpTop => {
            disc(cr, r, 1.0, 0x17191b, 0x6d737b);
            p.light();
            cr.set_line_width(2.4);
            cr.new_sub_path();
            cr.arc(r.cx(), r.cy(), r.w / 2.0 - 4.0, 0.0, TAU);
            let _ = cr.stroke();
            if let Some(t) = p.lcd {
                rgb(cr, 0xf4f5f6, 1.0);
                say(cr, t, r.cx(), r.cy(), 17.0, r.w * 0.7, true, 0.5);
            }
        }
        Look::PumpPorts => {
            for y in [r.y + r.h * 0.2, r.y + r.h * 0.8] {
                block(cr, &Rect::new(r.x, y - 6.0, r.w, 12.0), 3.0, 0x4a4f56, 0xa9aeb4);
            }
        }
        Look::Bracket => {
            cr.set_line_cap(gtk::cairo::LineCap::Round);
            for i in 0..4 {
                let a = PI / 4.0 + PI / 2.0 * f64::from(i);
                rgb(cr, 0xa9aeb4, 1.0);
                cr.set_line_width(9.0);
                line(cr, r.cx() + a.cos() * 26.0, r.cy() + a.sin() * 26.0, r.cx() + a.cos() * 44.0, r.cy() + a.sin() * 44.0);
                rgb(cr, 0x2b2e32, 1.0);
                dot(cr, r.cx() + a.cos() * 44.0, r.cy() + a.sin() * 44.0, 3.2);
            }
            hoop(cr, r, 0.72, 5.0, 0xa9aeb4);
        }
        Look::RadFins => {
            block(cr, r, 0.8, 0x34383d, 0x5c626a);
            let _ = cr.save();
            cr.rectangle(r.x, r.y + 3.0, r.w, r.h - 6.0);
            cr.clip();
            rgb(cr, 0x8b929a, 0.8);
            cr.set_line_width(0.5);
            let rows = 11;
            for j in 0..rows {
                let (y0, y1) = (r.y + r.h * (f64::from(j) + 0.12) / f64::from(rows), r.y + r.h * (f64::from(j) + 0.88) / f64::from(rows));
                let mut x = r.x;
                while x < r.x + r.w {
                    line(cr, x, y0, x + 1.8, y1);
                    line(cr, x + 1.8, y1, x + 3.6, y0);
                    x += 3.6;
                }
            }
            let _ = cr.restore();
        }
        Look::RadTubes => {
            for i in 0..12 {
                let y = r.y + r.h * f64::from(i) / 11.0;
                block(cr, &Rect::new(r.x, y - 1.6, r.w, 3.2), 1.4, 0xc4c6c8, 0xffffff);
            }
        }
        Look::RadTank => block(cr, r, 4.0, 0x1b1d1f, 0x7a8088),
        Look::RadPorts => {
            disc(cr, r, 1.0, 0x4a4f56, 0xc9ccd0);
            disc(cr, r, 0.55, 0x0b0c0d, 0xc9ccd0);
        }
        Look::AirBase => {
            block(cr, &Rect::new(r.cx() - 8.0, r.y, 16.0, r.h), 3.0, 0xa9aeb4, 0xe3e5e7);
            block(cr, &Rect::new(r.x, r.cy() - 21.0, r.w, 42.0), 1.6, 0xc7784f, 0xf0b08c);
        }
        Look::AirPipes => {
            for i in 0..6 {
                let x = r.cx() - 15.0 + 6.0 * f64::from(i);
                let o = 34.0 + 13.0 * f64::from((i + 1) % 2);
                rgb(cr, 0xa65c36, 1.0);
                cr.set_line_width(4.6);
                line(cr, x, r.cy() - o, x, r.cy() + o);
                for s in [-1.0, 1.0] {
                    rgb(cr, 0xf0b08c, 1.0);
                    dot(cr, x, r.cy() + s * o, 2.8);
                }
            }
        }
    }
}

fn die(cr: &Context, r: &Rect) {
    block(cr, r, 0.3, 0x5d6478, 0xa9b0c4);
    // Feltene på silisiumet.
    let (nx, ny) = (((r.w / 2.4) as i32).max(2), ((r.h / 2.2) as i32).max(2));
    for i in 0..nx {
        for j in 0..ny {
            let c = [0x7d8aa8, 0x6a7090, 0x8a7ca0, 0x5a8294][((i * 5 + j * 3) % 4) as usize];
            rgb(cr, c, 0.75);
            cr.rectangle(r.x + 0.3 + (r.w - 0.6) * f64::from(i) / f64::from(nx) + 0.15, r.y + 0.3 + (r.h - 0.6) * f64::from(j) / f64::from(ny) + 0.15, (r.w - 0.6) / f64::from(nx) - 0.3, (r.h - 0.6) / f64::from(ny) - 0.3);
            let _ = cr.fill();
        }
    }
}

/// Delene på hovedkortet tegnes som i kabinettet.
fn on_board(p: &Paint, q: &Part, comp: Comp, r: &Rect) {
    let item = |kind: Kind| p.item(&Item { target: comp.into(), kind, r: *r, layer: super::super::Layer::Frame });
    match q.sub {
        Sub::BrdPcb => item(Kind::Board),
        Sub::BrdCpu => item(Kind::Cpu),
        Sub::BrdRam => item(Kind::Ram),
        Sub::BrdNvme => item(Kind::Nvme),
        Sub::M2Shield => item(Kind::Cover),
        Sub::VrmPwm | Sub::SuperIo | Sub::BrdLan => block(p.cr, r, 0.6, 0x141618, 0xb4b8bb),
        Sub::DebugLed => {
            for i in 0..4 {
                let y = r.y + r.h * (f64::from(i) + 0.15) / 4.0;
                block(p.cr, &Rect::new(r.x, y, r.w, r.h * 0.17), 0.4, 0xc9c9c5, 0xffffff);
                rgb(p.cr, 0xff4a3a, 1.0);
                dot(p.cr, r.cx(), y + r.h * 0.085, 0.8);
            }
        }
        _ => p.fixed(comp, r),
    }
}
