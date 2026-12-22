//! Kretskortets to sider som materialkart: ledere, bart metall, silketrykk
//! og kobberflater i hver sin kanal. Skyggeleggeren (3D) og [`compose`]
//! (2D) lager fargene, så sort og grønn loddemaske deler samme tegning.
//!
//! Alt er tegnet i millimeter etter plasseringene i `layout.rs`: hver leder
//! har klaring i kobberflaten, parene går gjennom koblingskondensatorene, og
//! strømflatene følger fasene. Banene er en illustrasjon, ikke en måling av
//! et bestemt kort.

use super::layout::*;
use super::textures::{Image, MONO, SANS, Tex, circle, text_at};
use gtk::cairo::{self, Context, Format, ImageSurface};
use std::f64::consts::{PI, TAU};

pub const TEX_W: i32 = 4096;
pub const TEX_H: i32 = 1840;

/// Loddemasken: sort eller grønn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mask {
    #[default]
    Black,
    Green,
}

/// Fargene for en loddemaske (sRGB).
pub struct Palette {
    pub mask: u32,
    pub pour: u32,
    pub trace: u32,
    pub metal: u32,
    pub silk: u32,
}

impl Mask {
    pub fn id(self) -> &'static str {
        match self {
            Mask::Black => "svart",
            Mask::Green => "gronn",
        }
    }

    pub fn from_id(id: &str) -> Mask {
        if id == "gronn" { Mask::Green } else { Mask::Black }
    }

    pub fn palette(self) -> Palette {
        match self {
            Mask::Black => Palette { mask: 0x090a0c, pour: 0x14161a, trace: 0x4a3d33, metal: 0xd9aa55, silk: 0xe8e6de },
            Mask::Green => Palette { mask: 0x072417, pour: 0x0e3d26, trace: 0x2f8455, metal: 0xd9aa55, silk: 0xf0efe6 },
        }
    }
}

type P2 = (f64, f64);

/// En leder: midtlinjen og bredden (mm).
pub struct Wire {
    pub pts: Vec<P2>,
    pub w: f64,
}

/// En kobberflate med eget nett, som en lukket kontur.
struct Plane(Vec<P2>);

enum Pad {
    Rect(f64, f64, f64, f64),
    Round(f64, f64, f64),
    /// Loddet gjennomhull: ytre og indre radius.
    Hole(f64, f64, f64, f64),
}

/// Banen forskjøvet `d` til venstre for retningen, med skarpe hjørner.
pub fn offset_path(pts: &[P2], d: f64) -> Vec<P2> {
    let normal = |a: P2, b: P2| {
        let l = (b.0 - a.0).hypot(b.1 - a.1).max(1e-9);
        (-(b.1 - a.1) / l, (b.0 - a.0) / l)
    };
    (0..pts.len())
        .map(|i| {
            let n0 = normal(pts[i.saturating_sub(1).min(pts.len() - 2)], pts[(i.max(1)).min(pts.len() - 1)]);
            let n1 = if i + 1 < pts.len() { normal(pts[i], pts[i + 1]) } else { n0 };
            let m = (n0.0 + n1.0, n0.1 + n1.1);
            let k = 2.0 * d / (m.0 * m.0 + m.1 * m.1).max(0.4);
            (pts[i].0 + m.0 * k, pts[i].1 + m.1 * k)
        })
        .collect()
}

fn bundle(out: &mut Vec<Wire>, pts: &[P2], n: usize, pitch: f64, w: f64) {
    for k in 0..n {
        out.push(Wire { pts: offset_path(pts, (k as f64 - (n as f64 - 1.0) / 2.0) * pitch), w });
    }
}

/// Lengdetilpasning: linjestykket fra `a` til `b` med `n` buktninger til
/// venstre (positiv `amp`) midt på.
fn meander(a: P2, b: P2, amp: f64, n: usize) -> Vec<P2> {
    let len = (b.0 - a.0).hypot(b.1 - a.1);
    let (ux, uy) = ((b.0 - a.0) / len, (b.1 - a.1) / len);
    let at = |t: f64, s: f64| (a.0 + ux * t - uy * s, a.1 + uy * t + ux * s);
    let step = 0.42;
    let start = len / 2.0 - step * (n as f64 * 2.0 - 1.0) / 2.0;
    let chamfer = 0.13 * amp.signum();
    let mut pts = vec![a];
    for i in 0..n {
        let t = start + i as f64 * 2.0 * step;
        pts.extend([at(t, 0.0), at(t, amp - chamfer), at(t + 0.13, amp), at(t + step - 0.13, amp), at(t + step, amp - chamfer), at(t + step, 0.0)]);
    }
    pts.push(b);
    pts
}

/// Lederne på en side.
pub fn wires(back: bool) -> Vec<Wire> {
    let mut v = Vec::with_capacity(420);
    // Minnebussene: tre grupper per brikke, de ytterste med lengdetilpasning.
    for (m, path) in memory().iter().zip(memory_routes()) {
        let diagonal = path.len() == 4;
        for group in [-1.0, 0.0, 1.0] {
            let lane = offset_path(&path, group * 3.1);
            let n = if back { 4 } else { 8 };
            for k in 0..n {
                let offset = (k as f64 - (n as f64 - 1.0) / 2.0) * if back { 0.7 } else { 0.32 };
                let mut pts = offset_path(&lane, offset);
                let edge = if k + 1 == n { 1.0 } else if k == 0 { -1.0 } else { 0.0 };
                if edge != 0.0 && !back && !(group == edge && m.n % 2 == 0) {
                    let i = usize::from(diagonal);
                    let run = (pts[i + 1].0 - pts[i].0).hypot(pts[i + 1].1 - pts[i].1);
                    let count = ((run - 3.0) / 0.84).floor().clamp(2.0, 9.0) as usize;
                    let middle = meander(pts[i], pts[i + 1], edge * 0.34, count);
                    pts.splice(i..=i + 1, middle);
                }
                v.push(Wire { pts, w: 0.15 });
            }
        }
    }
    for (pts, _) in express_routes(back) {
        v.push(Wire { pts, w: 0.2 });
    }
    if back {
        return v;
    }
    for (index, port) in PORTS.iter().enumerate() {
        for pair in [-2.25, -0.75, 0.75, 2.25] {
            let y = (port.y0 + port.y1) / 2.0 + pair;
            for side in [-1.0, 1.0] {
                let (inner, pad) = (y + side * 0.2, y + side * 0.23);
                let cap = if side < 0.0 { 22.6 } else { 24.4 };
                let end = video_end(index);
                v.push(Wire { pts: vec![(14.0, y + side * 0.34), (16.4, y + side * 0.34), (16.6, inner), (21.2, inner), (cap - 0.4, pad)], w: 0.17 });
                v.push(Wire { pts: vec![(cap + 0.4, pad), (25.0, inner), (end, inner)], w: 0.17 });
            }
        }
    }
    // Styringen fra U3 til de åtte effekttrinnene, og fra U5 til de to for minnet.
    for i in 0..8 {
        v.push(Wire { pts: pwm_route(i), w: 0.17 });
    }
    let (ux, uy) = (ICS[2].x, ICS[2].y);
    for (i, x) in [(8usize, ux - 0.75), (9, ux + 0.75)] {
        let y = powerstages()[i].1;
        let bend = if i == 8 { 37.3 } else { 36.7 };
        v.push(Wire { pts: vec![(x, uy + 2.0), (x, uy + 4.4), (bend, uy + 4.4 + (x - bend).abs()), (bend, y - 3.9), (35.4, y - 2.6)], w: 0.17 });
    }
    // Krystallen, og vifte- og lysledningene.
    let (cx, cy) = (CRYSTAL.0, CRYSTAL.1);
    v.push(Wire { pts: vec![(cx - 1.1, cy), (cx - 1.1, cy + 4.6), (cx - 4.4, cy + 7.9)], w: 0.17 });
    v.push(Wire { pts: vec![(cx + 1.1, cy), (cx + 1.1, cy + 5.4), (cx - 2.8, cy + 9.3)], w: 0.17 });
    let (hx, hy) = (HEADERS[0].x, HEADERS[0].y);
    for (offset, drop) in [(0.9, 5.4), (2.7, 6.0)] {
        v.push(Wire { pts: vec![(hx + offset, hy - 1.0), (hx + offset, hy - drop + 0.8), (hx + offset - 0.8, hy - drop), (213.0 + offset, hy - drop)], w: 0.17 });
    }
    bundle(&mut v, &[(HEADERS[1].x - 4.2, 21.0), (246.0, 21.0), (240.0, 27.0), (240.0, 28.0)], 3, 0.5, 0.17);
    // Korte utganger fra kretsene til gjennomføringene.
    for ic in &ICS {
        let count = (ic.w / 1.5).floor() as i32 + 1;
        for k in 0..count {
            let along = (f64::from(k) - f64::from(count - 1) / 2.0) * 1.5;
            for side in [-1.0, 1.0] {
                let y = ic.y + side * ic.h / 2.0;
                v.push(Wire { pts: vec![(ic.x + along, y - side * 0.3), (ic.x + along, y + side * 1.7)], w: 0.15 });
                v.push(Wire { pts: vec![(ic.x + along, y + side * 2.5), (ic.x + along, y + side * 3.6)], w: 0.15 });
                v.push(Wire { pts: vec![(ic.x + along, y + side * 4.4), (ic.x + along, y + side * 5.1)], w: 0.15 });
                let x = ic.x + side * ic.w / 2.0;
                if ic.reference != "U3" || side > 0.0 {
                    v.push(Wire { pts: vec![(x - side * 0.3, ic.y + along), (x + side * 1.7, ic.y + along)], w: 0.15 });
                    v.push(Wire { pts: vec![(x + side * 2.5, ic.y + along), (x + side * 3.4, ic.y + along)], w: 0.15 });
                }
            }
        }
    }
    v
}

/// Midtlinjen i hver minnebuss, fra brikken til GPU-pakken.
pub fn memory_routes() -> Vec<Vec<P2>> {
    memory()
        .iter()
        .map(|m| {
            if m.r {
                let dir = (GPU.cx - m.x).signum();
                let (x0, x1) = (m.x + dir * 5.6, GPU.cx - dir * (GPU.sub / 2.0 - 0.4));
                let shift = (GPU.cy - m.y).signum() * if m.y == GPU.cy { 0.0 } else { 14.5 };
                if shift == 0.0 { vec![(x0, m.y), (x1, m.y)] } else { vec![(x0 - dir * 1.4, m.y), (x0, m.y), (x0 + dir * 14.5, m.y + shift), (x1 + dir * 2.0, m.y + shift)] }
            } else {
                let shift = (GPU.cx - m.x) * 0.5;
                let y0 = m.y - m.h / 2.0;
                vec![(m.x, y0 + 0.6), (m.x, y0 - 1.6), (m.x + shift, y0 - 1.6 - shift.abs()), (m.x + shift, GPU.cy + GPU.sub / 2.0 - 0.6)]
            }
        })
        .collect()
}

/// PCIe-parene: banen til hver leder og gjennomføringen den ender i.
fn express_routes(back: bool) -> Vec<(Vec<P2>, P2)> {
    let mut v = Vec::with_capacity(64);
    for (lane, [left, right]) in lane_pairs(back).into_iter().enumerate() {
        let center = (left + right) / 2.0;
        let bend = 15.4 + (7.5 - lane as f64).abs() * -0.12 + 0.9;
        let shift = ((GPU.cx - center) * 0.27).clamp(-7.4, 7.4);
        let end_x = center + shift;
        // Under minnebrikkene ender parene før kondensatorraden.
        let end_y = if (63.0..81.0).contains(&end_x) || (143.0..161.0).contains(&end_x) { 23.9 } else { 31.2 };
        for side in [-1.0, 1.0] {
            let trunk = center + 0.21 * side;
            let end = trunk + shift;
            let mut pts = vec![(center + 0.5 * side, -0.6), (center + 0.5 * side, 3.8), (trunk, 4.1)];
            if !back {
                let pad = center + 0.7 * side;
                pts.extend([(trunk, 11.4), (pad, 11.9), (pad, 14.1), (trunk, 14.6)]);
            }
            pts.extend([(trunk, bend), (end, bend + shift.abs()), (end, end_y), (end + side * 0.17, end_y + 0.17)]);
            v.push((pts, (end + side * 0.17, end_y + 0.17)));
        }
    }
    v
}

/// Der skjermparene går ned i kortet, etter koblingskondensatorene.
fn video_end(port: usize) -> f64 {
    if port == 4 { 25.3 } else { 28.6 }
}

/// Styresignalet fra U3 til kjernefase `i` (0–7), uten kryssende ledere.
pub fn pwm_route(i: usize) -> Vec<P2> {
    let u3 = &ICS[0];
    let pin = u3.y - 2.45 + [0.0, 0.4, 1.5, 1.9, 3.0, 3.4, 4.5, 4.9][i];
    let x = match i {
        0 => 202.8,
        1 => 202.4,
        _ => 202.4 + (i as f64 - 2.0) * 0.4,
    };
    let (stage, y) = powerstages()[i];
    vec![(u3.x - u3.w / 2.0 + 0.3, pin), (x, pin), (x, y + 3.9), (stage + 3.6, y + 3.9), (stage + 2.7, y + 3.0), (stage + 2.7, y + 2.35)]
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Plane {
    let c = 0.6_f64.min((x1 - x0) / 4.0).min((y1 - y0) / 4.0);
    Plane(vec![(x0 + c, y0), (x1 - c, y0), (x1, y0 + c), (x1, y1 - c), (x1 - c, y1), (x0 + c, y1), (x0, y1 - c), (x0, y0 + c)])
}

/// Strømflatene, hver med egen klaring mot jordflaten.
fn planes(back: bool) -> Vec<Plane> {
    let mut v = Vec::new();
    if back {
        // Kjernespenningen fra fasene inn under GPU-en, og 12 V bak effekttrinnene.
        v.push(Plane(vec![(129.0, 46.0), (146.0, 44.0), (160.0, 9.5), (176.0, 9.5), (176.0, 98.5), (160.0, 98.5), (146.0, 76.0), (129.0, 74.0)]));
        v.push(rect(194.5, 9.0, 219.0, 98.0));
        v.push(Plane(vec![(50.0, 75.0), (60.0, 75.0), (64.0, 71.0), (90.0, 71.0), (90.0, 77.0), (68.0, 82.0), (60.0, 97.0), (50.0, 97.0)]));
        return v;
    }
    v.push(rect(159.6, 8.6, 176.3, 99.4));
    v.push(rect(195.0, 8.8, 201.4, 99.4));
    for (i, ((stage, y), (coil, _, _))) in powerstages().into_iter().zip(chokes()).enumerate() {
        let dir = phase_dir(i);
        let (a, b) = (stage + dir * 1.6, coil - dir * 3.0);
        v.push(rect(a.min(b), y - 3.2, a.max(b), y + 3.2));
    }
    v.push(rect(47.4, 75.2, 60.4, 97.4));
    v.push(rect(24.9 + 0.5, 76.4, 29.4, 96.6));
    v.push(Plane(vec![(206.4, 40.0), (219.0, 40.0), (219.0, 74.6), (260.4, 74.6), (260.4, 79.6), (231.0, 79.6), (226.6, 84.0), (226.6, 97.0), (206.4, 97.0)]));
    for (socket, fuse) in POWER.iter().zip([&INLINE[0], &INLINE[2]]) {
        v.push(Plane(vec![(socket.x0, 108.0), (socket.x0, 97.4), (fuse.x - 2.2, 96.0), (fuse.x - 2.2, 93.0), (fuse.x + 2.2, 93.0), (fuse.x + 2.2, 96.0), (socket.x1, 97.4), (socket.x1, 108.0)]));
        v.push(rect(fuse.x - 2.0, 83.8, fuse.x + 2.0, 90.0));
    }
    // 12 V fra PCIe-sporet, opp til fasene for minnet.
    let slot = INLINE[4].x;
    v.push(rect(slot - 1.9, 0.6, slot + 1.9, 6.0));
    v.push(rect(slot - 1.9, 9.0, slot + 1.9, 15.2));
    v.push(Plane(vec![(slot - 1.9, 18.8), (slot + 1.9, 18.8), (slot + 1.9, 21.8), (47.9, 25.8), (47.9, 68.6), (43.0, 73.5), (29.2, 73.5), (29.2, 76.0), (25.6, 76.0), (25.6, 71.8), (41.6, 71.8), (44.4, 69.0), (44.4, 24.4), (slot - 1.9, 20.6)]));
    // Hjelpespenningen: bryterpunktet mellom U9 og spolen.
    v.push(rect(230.6, 14.4, 234.8, 17.6));
    v.push(rect(238.0, 13.4, 243.2, 18.6));
    v
}

/// Gjennomføringene: midtpunkt og radius.
fn vias(back: bool) -> Vec<(f64, f64, f64)> {
    let mut v = Vec::with_capacity(2600);
    let mut add = |x: f64, y: f64| v.push((x, y, 0.24));
    // Jordsøm langs kantene.
    for i in 0..106 {
        let x = 2.0 + 2.5 * f64::from(i);
        if !(46.0..135.0).contains(&x) {
            add(x, 2.4);
        }
        if x < 222.0 {
            add(x, 108.6);
        }
    }
    for i in 0..36 {
        let y = 5.0 + 2.5 * f64::from(i);
        if (y - 7.0).abs() > 4.5 {
            add(264.6, y);
        }
    }
    for (i, (x, y)) in powerstages().into_iter().enumerate() {
        let dir = phase_dir(i);
        for col in 0..4 {
            for row in 0..5 {
                add(x + (f64::from(col) - 1.5) * 0.85, y + (f64::from(row) - 2.0) * 0.95);
            }
        }
        for row in 0..7 {
            let along = y + (f64::from(row) - 3.0) * 1.05;
            add(x - dir * 7.4, along);
            if i < 8 {
                add(162.0, along);
                add(160.9, along + 0.5);
            } else {
                add(48.6, y + (f64::from(row) - 3.0) * 1.0);
            }
        }
    }
    for (_, end) in express_routes(back) {
        add(end.0, end.1);
    }
    for [left, right] in lane_pairs(back) {
        add((left + right) / 2.0 - 1.35, 6.4);
        add((left + right) / 2.0 + 1.35, 6.4);
        add((left + right) / 2.0 + 1.35, 9.2);
    }
    for (index, port) in PORTS.iter().enumerate() {
        for pair in [-2.25, -0.75, 0.75, 2.25] {
            for side in [-1.0, 1.0] {
                add(video_end(index), (port.y0 + port.y1) / 2.0 + pair + side * 0.24);
            }
        }
        for side in [-1.0, 1.0] {
            for x in [17.6, 19.4] {
                add(x, (port.y0 + port.y1) / 2.0 + side * 3.6);
            }
        }
    }
    for ic in &ICS {
        let count = (ic.w / 1.5).floor() as i32 + 1;
        for k in 0..count {
            let along = (f64::from(k) - f64::from(count - 1) / 2.0) * 1.5;
            for side in [-1.0, 1.0] {
                add(ic.x + along, ic.y + side * (ic.h / 2.0 + 5.2));
                if ic.reference != "U3" || side > 0.0 {
                    add(ic.x + side * (ic.w / 2.0 + 3.6), ic.y + along);
                }
            }
        }
    }
    add(CRYSTAL.0 - 4.5, CRYSTAL.1 + 8.0);
    add(CRYSTAL.0 - 2.9, CRYSTAL.1 + 9.4);
    add(213.8, HEADERS[0].y - 5.4);
    add(215.6, HEADERS[0].y - 6.0);
    // Jordgjennomføringer spredt i flatene, der det ikke er noe annet.
    for i in 0..9 {
        for j in 0..13 {
            let (x, y) = (222.0 + f64::from(i) * 4.6, 36.0 + f64::from(j) * 2.9);
            if !(47.0..58.0).contains(&y) && !(66.0..80.0).contains(&y) {
                add(x + f64::from(j % 2) * 2.3, y);
            }
        }
    }
    if back {
        // Ballgitteret under GPU-en og minnet kommer ut på baksiden.
        for i in 0..45 {
            for j in 0..45 {
                let (dx, dy) = ((f64::from(i) - 22.0) * 0.82, (f64::from(j) - 22.0) * 0.82);
                if (dx.abs() > 13.4 || dy.abs() > 13.4 || (i + j) % 2 == 0) && (i + 2 * j) % 11 != 0 {
                    v.push((GPU.cx + dx, GPU.cy + dy, 0.2));
                }
            }
        }
        for m in memory() {
            for i in 0..14 {
                for j in 0..12 {
                    if (4..8).contains(&j) && (3..11).contains(&i) {
                        continue;
                    }
                    let (a, b) = ((f64::from(i) - 6.5) * 0.86, (f64::from(j) - 5.5) * 0.86);
                    v.push(if m.r { (m.x + b, m.y + a, 0.2) } else { (m.x + a, m.y + b, 0.2) });
                }
            }
        }
    }
    v
}

fn pads(back: bool) -> Vec<Pad> {
    let mut v = Vec::with_capacity(1600);
    let mut two = |s: &Smd| {
        let along = s.w > s.h;
        let length = if along { s.w } else { s.h };
        for side in [-1.0, 1.0] {
            let c = side * (length / 2.0 - length * 0.1);
            let (w, h) = (length * 0.42, if along { s.h } else { s.w } + 0.16);
            v.push(if along { Pad::Rect(s.x + c, s.y, w, h) } else { Pad::Rect(s.x, s.y + c, h, w) });
        }
    };
    if back {
        back_caps().iter().for_each(&mut two);
        for socket in &POWER {
            let cols = socket.pins / 2;
            let pitch = (socket.x1 - socket.x0 - 0.9) / cols as f64;
            for col in 0..cols {
                let x = socket.x0 + 0.45 + pitch * (col as f64 + 0.5);
                v.push(Pad::Hole(x, 101.0, 1.35, 0.6));
                v.push(Pad::Hole(x, 105.5, 1.35, 0.6));
            }
        }
        for header in &HEADERS {
            for offset in [-2.7, -0.9, 0.9, 2.7] {
                v.push(Pad::Hole(header.x + offset, header.y, 0.72, 0.36));
            }
        }
        for port in &PORTS {
            for side in [-1.0, 1.0] {
                for x in [3.0, 11.0] {
                    v.push(Pad::Hole(x, (port.y0 + port.y1) / 2.0 + side * ((port.y1 - port.y0) / 2.0 - 1.2), 0.95, 0.45));
                }
            }
        }
    } else {
        small_parts().iter().for_each(&mut two);
        for c in chokes() {
            for side in [-1.0, 1.0] {
                v.push(Pad::Rect(c.0 + side * 4.7, c.1, 2.7, 7.4));
            }
        }
        for (i, (x, y)) in powerstages().into_iter().enumerate() {
            v.push(Pad::Rect(x, y, 4.4, 5.4));
            for side in [-1.0, 1.0] {
                for k in 0..8 {
                    v.push(Pad::Rect(x + side * 2.75, y + (f64::from(k) - 3.5) * 0.67, 0.85, 0.36));
                }
            }
            let _ = i;
        }
        for c in caps() {
            for side in [-1.0, 1.0] {
                v.push(Pad::Rect(c.0 + side * 3.0, c.1, 1.8, 1.9));
            }
        }
        for i in &INLINE {
            for side in [-1.0, 1.0] {
                v.push(Pad::Rect(i.x, i.y + side * (i.h / 2.0 - 0.5), i.w + 0.5, 1.7));
            }
        }
        for ic in &ICS {
            for (dx, dy, vertical) in ic_pins(ic) {
                let (w, h) = if vertical { (0.3, 0.85) } else { (0.85, 0.3) };
                v.push(Pad::Rect(ic.x + dx, ic.y + dy, w, h));
            }
        }
        let (x, y, s) = AUX_COIL;
        for side in [-1.0, 1.0] {
            v.push(Pad::Rect(x + side * (s / 2.0 - 0.4), y, 1.5, 3.6));
            v.push(Pad::Rect(CRYSTAL.0 + side * 1.1, CRYSTAL.1 + 0.8, 1.2, 1.0));
            v.push(Pad::Rect(CRYSTAL.0 + side * 1.1, CRYSTAL.1 - 0.8, 1.2, 1.0));
        }
        for (x, y, _) in TEST_PADS {
            v.push(Pad::Round(x, y, 1.1));
        }
    }
    for x in finger_xs() {
        let [x0, y0, x1, y1] = finger_rect(x);
        v.push(Pad::Rect((x0 + x1) / 2.0, (y0 + y1) / 2.0, x1 - x0, y1 - y0));
    }
    v
}

/// Beina rundt en krets: plass i forhold til midten, og om de står langs y.
/// BIOS-brikken har bein bare over og under (SOIC-8).
pub fn ic_pins(ic: &Ic) -> Vec<(f64, f64, bool)> {
    let mut v = Vec::new();
    let soic = ic.reference == "U12";
    let pitch = if soic { 1.27 } else { 0.5 };
    let count = if soic { 4 } else { ((ic.w - 0.8) / pitch).floor() as i32 + 1 };
    let reach = if soic { 0.35 } else { 0.0 };
    for k in 0..count {
        let along = (f64::from(k) - f64::from(count - 1) / 2.0) * pitch;
        for side in [-1.0, 1.0] {
            v.push((along, side * (ic.h / 2.0 + reach), true));
            if !soic {
                v.push((side * ic.w / 2.0, along, false));
            }
        }
    }
    v
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layer {
    /// Ledere i loddemasken.
    Trace,
    /// Bart, forgylt metall.
    Metal,
    Silk,
    /// 0 hull, 0,5 bar loddemaske, 1 kobberflate under masken.
    Pour,
}

fn path(g: &Context, pts: &[P2]) {
    for (i, (x, y)) in pts.iter().enumerate() {
        if i == 0 {
            g.move_to(*x, *y);
        } else {
            g.line_to(*x, *y);
        }
    }
}

fn rectangle(g: &Context, x: f64, y: f64, w: f64, h: f64) {
    g.rectangle(x - w / 2.0, y - h / 2.0, w, h);
}

/// Én kanal av en side, i kortets millimeter (kalleren har satt matrisen).
fn paint(g: &Context, layer: Layer, back: bool) {
    g.set_line_join(cairo::LineJoin::Round);
    g.set_line_cap(cairo::LineCap::Round);
    match layer {
        Layer::Trace => {
            g.set_source_rgba(0.0, 0.0, 0.0, 1.0);
            for w in wires(back) {
                g.set_line_width(w.w);
                path(g, &w.pts);
                let _ = g.stroke();
            }
            for (x, y, r) in vias(back) {
                circle(g, x, y, r + 0.03);
            }
        }
        Layer::Metal => {
            g.set_source_rgba(0.0, 0.0, 0.0, 1.0);
            for pad in pads(back) {
                match pad {
                    Pad::Rect(x, y, w, h) => {
                        rectangle(g, x, y, w, h);
                        let _ = g.fill();
                    }
                    Pad::Round(x, y, r) | Pad::Hole(x, y, r, _) => circle(g, x, y, r),
                }
            }
            for (i, (x, y)) in HOLES.into_iter().enumerate() {
                circle(g, x, y, 3.1);
                let _ = i;
            }
        }
        Layer::Silk => silk(g, back),
        Layer::Pour => {
            g.set_operator(cairo::Operator::Source);
            let level = |v: f64| g.set_source_rgba(0.0, 0.0, 0.0, v);
            level(0.5);
            let _ = g.paint();
            level(1.0);
            g.rectangle(1.1, 1.1, PCB.1 - 2.2, PCB.3 - 2.2);
            let _ = g.fill();
            for Plane(pts) in planes(back) {
                path(g, &pts);
                g.close_path();
                level(0.5);
                g.set_line_width(0.7);
                let _ = g.stroke_preserve();
                level(1.0);
                let _ = g.fill();
            }
            level(0.5);
            // Klaring rundt hver leder, og ingen flate under de tette bussene.
            for w in wires(back) {
                g.set_line_width(w.w + 0.42);
                path(g, &w.pts);
                let _ = g.stroke();
            }
            if !back {
                rectangle(g, GPU.cx, GPU.cy, GPU.sub + 1.0, GPU.sub + 1.0);
                let _ = g.fill();
            }
            // Hull: gjennomføringer (dekket av maske, så bare en grop), skruer og loddede bein.
            for (x, y, r) in vias(back) {
                level(0.12);
                circle(g, x, y, r * 0.42);
            }
            level(0.0);
            for (x, y) in HOLES {
                circle(g, x, y, 1.6);
                for i in 0..8 {
                    let a = f64::from(i) / 8.0 * TAU;
                    circle(g, x + a.cos() * 2.4, y + a.sin() * 2.4, 0.2);
                }
            }
            for pad in pads(back) {
                if let Pad::Hole(x, y, _, r) = pad {
                    circle(g, x, y, r);
                }
            }
        }
    }
}

// ---------------------------------------------------------------- silketrykket

struct Silk<'a> {
    g: &'a Context,
    back: bool,
}

impl Silk<'_> {
    fn text(&self, s: &str, x: f64, y: f64, size: f64, align: f64, rot: f64) {
        self.font(s, x, y, size, align, rot, MONO);
    }

    #[allow(clippy::too_many_arguments)]
    fn font(&self, s: &str, x: f64, y: f64, size: f64, align: f64, rot: f64, family: &str) {
        let _ = self.g.save();
        self.g.translate(x, y);
        self.g.scale(if self.back { -1.0 } else { 1.0 }, -1.0);
        self.g.rotate(rot);
        text_at(self.g, s, 0.0, 0.0, size, family, true, align);
        let _ = self.g.restore();
    }

    fn frame(&self, x: f64, y: f64, w: f64, h: f64) {
        self.g.set_line_width(0.15);
        rectangle(self.g, x, y, w, h);
        let _ = self.g.stroke();
    }

    fn corners(&self, x: f64, y: f64, w: f64, h: f64, l: f64) {
        self.g.set_line_width(0.15);
        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let (cx, cy) = (x + sx * w / 2.0, y + sy * h / 2.0);
            path(self.g, &[(cx - sx * l, cy), (cx, cy), (cx, cy - sy * l)]);
        }
        let _ = self.g.stroke();
    }
}

fn silk(g: &Context, back: bool) {
    let s = Silk { g, back };
    g.set_source_rgba(0.0, 0.0, 0.0, 1.0);
    if back {
        s.corners(GPU.cx, GPU.cy, 37.6, 37.6, 3.0);
        s.text("U1", GPU.cx - 20.4, GPU.cy + 17.4, 2.0, 1.0, 0.0);
        for m in memory() {
            s.corners(m.x, m.y, m.w + 0.8, m.h + 0.8, 1.6);
        }
        for h in &HEADERS {
            s.text(h.reference, h.x - 5.4, h.y, 1.6, 0.0, 0.0);
        }
        for (k, p) in POWER.iter().enumerate() {
            s.text(if k == 0 { "J2 +12V" } else { "J3 +12V" }, (p.x0 + p.x1) / 2.0, 97.0, 1.7, 0.5, 0.0);
        }
        // Etikett, og hva dette er.
        g.set_line_width(0.25);
        rectangle(g, 236.0, 60.0, 40.0, 17.0);
        let _ = g.stroke();
        let mut r = Rng::new(4321);
        let mut x = 219.0;
        while x < 252.0 {
            let w = 0.25 + r.next() * 0.7;
            g.rectangle(x, 60.0, w, 6.4);
            let _ = g.fill();
            x += w + 0.25 + r.next() * 0.6;
        }
        s.text("ILLUSTRATED MODEL", 236.0, 57.4, 2.0, 0.5, 0.0);
        s.text("NOT A MEASURED PCB", 236.0, 54.4, 1.7, 0.5, 0.0);
        s.font("AR-2080 · REV B", 36.0, 56.0, 2.6, 0.5, 0.0, SANS);
        return;
    }
    s.frame(GPU.cx, GPU.cy, GPU.sub + 1.4, GPU.sub + 1.4);
    circle(g, GPU.cx - GPU.sub / 2.0 - 1.4, GPU.cy + GPU.sub / 2.0 + 0.6, 0.4);
    s.text("U1", GPU.cx - GPU.sub / 2.0 - 0.6, GPU.cy - GPU.sub / 2.0 - 2.0, 2.2, 0.0, 0.0);
    for m in memory() {
        s.corners(m.x, m.y, m.w + 1.2, m.h + 1.2, 1.8);
        circle(g, m.x - m.w / 2.0 - 0.9, m.y + m.h / 2.0 + 0.9, 0.38);
        let out = (m.x - GPU.cx).signum();
        if m.r {
            s.text(&format!("M{}", m.n), m.x + out * (m.w / 2.0 + 3.6), m.y, 1.7, 0.5, 0.0);
        } else {
            s.text(&format!("M{}", m.n), m.x + out * (m.w / 2.0 + 4.2), m.y, 1.7, 0.5, 0.0);
        }
    }
    for (x, y, name) in chokes() {
        s.frame(x, y, 11.9, 10.4);
        s.text(&name, x + if x > 100.0 { -7.7 } else { 7.6 }, y + 4.2, 1.5, 0.5, 0.0);
    }
    for (i, (x, y)) in powerstages().into_iter().enumerate() {
        s.corners(x, y, 6.9, 6.7, 1.3);
        circle(g, x - 3.8, y + 3.7, 0.28);
        s.text(&format!("Q{}", i + 1), x - phase_dir(i) * 5.6, y + 4.6, 1.4, 0.5, 0.0);
    }
    for (i, (x, y, r, _)) in caps().into_iter().enumerate() {
        g.set_line_width(0.15);
        g.new_sub_path();
        g.arc(x, y, r + 0.65, 0.0, TAU);
        let _ = g.stroke();
        // Minussiden er fylt.
        g.arc(x, y, r + 0.65, PI * 0.72, PI * 1.28);
        g.close_path();
        let _ = g.fill();
        s.text(&format!("C{}", i + 1), x, y + r + 1.7, 1.3, 0.5, 0.0);
    }
    for i in &INLINE {
        s.corners(i.x, i.y, i.w + 1.2, i.h + 1.6, 1.0);
        s.text(i.reference, i.x + i.w / 2.0 + 1.2, i.y, 1.5, 0.0, 0.0);
    }
    for ic in &ICS {
        s.corners(ic.x, ic.y, ic.w + 1.3, ic.h + 1.3, 0.9);
        circle(g, ic.x - ic.w / 2.0 - 0.9, ic.y + ic.h / 2.0 + 0.9, 0.24);
        s.text(ic.reference, ic.x + ic.w / 2.0 + 1.1, ic.y + ic.h / 2.0 + 1.5, 1.35, 0.0, 0.0);
    }
    s.frame(AUX_COIL.0, AUX_COIL.1, AUX_COIL.2 + 1.0, AUX_COIL.2 + 0.8);
    s.text("L11", AUX_COIL.0, AUX_COIL.1 + 4.0, 1.4, 0.5, 0.0);
    s.corners(CRYSTAL.0, CRYSTAL.1, CRYSTAL.2 + 0.9, CRYSTAL.3 + 0.9, 0.7);
    s.text("Y1", CRYSTAL.0 + 3.0, CRYSTAL.1, 1.4, 0.0, 0.0);
    for (x, y, net) in TEST_PADS {
        g.set_line_width(0.17);
        g.new_sub_path();
        g.arc(x, y, 1.55, 0.0, TAU);
        let _ = g.stroke();
        s.text(net, x, y - 2.9, 1.5, 0.5, 0.0);
    }
    for p in &POWER {
        let x = (p.x0 + p.x1) / 2.0;
        s.frame(x, (p.y0 + 111.0) / 2.0, p.x1 - p.x0 + 1.2, 111.0 - p.y0 + 0.6);
        s.text(p.reference, p.x0 + 1.4, p.y0 - 1.9, 1.7, 0.5, 0.0);
        s.text(p.label, p.x1 - 0.4, p.y0 - 1.9, 1.7, 1.0, 0.0);
    }
    for h in &HEADERS {
        s.frame(h.x, h.y, h.w + 1.0, h.h + 1.0);
        s.text(h.reference, h.x - h.w / 2.0 - 1.0, h.y + 0.9, 1.5, 1.0, 0.0);
        s.text(h.label, h.x - h.w / 2.0 - 1.0, h.y - 0.9, 1.5, 1.0, 0.0);
    }
    for (i, p) in PORTS.iter().enumerate() {
        s.text(&format!("J{} {}", 11 + i, p.label), 17.4, (p.y0 + p.y1) / 2.0 + 0.0, 1.35, 0.5, -PI / 2.0);
    }
    s.text("VCORE  1-8", 180.0, 102.6, 2.0, 0.5, 0.0);
    s.text("VDDQ  9-10", 44.0, 99.6, 1.8, 0.5, 0.0);
    s.font("AR-2080 · REV B", 246.0, 54.2, 2.6, 0.5, 0.0, SANS);
    s.text("ILLUSTRATED MODEL", 246.0, 50.4, 1.7, 0.5, 0.0);
    s.text("J1  PCIe x16", 142.0, 3.6, 1.6, 0.0, 0.0);
    s.text("1", FINGERS.tab_a.0 + 1.6, 1.5, 1.2, 0.5, 0.0);
    s.text("82", FINGERS.tab_b.1 - 1.6, 1.5, 1.2, 0.5, 0.0);
}

// ---------------------------------------------------------------- bildene

/// De fire kanalene for et utsnitt: (metall, leder, silketrykk, flate) per
/// piksel, øverste rad først.
pub struct Maps {
    pub w: i32,
    pub h: i32,
    pub rgba: Vec<u8>,
}

/// Tegner en side med `matrix` fra millimeter til piksler.
pub fn maps(w: i32, h: i32, matrix: cairo::Matrix, back: bool) -> Option<Maps> {
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for (channel, layer) in [Layer::Trace, Layer::Metal, Layer::Silk, Layer::Pour].into_iter().enumerate() {
        let surface = ImageSurface::create(Format::A8, w, h).ok()?;
        {
            let g = Context::new(&surface).ok()?;
            g.set_matrix(matrix);
            paint(&g, layer, back);
        }
        surface.flush();
        let stride = surface.stride() as usize;
        let data = surface.take_data().ok()?;
        for (row, line) in rgba.chunks_exact_mut(w as usize * 4).enumerate() {
            for (px, v) in line.chunks_exact_mut(4).zip(&data[row * stride..]) {
                px[channel] = *v;
            }
        }
    }
    Some(Maps { w, h, rgba })
}

/// Matrisen som legger hele kortet (med kontaktfingrene) i `w` × `h`.
/// Baksiden er speilvendt i x, slik den ses bakfra.
pub fn full_matrix(w: f64, h: f64, back: bool) -> cairo::Matrix {
    let (sx, sy) = (w / (PCB_TEX.x1 - PCB_TEX.x0), h / (PCB_TEX.y1 - PCB_TEX.y0));
    if back { cairo::Matrix::new(-sx, 0.0, 0.0, -sy, w, PCB_TEX.y1 * sy) } else { cairo::Matrix::new(sx, 0.0, 0.0, -sy, 0.0, PCB_TEX.y1 * sy) }
}

/// Teksturen for en side, vendt med v opp.
pub fn image(back: bool) -> Image {
    let m = maps(TEX_W, TEX_H, full_matrix(TEX_W as f64, TEX_H as f64, back), back).unwrap_or(Maps { w: 1, h: 1, rgba: vec![0, 0, 0, 128] });
    let row = m.w as usize * 4;
    let mut rgba = Vec::with_capacity(m.rgba.len());
    m.rgba.chunks_exact(row).rev().for_each(|line| rgba.extend_from_slice(line));
    Image { tex: if back { Tex::PcbBack } else { Tex::PcbFront }, w: m.w, h: m.h, rgba, repeat: false }
}

/// Driverkortet i viftemotoren: samme fire kanaler, sentrum i akselen.
pub fn motor_image() -> Image {
    let n = 1024;
    let m = motor_maps(n, cairo::Matrix::new(f64::from(n) / 2.0 / MOTOR_R, 0.0, 0.0, -f64::from(n) / 2.0 / MOTOR_R, f64::from(n) / 2.0, f64::from(n) / 2.0)).unwrap_or(Maps { w: 1, h: 1, rgba: vec![0, 0, 0, 128] });
    let mut rgba = Vec::with_capacity(m.rgba.len());
    m.rgba.chunks_exact(m.w as usize * 4).rev().for_each(|line| rgba.extend_from_slice(line));
    Image { tex: Tex::Motor, w: m.w, h: m.h, rgba, repeat: false }
}

const MOTOR_R: f64 = crate::board::motor::PCB_R.1;

/// Endepunktet til viklingen på pol `i`, på driverkortet.
fn motor_pad(i: usize) -> P2 {
    let a = crate::board::motor::pole_angle(i) + 0.3;
    (a.cos() * 17.6, a.sin() * 17.6)
}

fn motor_maps(n: i32, matrix: cairo::Matrix) -> Option<Maps> {
    use crate::board::motor as mo;
    let (dx, dy, ds) = mo::DRIVER;
    let arc = |r: f64, a0: f64, a1: f64| -> Vec<P2> {
        let steps = ((a1 - a0).abs() * 12.0).ceil().max(2.0) as usize;
        (0..=steps).map(|k| a0 + (a1 - a0) * k as f64 / steps as f64).map(|a| (a.cos() * r, a.sin() * r)).collect()
    };
    // Tre faser i hver sin ring fra driveren til de to polene de mater.
    let mut wires: Vec<Wire> = Vec::new();
    for phase in 0..3usize {
        let r = 7.2 + phase as f64 * 1.5;
        let start = -PI / 2.0 + (phase as f64 - 1.0) * 0.12;
        for pole in [phase, phase + 3] {
            let (px, py) = motor_pad(pole);
            let a = py.atan2(px);
            let a = if a < start { a + TAU } else { a };
            let mut pts = vec![(dx + (phase as f64 - 1.0) * 1.2, dy + ds / 2.0)];
            // Korteste vei rundt.
            pts.extend(if a - start > PI { arc(r, start, a - TAU) } else { arc(r, start, a) });
            pts.push((px, py));
            wires.push(Wire { pts, w: 0.8 });
        }
    }
    for (k, (x, _)) in mo::WIRES.into_iter().enumerate().skip(2) {
        let a0 = mo::WIRE_Y.atan2(x);
        let r = 19.0 + (k as f64 - 2.0) * 0.6;
        let mut pts = vec![(x, mo::WIRE_Y)];
        pts.extend(arc(r, a0, -PI / 2.0 + 0.14 + (k as f64 - 2.0) * 0.06));
        pts.push((dx + 1.0 + (k as f64 - 2.0) * 0.6, dy - ds / 2.0));
        wires.push(Wire { pts, w: 0.24 });
    }
    wires.push(Wire { pts: vec![(mo::HALL.0, mo::HALL.1 - 1.0), (mo::HALL.0 + 1.4, mo::HALL.1 - 2.4), (15.6, 8.2)].into_iter().chain(arc(17.4, 0.42, -PI / 2.0 + 0.24)).chain([(dx + ds / 2.0, dy + 0.4)]).collect(), w: 0.24 });
    let mut rgba = vec![0u8; (n * n * 4) as usize];
    for channel in 0..4 {
        let surface = ImageSurface::create(Format::A8, n, n).ok()?;
        {
            let g = Context::new(&surface).ok()?;
            g.set_matrix(matrix);
            g.set_line_join(cairo::LineJoin::Round);
            g.set_line_cap(cairo::LineCap::Round);
            g.set_source_rgba(0.0, 0.0, 0.0, 1.0);
            match channel {
                0 => {
                    for w in &wires {
                        g.set_line_width(w.w);
                        path(&g, &w.pts);
                        let _ = g.stroke();
                    }
                }
                1 => {
                    for i in 0..mo::POLES {
                        let (x, y) = motor_pad(i);
                        circle(&g, x, y, 0.95);
                    }
                    for (x, _) in mo::WIRES {
                        circle(&g, x, mo::WIRE_Y, 1.0);
                    }
                    for (x, y) in mo::CAPS {
                        for side in [-1.0, 1.0] {
                            rectangle(&g, x + side * 0.75, y, 0.8, 0.95);
                            let _ = g.fill();
                        }
                    }
                    for k in 0..6 {
                        let along = (f64::from(k) - 2.5) * 0.6;
                        for side in [-1.0, 1.0] {
                            rectangle(&g, dx + side * (ds / 2.0 + 0.1), dy + along, 0.9, 0.32);
                            rectangle(&g, dx + along, dy + side * (ds / 2.0 + 0.1), 0.32, 0.9);
                        }
                        let _ = g.fill();
                    }
                    g.set_line_width(0.5);
                    g.new_sub_path();
                    g.arc(0.0, 0.0, mo::PCB_R.0 + 0.5, 0.0, TAU);
                    let _ = g.stroke();
                }
                2 => {
                    let s = Silk { g: &g, back: false };
                    s.text("U20", dx - 3.2, dy + 2.6, 1.3, 1.0, 0.0);
                    s.corners(dx, dy, ds + 1.6, ds + 1.6, 0.9);
                    s.text("H1", mo::HALL.0 + 2.6, mo::HALL.1 - 1.4, 1.2, 0.0, 0.0);
                    s.frame(mo::HALL.0, mo::HALL.1, 3.6, 2.6);
                    for (x, name) in mo::WIRES {
                        s.text(name, x, mo::WIRE_Y - 1.9, 0.85, 0.5, 0.0);
                    }
                    for i in 0..mo::POLES {
                        let a = mo::pole_angle(i) + 0.42;
                        s.text(["U", "V", "W"][i % 3], a.cos() * 17.8, a.sin() * 17.8, 1.4, 0.5, 0.0);
                    }
                    g.set_line_width(0.15);
                    g.new_sub_path();
                    g.arc(0.0, 0.0, mo::PCB_R.1 - 0.5, 0.0, TAU);
                    let _ = g.stroke();
                }
                _ => {
                    g.set_operator(cairo::Operator::Source);
                    let _ = g.paint();
                    g.set_source_rgba(0.0, 0.0, 0.0, 0.5);
                    for w in &wires {
                        g.set_line_width(w.w + 0.5);
                        path(&g, &w.pts);
                        let _ = g.stroke();
                    }
                }
            }
        }
        surface.flush();
        let stride = surface.stride() as usize;
        let data = surface.take_data().ok()?;
        for (row, line) in rgba.chunks_exact_mut(n as usize * 4).enumerate() {
            for (px, v) in line.chunks_exact_mut(4).zip(&data[row * stride..]) {
                px[channel] = *v;
            }
        }
    }
    Some(Maps { w: n, h: n, rgba })
}

/// Fargene for 2D (BGRA, ugjennomsiktig), med samme regler som skyggeleggeren.
pub fn compose(maps: &Maps, mask: Mask) -> Vec<u8> {
    let p = mask.palette();
    let split = |c: u32| [(c & 255) as f32, ((c >> 8) & 255) as f32, ((c >> 16) & 255) as f32];
    let (base, pour, trace, metal, ink) = (split(p.mask), split(p.pour), split(p.trace), split(p.metal), split(p.silk));
    let mut out = Vec::with_capacity(maps.rgba.len());
    for px in maps.rgba.chunks_exact(4) {
        let [t, m, s, a] = [px[0], px[1], px[2], px[3]].map(|v| f32::from(v) / 255.0);
        let hole = (1.0 - a * 2.0).clamp(0.0, 1.0);
        let plane = (a * 2.0 - 1.0).clamp(0.0, 1.0);
        for k in 0..3 {
            let mut c = base[k] + (pour[k] - base[k]) * plane;
            c += (trace[k] - c) * t;
            c += (metal[k] - c) * m;
            c += (ink[k] - c) * s * 0.92;
            c += (3.0 - c) * hole;
            out.push(c as u8);
        }
        out.push(255);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallelle_ledere_holder_avstanden() {
        let center = [(0.0, 0.0), (10.0, 0.0), (20.0, 10.0), (30.0, 10.0)];
        let side = offset_path(&center, 0.5);
        // Avstanden fra hvert linjestykke til det forskjøvne er 0,5 mm.
        for (a, b) in center.windows(2).zip(side.windows(2)) {
            let (dx, dy) = (a[1].0 - a[0].0, a[1].1 - a[0].1);
            let l = dx.hypot(dy);
            for p in b {
                let d = ((p.0 - a[0].0) * -dy + (p.1 - a[0].1) * dx) / l;
                assert!((d - 0.5).abs() < 1e-9, "{d}");
            }
        }
    }

    #[test]
    fn styringen_til_fasene_krysser_ikke() {
        let routes: Vec<_> = (0..8).map(pwm_route).collect();
        let cross = |a: P2, b: P2, c: P2, d: P2| {
            let o = |p: P2, q: P2, r: P2| (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0);
            o(a, b, c) * o(a, b, d) < -1e-9 && o(c, d, a) * o(c, d, b) < -1e-9
        };
        for (i, a) in routes.iter().enumerate() {
            for (j, b) in routes.iter().enumerate().skip(i + 1) {
                for p in a.windows(2) {
                    for q in b.windows(2) {
                        assert!(!cross(p[0], p[1], q[0], q[1]), "PWM{} og PWM{}", i + 1, j + 1);
                    }
                }
            }
        }
    }

    #[test]
    fn begge_sidene_har_alle_kanalene() {
        for back in [false, true] {
            let m = maps(1068, 480, full_matrix(1068.0, 480.0, back), back).unwrap();
            for channel in 0..3 {
                let on = m.rgba.chunks_exact(4).filter(|p| p[channel] > 128).count();
                assert!(on > 400, "kanal {channel}, bakside {back}: {on}");
            }
            assert!(m.rgba.chunks_exact(4).any(|p| p[3] < 20));
            assert!(m.rgba.chunks_exact(4).any(|p| p[3] > 240));
            assert_ne!(compose(&m, Mask::Black), compose(&m, Mask::Green));
        }
    }
}
