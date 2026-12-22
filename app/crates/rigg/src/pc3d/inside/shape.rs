//! Smådelene i 3D: ett lite byggverk for hver [`Look`], satt sammen etter
//! plantegningen. Deler med samme navn og samme løft blir ett nett.

use super::super::layout::{self, Layer};
use super::super::model::{self, M, Model, bezier, cube, face_z, fan_frame, fan_rotor, mat, round, screw, shift, square_ring, tube, v3, wall_x, wall_y};
use super::super::tags::{self, mark_uv};
use super::super::textures::region_uv;
use super::super::{Comp, Config, Sub};
use super::{HEAD, Inside, Look, PIVOT, PLATTER, Part};
use crate::lys3d::mesh::{MeshBuilder, UvRect};
use glam::{Mat4, Vec3};
use std::f64::consts::{PI, TAU};

/// Plassen til en smådel i komponentens egne mål: y opp, origo midt i.
#[derive(Clone, Copy)]
struct At {
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
    z0: f64,
    z1: f64,
}

impl At {
    fn new(p: &Part, w: f64, h: f64) -> At {
        At { x0: p.r.x - w / 2.0, x1: p.r.x + p.r.w - w / 2.0, y0: h / 2.0 - p.r.y - p.r.h, y1: h / 2.0 - p.r.y, z0: p.z.0, z1: p.z.1 }
    }
    fn cx(&self) -> f64 {
        (self.x0 + self.x1) / 2.0
    }
    fn cy(&self) -> f64 {
        (self.y0 + self.y1) / 2.0
    }
    fn w(&self) -> f64 {
        self.x1 - self.x0
    }
    fn h(&self) -> f64 {
        self.y1 - self.y0
    }
    fn r(&self) -> f64 {
        self.w().min(self.h()) / 2.0
    }
    /// Krympet i planet, med egne høyder.
    fn inset(&self, d: f64, z0: f64, z1: f64) -> ([f64; 3], [f64; 3]) {
        ([self.x0 + d, self.y0 + d, z0], [self.x1 - d, self.y1 - d, z1])
    }
}

/// Innsiden som en egen modell. Bitene ligger i komponentens egne mål, og
/// løftene er `Layer::Lift`.
pub fn build(k: &Inside, cfg: &Config) -> Model {
    // Bare de store innsidene er verdt å dele på flere tråder.
    let mut m = if matches!(k.target.comp, Comp::Board | Comp::Psu) {
        Model::shared(cfg.form, |m| recipe(m, k, cfg))
    } else {
        let mut m = Model::new(cfg.form);
        recipe(&mut m, k, cfg);
        m
    };
    m.lifts.clone_from(&k.lifts);
    m
}

fn recipe(m: &mut Model, k: &Inside, cfg: &Config) {
    if k.target.comp == Comp::Board {
        from_board(m, k, cfg);
    }
    let mut done: Vec<(Sub, u8)> = Vec::new();
    let mut rotor = None;
    for p in &k.parts {
        match p.look {
            Look::Board(_) => continue,
            Look::Fan(size, spin) => {
                let a = At::new(p, k.w, k.h);
                let standing = p.r.w < p.r.h * 0.6;
                let mut at = shift(a.cx(), a.cy(), (a.z0 + a.z1) / 2.0);
                if standing {
                    // Luften går mot venstre, inn i lamellene.
                    at *= Mat4::from_cols(glam::Vec4::Z, glam::Vec4::Y, glam::Vec4::NEG_X, glam::Vec4::W);
                } else if k.target.comp == Comp::Psu {
                    // Viften i strømforsyningen blåser ned.
                    at *= Mat4::from_rotation_x(std::f32::consts::PI);
                }
                let frame = m.mesh(|b| fan_frame(b, size));
                let ro = *rotor.get_or_insert_with(|| m.mesh(fan_rotor));
                part(m, k, p, frame, at);
                let s = (size / 120.0) as f32;
                part(m, k, p, ro, at * Mat4::from_scale(Vec3::new(s, s, 1.0))).spin = spin as f32;
                continue;
            }
            Look::Rotor(spin) => {
                let a = At::new(p, k.w, k.h);
                let ro = *rotor.get_or_insert_with(|| m.mesh(fan_rotor));
                let s = (a.r() / 55.0) as f32;
                let at = shift(a.cx(), a.cy(), (a.z0 + a.z1) / 2.0) * Mat4::from_rotation_x(std::f32::consts::PI) * Mat4::from_scale(Vec3::new(s, s, 0.72));
                part(m, k, p, ro, at).spin = spin as f32;
                continue;
            }
            _ => {}
        }
        if done.contains(&(p.sub, p.lift)) {
            continue;
        }
        done.push((p.sub, p.lift));
        let mesh = m.mesh(|b| {
            for q in k.parts.iter().filter(|q| q.sub == p.sub && q.lift == p.lift) {
                shape(b, q.look, &At::new(q, k.w, k.h), k, cfg);
            }
        });
        part(m, k, p, mesh, Mat4::IDENTITY);
    }
}

fn part<'a>(m: &'a mut Model, k: &Inside, p: &Part, mesh: usize, at: Mat4) -> &'a mut model::Piece {
    let q = m.put(k.target.comp, Layer::Lift(p.lift), mesh, at);
    (q.unit, q.sub) = (k.target.unit, Some(p.sub));
    q
}

/// Hovedkortet er alt bygd i detalj i den store modellen: de samme bitene
/// brukes, og kjølerne, minnet og diskene blir løft.
fn from_board(m: &mut Model, k: &Inside, cfg: &Config) {
    let c = m.case.clone();
    model::mainboard(m, cfg);
    model::processor(m);
    model::memory(m, cfg);
    model::m2_drives(m, cfg);
    let center = v3(c.at(c.board.w / 2.0, c.board.h / 2.0, 0.0));
    let back = Mat4::from_translation(-center);
    // Biter med samme navn følger hvert sitt løft i den rekkefølgen de er tegnet.
    let mut seen: Vec<(Sub, usize)> = Vec::new();
    for p in &mut m.pieces {
        let Some(sub) = p.sub else { continue };
        let i = match seen.iter_mut().find(|s| s.0 == sub) {
            Some(s) => { s.1 += 1; s.1 }
            None => { seen.push((sub, 0)); 0 }
        };
        let lifts: Vec<u8> = k.parts.iter().filter(|q| q.sub == sub && q.lift > 0).map(|q| q.lift).collect();
        p.layer = Layer::Lift(lifts.get(i).copied().unwrap_or(0));
        p.at = back * p.at;
        (p.comp, p.unit) = (Comp::Board, 0);
    }
    // De to VRM-kjølerne er ett nett i den store modellen; her løftes de hver
    // sin vei.
    if let Some(i) = m.pieces.iter().position(|p| p.sub == Some(Sub::VrmSink)) {
        let at = m.pieces[i].at;
        m.pieces.remove(i);
        let sinks: Vec<&Part> = k.parts.iter().filter(|q| q.sub == Sub::VrmSink).collect();
        for (n, q) in sinks.into_iter().enumerate() {
            let mesh = m.mesh(|b| b.with(shift(c.bx, c.by, c.bz), |b| model::carbon_sink(b, &q.r, n == 0)));
            part(m, k, q, mesh, at);
        }
    }
}

// ---------------------------------------------------------------- formene

/// En lukket ring av punkter.
fn ring_of(n: usize, f: impl Fn(f64) -> Vec3) -> Vec<Vec3> {
    (0..=n).map(|i| f(i as f64 / n as f64 * TAU)).collect()
}

/// Merket rundt en sylinder, sett forfra (−y).
#[allow(clippy::too_many_arguments)]
fn wrap(b: &mut MeshBuilder, m: M, cx: f64, cy: f64, r: f64, half: f64, z: (f64, f64), uv: UvRect) {
    mat(b, m);
    const N: usize = 12;
    let first = b.count();
    for i in 0..=N {
        let t = i as f64 / N as f64;
        let a = -PI / 2.0 - half + 2.0 * half * t;
        let (s, c) = a.sin_cos();
        let u = uv[0] + (uv[2] - uv[0]) * t as f32;
        b.vert([cx + c * r, cy + s * r, z.0], [c, s, 0.0], Some([u, uv[1]]));
        b.vert([cx + c * r, cy + s * r, z.1], [c, s, 0.0], Some([u, uv[3]]));
    }
    for i in 0..N as u32 {
        let a = first + i * 2;
        b.add_quad_oriented(a, a + 2, a + 3, a + 1);
    }
}

fn ic(b: &mut MeshBuilder, p: &At, name: &str) {
    round(b, M::Chip, [p.x0, p.y0, p.z0], [p.x1, p.y1, p.z1], 0.25);
    let d = p.w().min(p.h()) * 0.08;
    face_z(b, M::Tag, p.x0 + d, p.y0 + d, p.x1 - d, p.y1 - d, p.z1 + 0.04, Some(mark_uv(name)));
}

/// Vridd kobbertråd rundt en ring som ligger flatt.
fn toroid(b: &mut MeshBuilder, p: &At) {
    let (z, t) = ((p.z0 + p.z1) / 2.0, (p.z1 - p.z0) / 2.0);
    let ro = p.r();
    let big = ro * 0.64;
    let half = ro - big;
    mat(b, M::Ferrite);
    b.with(shift(p.cx(), p.cy(), z), |b| {
        b.tube(0.0, 0.0, big + half * 0.72, big - half * 0.72, -t * 0.74, t * 0.74, 40);
        // Viklingen: en spiral rundt ringen, med en åpning der endene går ned.
        mat(b, M::Winding);
        let turns = (big * 1.15).round().clamp(12.0, 26.0);
        let wire = (big * 2.0 * PI * 0.86 / turns / 2.15).min(1.5);
        let steps = (turns * 9.0) as usize;
        let pts: Vec<Vec3> = (0..=steps)
            .map(|i| {
                let u = i as f64 / steps as f64;
                let a = -PI / 2.0 + 0.42 + u * (TAU - 0.84);
                let w = u * turns * TAU;
                // Tråden følger det firkantede tverrsnittet.
                let sq = |v: f64| v.signum() * v.abs().powf(0.55);
                let (dr, dz) = (sq(w.cos()) * (half - wire), sq(w.sin()) * (t - wire));
                Vec3::new((a.cos() * (big + dr)) as f32, (a.sin() * (big + dr)) as f32, dz as f32)
            })
            .collect();
        tube(b, &pts, wire as f32, 6);
        for s in [-1.0, 1.0] {
            let x = s * big * 0.4;
            let y = -big * 0.94;
            tube(b, &[Vec3::new(x as f32, y as f32, 0.0), Vec3::new((x * 1.05) as f32, (y - half * 0.7) as f32, (-t * 0.4) as f32), Vec3::new((x * 1.05) as f32, (y - half * 0.7) as f32, (-z) as f32)], wire as f32, 6);
        }
        // En klatt lim holder spolen mot kortet.
        mat(b, M::Glue);
        b.cylinder(big * 0.72, big * 0.5, half * 0.95, -z, -t * 0.55, 12, (false, true), None, Some(half * 0.5));
    });
}

fn can(b: &mut MeshBuilder, p: &At, name: &str) {
    let (x, y, r) = (p.cx(), p.cy(), p.r() - 0.3);
    mat(b, M::Sleeve);
    b.cylinder(x, y, r, p.z0, p.z1 - 0.6, 36, (false, false), None, None);
    b.cylinder(x, y, r, p.z1 - 0.6, p.z1, 36, (false, false), None, Some(r * 0.94));
    // Krympeplasten går inn over kanten, og metallet har et kryss som gir etter
    // ved overtrykk.
    b.disc(x, y, r * 0.94, p.z1, 1.0, 36, None, r * 0.78);
    mat(b, M::CapTop);
    b.disc(x, y, r * 0.78, p.z1 - 0.05, 1.0, 32, None, 0.0);
    mat(b, M::Dark);
    for a in [0.6, 0.6 + PI / 2.0] {
        b.with(shift(x, y, p.z1) * Mat4::from_rotation_z(a as f32), |b| {
            b.boxs([0.0, 0.0, -0.04], [r * 1.2, r * 0.045, 0.05]);
        });
    }
    let h = p.z1 - p.z0;
    wrap(b, M::Tag, x, y, r + 0.05, 1.0, (p.z0 + h * 0.18, p.z0 + h * 0.86), mark_uv(name));
    // Minusstripen.
    b.with(shift(x, y, 0.0) * Mat4::from_rotation_z(1.75), |b| {
        wrap(b, M::Film, 0.0, 0.0, r + 0.05, 0.17, (p.z0 + 1.0, p.z1 - 1.2), [0.0; 4]);
    });
}

/// Finnet kjøleribbe på høykant, med transistorene klemt mot siden.
fn sink(b: &mut MeshBuilder, p: &At) {
    let along_x = p.w() > p.h();
    let (long, wide) = if along_x { (p.w(), p.h()) } else { (p.h(), p.w()) };
    let turn = if along_x { Mat4::IDENTITY } else { Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2) };
    b.with(shift(p.cx(), p.cy(), 0.0) * turn, |b| {
        let (l, w) = (long / 2.0, wide / 2.0);
        // Ryggen, og finner som stikker ut bakover og oppover.
        cube(b, M::Alu, [-l, -w * 0.38, p.z0 + 3.0], [l, w * 0.02, p.z1]);
        let n = (long / 4.6) as usize;
        let pitch = long / n as f64;
        for i in 0..n {
            let x = -l + pitch * (i as f64 + 0.5);
            cube(b, M::Alu, [x - 0.7, w * 0.02, p.z0 + 6.0], [x + 0.7, w, p.z1]);
        }
        for i in 0..n / 2 {
            let x = -l + pitch * (2.0 * i as f64 + 1.0);
            cube(b, M::Alu, [x - 0.7, -w * 0.75, p.z1 - 9.0], [x + 0.7, -w * 0.38, p.z1]);
        }
        // Transistorene med ben ned i kortet, festet med skrue.
        let k = (long / 17.0) as usize;
        for i in 0..k {
            let x = -l + long * (i as f64 + 0.5) / k as f64;
            round(b, M::Chip, [x - 5.0, -w * 0.38 - 3.2, p.z0 + 7.0], [x + 5.0, -w * 0.38, p.z0 + 22.0], 0.4);
            for j in -1..=1 {
                cube(b, M::Solder, [x + 2.6 * f64::from(j) - 0.5, -w * 0.38 - 2.0, p.z0], [x + 2.6 * f64::from(j) + 0.5, -w * 0.38 - 1.4, p.z0 + 7.0]);
            }
            b.with(shift(x, -w * 0.38 - 3.2, p.z0 + 19.0) * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2), |b| screw(b, 0.0, 0.0, 0.0, 1.7));
        }
        for s in [-1.0, 1.0] {
            cube(b, M::Solder, [s * (l - 4.0) - 1.2, -w * 0.3, p.z0], [s * (l - 4.0) + 1.2, 0.0, p.z0 + 3.2]);
        }
    });
}

fn trafo(b: &mut MeshBuilder, p: &At, name: &str) {
    let (w, h, z) = (p.w(), p.h(), p.z1 - p.z0);
    b.with(shift(p.cx(), p.cy(), p.z0), |b| {
        // Spoleformen med teip rundt, og ferrittkjernen over og under.
        let r = w.min(h) * 0.5;
        cube(b, M::Slot, [-w * 0.42, -h / 2.0, 0.0], [w * 0.42, h / 2.0, z * 0.14]);
        mat(b, M::Tape);
        b.with(Mat4::from_scale(Vec3::new((w * 0.40 / r) as f32, (h * 0.485 / r) as f32, 1.0)), |b| {
            b.cylinder(0.0, 0.0, r, z * 0.14, z * 0.84, 36, (false, true), None, None);
        });
        for s in [-1.0, 1.0] {
            round(b, M::Ferrite, [s * w * 0.36 - w * 0.13, -h * 0.40, z * 0.05], [s * w * 0.36 + w * 0.13, h * 0.40, z], 0.9);
        }
        round(b, M::Ferrite, [-w * 0.49, -h * 0.34, z * 0.82], [w * 0.49, h * 0.34, z], 0.9);
        let (tw, th) = (w * 0.72, h * 0.5);
        face_z(b, M::Tag, -tw / 2.0, -th / 2.0, tw / 2.0, th / 2.0, z + 0.05, Some(mark_uv(name)));
        // Viklingen synes som en kobberkant under teipen, og benene er fortinnet.
        mat(b, M::Winding);
        for k in 0..3 {
            let zz = z * (0.2 + 0.05 * f64::from(k));
            let pts = ring_of(28, |a| Vec3::new((a.cos() * w * 0.405) as f32, (a.sin() * h * 0.49) as f32, zz as f32));
            tube(b, &pts, 0.7, 5);
        }
        mat(b, M::Solder);
        for i in 0..5 {
            for s in [-1.0, 1.0] {
                b.boxs([w * 0.34 * (f64::from(i) - 2.0) / 2.0, s * h * 0.485, 0.7], [1.3, 1.6, 1.4]);
            }
        }
    });
}

/// Fellesmodus-spole: to viklinger på en firkantet kjerne.
fn common_mode(b: &mut MeshBuilder, p: &At) {
    let (w, h, z) = (p.w() / 2.0, p.h() / 2.0, p.z1 - p.z0);
    b.with(shift(p.cx(), p.cy(), p.z0), |b| {
        cube(b, M::Slot, [-w, -h, 0.0], [w, h, 2.4]);
        for (lo, hi) in [([-w * 0.9, -h * 0.28, z * 0.24], [w * 0.9, h * 0.28, z * 0.42]), ([-w * 0.9, -h * 0.28, z * 0.8], [w * 0.9, h * 0.28, z])] {
            round(b, M::Ferrite, lo, hi, 0.6);
        }
        for s in [-1.0, 1.0] {
            round(b, M::Ferrite, [s * w * 0.55 - w * 0.2, -h * 0.28, z * 0.24], [s * w * 0.55 + w * 0.2, h * 0.28, z], 0.6);
            mat(b, M::Winding);
            for i in 0..9 {
                let zz = z * 0.44 + z * 0.34 * f64::from(i) / 8.0;
                let pts = ring_of(20, |a| Vec3::new((s * w * 0.55 + a.cos() * w * 0.36) as f32, (a.sin() * h * 0.86) as f32, zz as f32));
                tube(b, &pts, 0.62, 5);
            }
        }
        cube(b, M::White, [-0.7, -h * 0.9, 0.0], [0.7, h * 0.9, z * 0.86]);
    });
}

fn plug_grid(b: &mut MeshBuilder, x0: f64, y0: f64, nx: usize, ny: usize) {
    let (w, h) = (nx as f64 * 4.2 + 2.0, ny as f64 * 4.6 + 2.0);
    round(b, M::Slot, [x0, y0, 0.0], [x0 + w, y0 + h, 7.0], 0.6);
    mat(b, M::Dark);
    for i in 0..nx {
        for j in 0..ny {
            let (a, e) = (x0 + 1.6 + 4.2 * i as f64, y0 + 1.6 + 4.6 * j as f64);
            b.quad([a, e, 7.06], [a + 2.8, e, 7.06], [a + 2.8, e + 2.9, 7.06], [a, e + 2.9, 7.06], [0.0, 0.0, 1.0], None);
        }
    }
}

const WIRES: [M; 9] = [M::WireYellow, M::WireYellow, M::Wire, M::Wire, M::WireRed, M::WireOrange, M::WirePurple, M::WireGrey, M::WireBlue];

fn shape(b: &mut MeshBuilder, look: Look, p: &At, k: &Inside, cfg: &Config) {
    let (cx, cy, w, h) = (p.cx(), p.cy(), p.w(), p.h());
    match look {
        Look::Pcb(m) => {
            cube(b, m, [p.x0, p.y0, p.z0], [p.x1, p.y1, p.z1]);
            // Kobberet skinner gjennom langs kanten, og hjørnene har hull.
            if w > 60.0 && h > 40.0 {
                let r = 2.6;
                for (sx, sy) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                    let (x, y) = (cx + sx * (w / 2.0 - 5.0), cy + sy * (h / 2.0 - 5.0));
                    mat(b, M::Gold);
                    b.disc(x, y, r, p.z1 + 0.03, 1.0, 20, None, 1.5);
                    mat(b, M::Dark);
                    b.disc(x, y, 1.5, p.z1 + 0.03, 1.0, 16, None, 0.0);
                }
            }
            if k.target.comp == Comp::Psu {
                psu_board(b, p);
            } else if k.target.comp == Comp::Gpu {
                gpu_board(b, p);
            } else if m == M::Substrate {
                model::cpu_contacts(b);
                mat(b, M::Gold);
                let (x, y) = (p.x0 + 0.7, p.y0 + 0.7);
                b.quad([x, y, p.z1 + 0.03], [x + 2.6, y, p.z1 + 0.03], [x, y + 2.6, p.z1 + 0.03], [x, y, p.z1 + 0.03], [0.0, 0.0, 1.0], None);
            }
        }
        Look::Tray => {
            cube(b, M::Black, [p.x0, p.y0, p.z0], [p.x1, p.y1, p.z0 + 1.2]);
            for (sx, sy) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                mat(b, M::Gold);
                b.cylinder(cx + sx * 67.0, cy + sy * 67.0, 3.0, p.z0 + 1.2, -1.6, 6, (false, false), None, None);
            }
            // Bakveggen med luftnett, og en lav kant på kabelsiden.
            let zc = (p.z0 + p.z1) / 2.0;
            b.with(shift(p.x0, cy, zc) * wall_x(0.0, -1.0), |b| {
                let (hy, hz) = (h / 2.0, (p.z1 - p.z0) / 2.0);
                // Lokalt: x er høyden, y langs kanten.
                cube(b, M::Honey, [-hz, -hy, -1.2], [hz, hy, 0.0]);
                for (lo, hi) in [([-hz, -hy, -1.4], [-hz + 5.0, hy, 0.2]), ([hz - 5.0, -hy, -1.4], [hz, hy, 0.2]), ([-hz, -hy, -1.4], [hz, -hy + 5.0, 0.2]), ([-hz, hy - 5.0, -1.4], [hz, hy, 0.2])] {
                    cube(b, M::Black, lo, hi);
                }
            });
            cube(b, M::Black, [p.x1 - 1.2, p.y0, p.z0], [p.x1, p.y1, p.z0 + 10.0]);
        }
        Look::Cover => psu_cover(b, p),
        Look::Inlet => {
            // Nettbrønnen og bryteren sett innenfra, jordledningen og sikringen.
            round(b, M::BlackGloss, [p.x0, p.y0 + 1.0, p.z0], [p.x0 + 17.0, p.y0 + 27.0, p.z0 + 30.0], 1.0);
            round(b, M::Slot, [p.x0, p.y0 + 30.0, p.z0 + 2.0], [p.x0 + 14.0, p.y1, p.z0 + 24.0], 0.8);
            mat(b, M::Solder);
            for (y, z) in [(8.0, 9.0), (20.0, 9.0), (14.0, 22.0)] {
                b.boxs([p.x0 + 19.0, p.y0 + y, p.z0 + z], [5.0, 0.8, 4.4]);
            }
            for (y, z, m, out) in [(8.0, 9.0, M::Wire, 26.0), (20.0, 9.0, M::WireBlue, 26.0)] {
                mat(b, m);
                let a = Vec3::new((p.x0 + 20.0) as f32, (p.y0 + y) as f32, (p.z0 + z) as f32);
                let e = Vec3::new((p.x0 + out) as f32, (p.y1 + 6.0) as f32, 1.0);
                tube(b, &bezier([a, a + Vec3::new(9.0, 0.0, 0.0), e + Vec3::new(4.0, 0.0, 20.0), e], 16), 1.5, 8);
            }
            // Jordledningen er grønn og gul og går til en skrue i kassen.
            let a = Vec3::new((p.x0 + 20.0) as f32, (p.y0 + 14.0) as f32, (p.z0 + 22.0) as f32);
            let e = Vec3::new((p.x0 + 24.0) as f32, (p.y0 + 2.0) as f32, (p.z0 - 11.0) as f32);
            let line = bezier([a, a + Vec3::new(8.0, 0.0, 4.0), e + Vec3::new(3.0, 0.0, 22.0), e], 18);
            for (i, s) in line.windows(2).enumerate() {
                mat(b, if i % 3 == 0 { M::WireYellow } else { M::WireGreen });
                tube(b, s, 1.7, 8);
            }
            screw(b, f64::from(e.x), f64::from(e.y), f64::from(e.z) - 1.0, 3.0);
            // Sikringen.
            mat(b, M::Nickel);
            b.with(shift(p.x0 + 22.0, p.y0 + 34.0, 5.0) * wall_y(0.0, 1.0), |b| {
                for (z0, z1) in [(-8.0, -5.0), (5.0, 8.0)] {
                    b.cylinder(0.0, 0.0, 2.7, z0, z1, 16, (true, true), None, None);
                }
                mat(b, M::White);
                b.cylinder(0.0, 0.0, 2.4, -5.0, 5.0, 16, (false, false), None, None);
            });
        }
        Look::CommonMode => common_mode(b, p),
        Look::Film => {
            round(b, M::Film, [p.x0, p.y0, p.z0], [p.x1, p.y1, p.z1], 0.8);
            b.with(shift(cx, cy, p.z1 + 0.05) * Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2), |b| face_z(b, M::Tag, -h * 0.44, -w * 0.4, h * 0.44, w * 0.4, 0.0, Some(mark_uv("x2"))));
        }
        Look::YCap => {
            // En rund, blå keramisk skive på høykant.
            let r = h / 2.0;
            mat(b, M::Ceramic);
            b.with(shift(cx, cy, p.z0 + 3.0 + r) * Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2), |b| {
                b.cylinder(0.0, 0.0, r, -1.4, 1.4, 24, (true, true), None, None);
                b.cylinder(0.0, 0.0, r * 0.9, 1.4, 1.9, 24, (false, true), None, Some(r * 0.5));
            });
            mat(b, M::Solder);
            for s in [-1.0, 1.0] {
                b.boxs([cx, cy + s * r * 0.5, p.z0 + 2.6], [0.7, 0.7, 5.2]);
            }
        }
        Look::Toroid => toroid(b, p),
        Look::Can(name) => can(b, p, name),
        Look::Sink => sink(b, p),
        Look::Chip(name) => ic(b, p, name),
        Look::Poly(m) => {
            let r = p.r();
            cube(b, M::Slot, [p.x0, p.y0, p.z0], [p.x1, p.y1, p.z0 + 0.8]);
            mat(b, M::CapTop);
            b.cylinder(cx, cy, r * 0.94, p.z0 + 0.8, p.z1, 20, (false, true), None, None);
            // Fargen på toppen viser minuspolen.
            mat(b, if m == M::CapTop { M::Slot } else { m });
            let pts: Vec<[f64; 2]> = (0..=10).map(|i| PI / 2.0 + PI * f64::from(i) / 10.0).map(|a| [cx + a.cos() * r * 0.92, cy + a.sin() * r * 0.92]).collect();
            b.extrude_convex(&pts, p.z1, p.z1 + 0.06, true, false, false);
        }
        Look::Trafo(name) => trafo(b, p, name),
        Look::DcDc => {
            cube(b, M::PcbBlue, [p.x0, cy - 0.8, p.z0], [p.x1, cy + 0.8, p.z1]);
            // Kortet står; delene sitter på siden som vender fram.
            b.with(shift(cx, cy - 0.8, 0.0) * wall_y(0.0, -1.0), |b| {
                // Lokalt: x langs kortet, y opp.
                for i in 0..4 {
                    let x = -w / 2.0 + w * (f64::from(i) + 0.5) / 4.0;
                    round(b, M::Chip, [x - 2.8, p.z0 + 5.0, 0.0], [x + 2.8, p.z0 + 10.6, 1.0], 0.2);
                }
                for i in 0..2 {
                    let x = -w / 4.0 + w / 2.0 * f64::from(i);
                    round(b, M::Choke, [x - 5.4, p.z0 + 14.0, 0.0], [x + 5.4, p.z0 + 24.4, 3.0], 0.6);
                    face_z(b, M::Tag, x - 4.4, p.z0 + 15.0, x + 4.4, p.z0 + 23.4, 3.05, Some(mark_uv("r22")));
                }
                ic(b, &At { x0: -2.4, x1: 2.4, y0: p.z0 + 24.6, y1: p.z0 + 29.0, z0: 0.0, z1: 0.9 }, "pwm");
            });
            mat(b, M::Gold);
            for i in 0..9 {
                b.boxs([p.x0 + w * (f64::from(i) + 0.5) / 9.0, cy, p.z0 + 0.8], [2.0, 2.6, 1.6]);
            }
        }
        Look::Modular => {
            cube(b, M::PcbBlue, [p.x0, p.y0, p.z0], [p.x0 + 1.6, p.y1, p.z1]);
            // Kontaktene ut mot kablene.
            let turn = Mat4::from_cols(glam::Vec4::Y, glam::Vec4::Z, glam::Vec4::X, glam::Vec4::W);
            b.with(shift(p.x0 + 1.6, cy, 0.0) * turn, |b| {
                let l = h / 2.0;
                plug_grid(b, -l + 6.0, 38.0, 12, 2);
                for i in 0..2 {
                    plug_grid(b, -l + 64.0 + 24.0 * f64::from(i), 38.0, 4, 2);
                }
                for i in 0..4 {
                    plug_grid(b, -l + 6.0 + 30.0 * f64::from(i), 12.0, 5, 1);
                }
            });
            // Innsiden: strømskinner av fortinnet kobber og små kondensatorer.
            for (z, y0, y1) in [(p.z1 - 8.0, 6.0, h - 8.0), (p.z1 - 20.0, 16.0, h - 30.0), (p.z1 - 32.0, 30.0, h - 12.0)] {
                cube(b, M::Solder, [p.x0 - 1.1, p.y0 + y0, z - 2.4], [p.x0, p.y0 + y1, z + 2.4]);
            }
            for i in 0..6 {
                let y = p.y0 + 14.0 + 20.0 * f64::from(i);
                b.with(shift(p.x0, y, p.z1 - 45.0) * wall_x(0.0, -1.0), |b| {
                    mat(b, M::CapTop);
                    b.cylinder(0.0, 0.0, 3.2, 0.0, 6.0, 16, (false, true), None, None);
                    mat(b, if i % 2 == 0 { M::PolyRed } else { M::PolyPurple });
                    b.disc(0.0, 0.0, 3.0, 6.04, 1.0, 16, None, 1.9);
                });
            }
        }
        Look::Wires => {
            // Ledningene går fra kortet, i bue, og inn i utgangskortet.
            let n = 14;
            for i in 0..n {
                let t = f64::from(i) / f64::from(n - 1);
                let m = WIRES[(i as usize * 5 + 2) % WIRES.len()];
                let row = f64::from(i % 2);
                let a = [p.x0 + 3.0 + 14.0 * t + 5.0 * row, p.y0 + 3.0 + 7.0 * row, p.z0];
                let e = [p.x1 + 1.4, p.y0 + 2.0 + (h - 4.0) * t, p.z1 - 10.0 + 9.0 * row];
                mat(b, M::Solder);
                b.cylinder(a[0], a[1], 1.7, p.z0, p.z0 + 0.8, 10, (false, true), None, None);
                mat(b, m);
                let (a, e) = (v3(a), v3(e));
                tube(b, &bezier([a, a + Vec3::Z * 22.0, e - Vec3::X * 16.0, e], 16), 1.35, 7);
            }
        }
        Look::Choke => {
            round(b, M::Choke, [p.x0, p.y0, p.z0], [p.x1, p.y1, p.z1], 0.8);
            face_z(b, M::Tag, p.x0 + 1.4, p.y0 + 1.4, p.x1 - 1.4, p.y1 - 1.4, p.z1 + 0.05, Some(mark_uv("r22")));
            for s in [-1.0, 1.0] {
                cube(b, M::Solder, [cx - 2.0, cy + s * (h / 2.0 + 0.3) - 0.4, p.z0], [cx + 2.0, cy + s * (h / 2.0 + 0.3) + 0.4, p.z0 + 0.8]);
            }
        }
        Look::Smd => {
            // Rader av små keramiske kondensatorer med fortinnede ender.
            let (nx, ny) = (((w / 2.6) as usize).max(1), ((h / 1.9) as usize).max(1));
            let z = p.z1 - p.z0;
            for i in 0..nx {
                for j in 0..ny {
                    let (x, y) = (p.x0 + w * (i as f64 + 0.5) / nx as f64, p.y0 + h * (j as f64 + 0.5) / ny as f64);
                    let m = if (i * 7 + j * 3) % 9 == 4 { M::Chip } else { M::Mlcc };
                    cube(b, m, [x - 0.5, y - 0.42, p.z0], [x + 0.5, y + 0.42, p.z1]);
                    mat(b, M::Solder);
                    for s in [-0.68, 0.68] {
                        b.boxs([x + s, y, p.z0 + z / 2.0], [0.36, 0.86, z]);
                    }
                }
            }
        }
        Look::Bga => {
            let t = (p.z1 - p.z0) / 2.0;
            cube(b, M::Substrate, [p.x0, p.y0, p.z0], [p.x1, p.y1, p.z0 + t]);
            let d = w * 0.21;
            round(b, M::Die, [p.x0 + d, p.y0 + d * 0.8, p.z0 + t], [p.x1 - d, p.y1 - d * 0.8, p.z1], 0.15);
            // Avkoblingen rundt brikken.
            for s in [-1.0, 1.0] {
                for i in 0..(w / 2.6) as usize {
                    let o = -w * 0.38 + w * 0.76 * i as f64 / (w / 2.6 - 1.0).max(1.0);
                    cube(b, M::Mlcc, [cx + o - 0.5, cy + s * h * 0.42 - 0.35, p.z0 + t], [cx + o + 0.5, cy + s * h * 0.42 + 0.35, p.z0 + t + 0.6]);
                    cube(b, M::Mlcc, [cx + s * w * 0.42 - 0.35, cy + o - 0.5, p.z0 + t], [cx + s * w * 0.42 + 0.35, cy + o + 0.5, p.z0 + t + 0.6]);
                }
            }
        }
        Look::Die | Look::Cache => {
            let (lo, hi) = p.inset(0.0, p.z0, p.z1);
            round(b, if look == Look::Die { M::Die } else { M::Mirror }, lo, hi, 0.12);
        }
        Look::Tim => {
            let (lo, hi) = p.inset(0.0, p.z0, p.z1);
            round(b, M::Solder, lo, hi, 0.1);
        }
        Look::Ihs => {
            round(b, M::Nickel, [p.x0, p.y0, p.z0 + 0.3], [p.x1, p.y1, p.z0 + 1.4], 0.5);
            round(b, M::Nickel, [p.x0 + 2.2, p.y0 + 2.4, p.z0 + 0.8], [p.x1 - 2.2, p.y1 - 2.4, p.z1 - 0.05], 0.9);
            face_z(b, M::LabelMetal, p.x0 + 3.4, p.y0 + 3.6, p.x1 - 3.4, p.y1 - 3.6, p.z1, Some(region_uv("cpu")));
        }
        Look::Gold => {
            let across = w > h;
            let (len, n) = (w.max(h), (w.max(h) / 1.7) as usize);
            for i in 0..n {
                let o = -len / 2.0 + len * (i as f64 + 0.5) / n as f64;
                // Hakket i kontakten.
                let t = i as f64 / n as f64;
                if (across && (0.485..0.52).contains(&t) && k.target.comp == Comp::Ram) || (across && k.target.comp == Comp::Gpu && (0.135..0.16).contains(&t)) || (!across && (0.70..0.86).contains(&t)) {
                    continue;
                }
                let c = if across { [cx + o, cy] } else { [cx, cy + o] };
                let s = if across { [1.15, h] } else { [w, 1.15] };
                cube(b, M::Gold, [c[0] - s[0] / 2.0, c[1] - s[1] / 2.0, p.z0], [c[0] + s[0] / 2.0, c[1] + s[1] / 2.0, p.z1]);
            }
            if k.target.comp != Comp::Ram {
                let m = 0.12;
                cube(b, M::Pcb, [p.x0, p.y0 - 0.3, p.z0 + m], [p.x1, p.y1, p.z1 - m]);
            }
        }
        Look::Spreader => {
            // Den ene siden er forsiden, den andre ligger bak kortet.
            let front = p.z0 > 0.0;
            let c = 5.0;
            let zf = if front { p.z1 } else { p.z0 };
            mat(b, M::AluDark);
            b.extrude_convex(&[[p.x0, p.y0], [p.x1, p.y0], [p.x1, p.y1 - c], [p.x1 - c, p.y1], [p.x0 + c, p.y1], [p.x0, p.y1 - c]], p.z0, p.z1, true, true, true);
            if front {
                for (a, e) in [(p.x0 + 6.0, p.x0 + 40.0), (p.x1 - 40.0, p.x1 - 6.0)] {
                    for i in 0..7 {
                        let x = a + (e - a) * f64::from(i) / 7.0;
                        cube(b, M::AluDark, [x, p.y0 + 4.0 + 1.5 * f64::from(i % 2), zf - 0.1], [x + 2.8, p.y1 - 5.0, zf + 0.8]);
                    }
                }
                round(b, M::Brushed, [cx - 24.0, cy - 8.5, zf - 0.1], [cx + 24.0, cy + 8.5, zf + 0.6], 0.25);
                face_z(b, M::LabelMetal, cx - 21.0, cy - 7.0, cx + 21.0, cy + 7.0, zf + 0.66, Some(region_uv("ram")));
            } else {
                // Varmeputene mot brikkene synes på innsiden.
                cube(b, M::Film, [p.x0 + 4.0, p.y0 + 12.0, p.z1], [p.x1 - 4.0, p.y1 - 6.0, p.z1 + 0.25]);
            }
        }
        Look::Light => {
            round(b, M::Led, [p.x0, p.y0 + 1.0, p.z0], [p.x1, p.y1, p.z1], 1.2);
            cube(b, M::Pcb, [p.x0 + 2.0, p.y0 - 0.4, -0.5], [p.x1 - 2.0, p.y0 + 1.4, 0.5]);
        }
        Look::Platters => {
            let r = p.r();
            for i in 0..3 {
                let z = p.z0 + 1.0 + (p.z1 - p.z0 - 1.6) * f64::from(i) / 2.0;
                mat(b, M::Nickel);
                b.cylinder(cx, cy, r, z - 0.6, z + 0.6, 96, (true, false), None, None);
                mat(b, M::Platter);
                b.disc(cx, cy, r, z + 0.6, 1.0, 96, Some([-1.0, -1.0, 1.0, 1.0]), 12.6);
            }
            mat(b, M::Nickel);
            b.disc(cx, cy, 16.0, p.z1 + 0.04, 1.0, 48, None, 12.4);
        }
        Look::Hub => {
            mat(b, M::Nickel);
            b.cylinder(cx, cy, 12.4, p.z0, p.z1 - 0.8, 48, (true, false), None, None);
            b.cylinder(cx, cy, 13.6, p.z1 - 2.4, p.z1 - 0.6, 48, (false, true), None, Some(12.8));
            mat(b, M::AluDark);
            b.disc(cx, cy, 5.2, p.z1 - 0.54, 1.0, 32, None, 0.0);
            for i in 0..6 {
                let a = TAU * f64::from(i) / 6.0;
                screw(b, cx + a.cos() * 9.0, cy + a.sin() * 9.0, p.z1 - 0.8, 1.5);
            }
        }
        Look::Arm => {
            let at = |q: (f64, f64)| [q.0 - k.w / 2.0, k.h / 2.0 - q.1];
            let (o, tip) = (at(PIVOT), at(HEAD));
            let d = [tip[0] - o[0], tip[1] - o[1]];
            let l = d[0].hypot(d[1]);
            let turn = Mat4::from_rotation_z(d[1].atan2(d[0]) as f32);
            b.with(shift(o[0], o[1], 0.0) * turn, |b| {
                for i in 0..4 {
                    let z = -4.2 + 3.4 * f64::from(i);
                    mat(b, M::Alu);
                    b.extrude_convex(&[[2.0, -7.4], [l * 0.66, -2.6], [l * 0.66, 2.6], [2.0, 7.4]], z - 0.5, z + 0.5, true, true, true);
                    // Fjæren ytterst er tynnere.
                    mat(b, M::Nickel);
                    b.extrude_convex(&[[l * 0.6, -2.4], [l - 1.0, -0.9], [l - 1.0, 0.9], [l * 0.6, 2.4]], z + 0.4, z + 0.7, true, true, true);
                }
                round(b, M::Alu, [-9.0, -8.0, -6.0], [7.0, 8.0, 7.2], 1.0);
                mat(b, M::Nickel);
                b.cylinder(0.0, 0.0, 6.4, 7.0, 8.0, 32, (false, true), None, None);
                mat(b, M::AluDark);
                b.disc(0.0, 0.0, 3.4, 8.05, 1.0, 24, None, 0.0);
                // Den flate kabelen fra hodene.
                mat(b, M::WireOrange);
                let pts = bezier([Vec3::new(-2.0, 8.0, 0.0), Vec3::new(-4.0, 20.0, 0.0), Vec3::new(14.0, 26.0, 0.0), Vec3::new(20.0, 15.0, 0.0)], 14);
                for s in pts.windows(2) {
                    let n = Vec3::new(-(s[1].y - s[0].y), s[1].x - s[0].x, 0.0).normalize_or(Vec3::Y);
                    for f in [1.0, -1.0] {
                        let q = |v: Vec3, z: f64| [f64::from(v.x), f64::from(v.y), z];
                        b.quad(q(s[0], -4.0), q(s[1], -4.0), q(s[1], 3.6), q(s[0], 3.6), [f64::from(n.x * f), f64::from(n.y * f), 0.0], None);
                    }
                }
            });
        }
        Look::Head => {
            let (o, tip) = ([PIVOT.0 - k.w / 2.0, k.h / 2.0 - PIVOT.1], [HEAD.0 - k.w / 2.0, k.h / 2.0 - HEAD.1]);
            let turn = Mat4::from_rotation_z((tip[1] - o[1]).atan2(tip[0] - o[0]) as f32);
            b.with(shift(tip[0], tip[1], 0.0) * turn, |b| {
                round(b, M::Chip, [-2.0, -1.7, p.z0 + 0.2], [2.2, 1.7, p.z0 + 1.3], 0.2);
                cube(b, M::Gold, [-2.0, -1.2, p.z0 + 1.3], [1.0, 1.2, p.z0 + 1.45]);
                cube(b, M::Nickel, [1.8, -0.4, p.z0 + 0.8], [5.4, 0.4, p.z0 + 1.2]);
            });
        }
        Look::Coil => {
            // Magnetåket under og over, med spolen mellom.
            for (z0, z1) in [(p.z0, p.z0 + 3.0), (p.z1 - 2.6, p.z1)] {
                let c = 6.0;
                mat(b, M::Nickel);
                b.extrude_convex(&[[p.x0, p.y0 + c], [p.x0 + c, p.y0], [p.x1, p.y0], [p.x1, p.y1 - c], [p.x1 - c, p.y1], [p.x0, p.y1]], z0, z1, true, true, true);
            }
            for (x, y) in [(p.x0 + 4.4, p.y1 - 4.4), (p.x1 - 4.4, p.y0 + 4.4)] {
                screw(b, x, y, p.z1, 2.2);
            }
            mat(b, M::Winding);
            for i in 0..5 {
                let g = 0.9 * f64::from(i);
                let pts = ring_of(28, |a| Vec3::new((cx + 4.0 + a.cos() * (10.4 - g)) as f32, (cy + 1.0 + a.sin() * (12.6 - g)) as f32, 0.4));
                tube(b, &pts, 1.0, 6);
            }
        }
        Look::Casting => casting(b, p, k),
        Look::Lid => {
            let c = 7.0;
            mat(b, M::Brushed);
            b.extrude_convex(&[[p.x0 + c, p.y0], [p.x1 - c, p.y0], [p.x1, p.y0 + c], [p.x1, p.y1 - c], [p.x1 - c, p.y1], [p.x0 + c, p.y1], [p.x0, p.y1 - c], [p.x0, p.y0 + c]], p.z0, p.z1 - 0.6, true, true, true);
            // Pregingen over platene, og etiketten med navnet på akkurat denne disken.
            let (px, py) = (PLATTER.0 - k.w / 2.0, k.h / 2.0 - PLATTER.1);
            mat(b, M::Nickel);
            b.cylinder(px, py, 43.0, p.z1 - 0.6, p.z1, 72, (false, true), None, Some(42.0));
            screw(b, px, py, p.z1 - 0.2, 3.2);
            if let Some(uv) = tags::disk_uv(Comp::Hdd, k.target.unit) {
                face_z(b, M::Tag, p.x0 + 12.0, p.y0 + 9.0, p.x1 - 26.0, p.y1 - 9.0, p.z1 + 0.05, Some(uv));
            }
            for (sx, sy) in [(-1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (1.0, -1.0), (0.0, 1.0), (0.0, -1.0)] {
                screw(b, cx + sx * (w / 2.0 - 7.0), cy + sy * (h / 2.0 - 4.4), p.z1 - 0.6, 2.2);
            }
        }
        Look::Conn => {
            round(b, M::Slot, [p.x0, p.y0, p.z0], [p.x1, p.y1, p.z1], 0.5);
            let along_x = w > h;
            let len = w.max(h);
            // Datadelen er kort, strømdelen lang.
            for (a, e, n) in [(0.06, 0.34, 7), (0.42, 0.94, 15)] {
                mat(b, M::Gold);
                for i in 0..n {
                    let o = -len / 2.0 + len * (a + (e - a) * (f64::from(i) + 0.5) / f64::from(n));
                    let c = if along_x { [cx + o, cy - h * 0.12, p.z1] } else { [cx - w * 0.12, cy + o, p.z1] };
                    b.boxs(c, if along_x { [0.8, h * 0.62, 0.3] } else { [w * 0.62, 0.8, 0.3] });
                }
            }
        }
        Look::Shell(top) => {
            if top {
                round(b, M::Brushed, [p.x0, p.y0, p.z0], [p.x1, p.y1, p.z1], 0.3);
                if let Some(uv) = tags::disk_uv(Comp::Ssd, k.target.unit) {
                    face_z(b, M::Tag, p.x0 + 5.0, p.y0 + 9.0, p.x1 - 5.0, p.y1 - 7.0, p.z1 + 0.05, Some(uv));
                }
            } else {
                cube(b, M::Brushed, [p.x0, p.y0, p.z0], [p.x1, p.y1, p.z0 + 1.0]);
                for (lo, hi) in [([p.x0, p.y0], [p.x0 + 1.6, p.y1]), ([p.x1 - 1.6, p.y0], [p.x1, p.y1]), ([p.x0, p.y1 - 1.6], [p.x1, p.y1]), ([p.x0, p.y0], [p.x0 + 20.0, p.y0 + 1.6]), ([p.x1 - 8.0, p.y0], [p.x1, p.y0 + 1.6])] {
                    cube(b, M::Brushed, [lo[0], lo[1], p.z0 + 1.0], [hi[0], hi[1], p.z1]);
                }
                for (sx, sy) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                    mat(b, M::Brushed);
                    b.cylinder(cx + sx * 31.4, cy + sy * 45.6, 2.6, p.z0, p.z1, 18, (false, true), None, None);
                    mat(b, M::Dark);
                    b.disc(cx + sx * 31.4, cy + sy * 45.6, 1.2, p.z1 + 0.04, 1.0, 14, None, 0.0);
                }
            }
        }
        Look::Shield => {
            round(b, M::AluDark, [p.x0, p.y0, p.z0], [p.x1, p.y1, p.z1], 1.0);
            for i in 0..5 {
                let x = p.x0 + 3.4 + 2.6 * f64::from(i);
                cube(b, M::Dark, [x, p.y0 + 1.6, p.z1 - 0.05], [x + 1.0, p.y1 - 1.6, p.z1 + 0.12]);
            }
            // Disken har navnet sitt på skjoldet når det er åpnet alene.
            if let Some(uv) = tags::disk_uv(Comp::Nvme, k.target.unit) {
                face_z(b, M::Tag, p.x0 + 19.0, cy - 8.0, p.x1 - 5.0, cy + 8.0, p.z1 + 0.15, Some(uv));
            }
            cube(b, M::Film, [p.x0 + 4.0, p.y0 + 3.0, p.z0 - 0.7], [p.x1 - 4.0, p.y1 - 3.0, p.z0]);
        }
        Look::Shroud => shroud(b, p, cfg),
        Look::Back => {
            b.with(shift(cx, cy, p.z0) * Mat4::from_rotation_x(std::f32::consts::PI), |b| {
                face_z(b, M::LabelMetal, -w * 0.4, -w * 0.09, w * 0.24, w * 0.09, 0.06, Some(region_uv("gpuback")));
            });
            let (x0, x1) = (p.x0, p.x1 - 64.0);
            round(b, M::Brushed, [x0, p.y0, p.z0], [x1, p.y1, p.z1], 0.5);
            cube(b, M::Honey, [x1, p.y0 + 14.0, p.z0 + 0.6], [p.x1 - 8.0, p.y1 - 14.0, p.z1 - 0.4]);
            for (lo, hi) in [([x1, p.y0], [p.x1, p.y0 + 14.0]), ([x1, p.y1 - 14.0], [p.x1, p.y1]), ([p.x1 - 8.0, p.y0 + 14.0], [p.x1, p.y1 - 14.0])] {
                cube(b, M::Brushed, [lo[0], lo[1], p.z0], [hi[0], hi[1], p.z1]);
            }
            // Varmeputene mot baksiden av minnet.
            for (dx, dy) in [(-0.22, 0.0), (0.0, 0.0)] {
                cube(b, M::Film, [cx + dx * w - 8.0, cy + dy * h - 30.0, p.z1], [cx + dx * w + 8.0, cy + dy * h + 30.0, p.z1 + 0.8]);
            }
        }
        Look::Ports => {
            cube(b, M::Zinc, [p.x0, p.y0, p.z0], [p.x0 + 1.2, p.y1, p.z1]);
            for i in 0..4 {
                let y = p.y1 - 18.0 - 23.0 * f64::from(i);
                let tall = f64::from(i == 3);
                round(b, M::SlotSteel, [p.x0 + 1.0, y - 8.0, -18.2], [p.x1, y + 8.0, -11.4 + tall], 0.6);
                cube(b, M::Dark, [p.x0 - 0.1, y - 7.0, -17.4], [p.x0 + 0.1, y + 7.0, -12.0 + tall]);
                cube(b, M::Slot, [p.x0 - 0.4, y - 5.0, -15.6], [p.x0, y + 5.0, -14.2]);
            }
            cube(b, M::Honey, [p.x0 - 0.1, p.y0 + 10.0, -8.0], [p.x0 + 0.05, p.y1 - 10.0, p.z1 - 4.0]);
        }
        Look::Plug => {
            round(b, M::Slot, [p.x0, p.y0, p.z0], [p.x1, p.y1, p.z1], 0.6);
            for i in 0..8 {
                let x = p.x0 + 2.4 + 4.2 * f64::from(i) + f64::from(i / 4) * 2.4;
                for z in [p.z0 + 1.0, p.z0 + 4.8] {
                    cube(b, M::Dark, [x, p.y1 - 0.1, z], [x + 2.8, p.y1 + 0.05, z + 2.8]);
                    cube(b, M::Gold, [x + 1.0, p.y1, z + 1.0], [x + 1.8, p.y1 + 0.1, z + 1.8]);
                }
            }
        }
        Look::Fins => {
            let n = (w / 3.0) as usize;
            for i in 0..n {
                let x = p.x0 + 0.3 + (w - 0.6) * i as f64 / (n - 1) as f64;
                cube(b, M::Alu, [x - 0.3, p.y0, p.z0], [x + 0.3, p.y1, p.z1]);
            }
            for y in [p.y0, p.y1 - 0.6] {
                cube(b, M::Alu, [p.x0, y, p.z0 + 3.0], [p.x1, y + 0.6, p.z0 + 7.0]);
            }
        }
        Look::HeatPipes => {
            // Kobberplaten over brikken og fire flate rør ut i den andre pakken.
            round(b, M::Copper, [p.x0 - 2.0, p.y0, p.z0], [p.x0 + 50.0, p.y1, p.z0 + 3.4], 0.5);
            mat(b, M::Copper);
            for i in 0..4 {
                let y = (p.y0 + h * (f64::from(i) + 0.5) / 4.0) as f32;
                let z = (p.z0 + 6.4) as f32;
                let far = (cy as f32) + (y - cy as f32) * 1.9;
                let pts = bezier([Vec3::new(p.x0 as f32 - 22.0, y, z), Vec3::new(cx as f32, y, z), Vec3::new(cx as f32, far, z), Vec3::new(p.x1 as f32 - 10.0, far, z)], 24);
                tube(b, &pts, 3.0, 12);
            }
        }
        Look::ColdPlate => {
            round(b, M::Copper, [p.x0, p.y0, p.z0], [p.x1, p.y1, p.z1], 0.7);
            for (sx, sy) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                screw(b, cx + sx * 23.0, cy + sy * 23.0, p.z1, 2.2);
            }
            // Pakningen rundt væskekammeret.
            mat(b, M::Rubber);
            let pts = ring_of(48, |a| Vec3::new((cx + a.cos() * 21.0) as f32, (cy + a.sin() * 21.0) as f32, p.z1 as f32 + 0.3));
            tube(b, &pts, 0.9, 7);
        }
        Look::MicroFins => {
            let n = 46;
            for i in 0..n {
                let x = p.x0 + w * (f64::from(i) + 0.5) / f64::from(n);
                cube(b, M::Copper, [x - 0.17, p.y0, p.z0], [x + 0.17, p.y1, p.z1]);
            }
        }
        Look::House => {
            // Kammeret er åpent på toppen, med kanalen ned mot midten av platen.
            let r = p.r();
            mat(b, M::Black);
            b.tube(cx, cy, r, r - 3.0, p.z0, p.z1, 64);
            b.disc(cx, cy, r - 3.0, p.z0 + 4.0, 1.0, 64, None, 5.0);
            b.disc(cx, cy, r - 3.0, p.z0 + 2.0, -1.0, 64, None, 5.0);
            b.tube(cx, cy, 19.6, 18.0, p.z0 + 4.0, p.z1 - 1.0, 48);
            b.tube(cx, cy, 6.6, 5.0, p.z0 + 1.0, p.z0 + 6.0, 28);
            for a in [0.3f32, -0.3] {
                b.with(shift(cx, cy, 0.0) * Mat4::from_rotation_z(a), |b| {
                    cube(b, M::Black, [19.0, -1.0, p.z0 + 4.0], [r - 2.0, 1.0, p.z1 - 1.0]);
                });
            }
            mat(b, M::Rubber);
            let pts = ring_of(64, |a| Vec3::new((cx + a.cos() * (r - 1.5)) as f32, (cy + a.sin() * (r - 1.5)) as f32, p.z1 as f32));
            tube(b, &pts, 0.7, 6);
        }
        Look::Impeller => {
            let r = p.r();
            mat(b, M::White);
            b.cylinder(cx, cy, r, p.z0, p.z0 + 1.6, 48, (true, true), None, None);
            for i in 0..7 {
                let a0 = TAU * f64::from(i) / 7.0;
                b.with(shift(cx, cy, 0.0), |b| {
                    for f in [1.0, -1.0] {
                        // Krumme skovler, sett fra begge sider.
                        b.grid(2, 9, |u, v| {
                            let u = if f > 0.0 { u } else { 1.0 - u };
                            let rr = 4.0 + (r - 4.6) * u;
                            let a = a0 - 0.95 * u;
                            [a.cos() * rr, a.sin() * rr, p.z0 + 1.6 + 5.4 * v]
                        });
                    }
                });
            }
            // Magnetringen og akseltappen.
            mat(b, M::Ferrite);
            b.tube(cx, cy, r * 0.62, r * 0.4, p.z0 + 5.0, p.z1, 36);
            mat(b, M::Ceramic);
            b.cylinder(cx, cy, 2.4, p.z0, p.z1 + 2.0, 20, (false, true), None, None);
        }
        Look::Stator => {
            let r = p.r();
            mat(b, M::Pcb);
            b.cylinder(cx, cy, r, p.z1 - 1.6, p.z1, 48, (true, true), None, None);
            for i in 0..6 {
                b.with(shift(cx, cy, 0.0) * Mat4::from_rotation_z(i as f32 * std::f32::consts::PI / 3.0), |b| {
                    cube(b, M::Ferrite, [6.0, -2.2, p.z0], [r - 2.0, 2.2, p.z1 - 1.6]);
                    mat(b, M::Winding);
                    for j in 0..7 {
                        let x = (9.4 + 1.5 * f64::from(j)) as f32;
                        let (hy, z0, z1) = (3.6f32, p.z0 as f32 + 0.4, p.z1 as f32 - 2.2);
                        tube(b, &[Vec3::new(x, -hy, z0), Vec3::new(x, hy, z0), Vec3::new(x, hy, z1), Vec3::new(x, -hy, z1), Vec3::new(x, -hy, z0)], 0.75, 5);
                    }
                });
            }
            ic(b, &At { x0: cx - 3.0, x1: cx + 3.0, y0: cy - 3.0, y1: cy + 3.0, z0: p.z1, z1: p.z1 + 1.0 }, "pwm");
        }
        Look::PumpTop => {
            let r = p.r();
            mat(b, M::Black);
            b.cylinder(cx, cy, r, p.z0, p.z0 + 2.4, 64, (true, false), None, None);
            mat(b, M::Led);
            b.cylinder(cx, cy, r, p.z0 + 2.4, p.z0 + 4.6, 64, (false, false), None, Some(r - 0.2));
            mat(b, M::BlackGloss);
            b.cylinder(cx, cy, r, p.z0 + 4.6, p.z1, 64, (false, false), None, Some(r - 2.2));
            b.disc(cx, cy, r - 2.2, p.z1, 1.0, 64, None, r - 5.2);
            mat(b, M::Lcd);
            b.disc(cx, cy, r - 5.2, p.z1 - 0.1, 1.0, 64, Some([0.0, 0.0, 1.0, 1.0]), 0.0);
        }
        Look::PumpPorts => {
            for (o, d) in model::pump_ports() {
                let (o, d) = (v3(o) - Vec3::Z * 8.0, v3(d));
                mat(b, M::AluDark);
                tube(b, &[Vec3::new(o.x * 0.84, o.y, o.z), o], 7.6, 20);
                tube(b, &[o - d * 3.0, o + d * 3.0, o + d * 9.0], 7.0, 20);
                mat(b, M::Nickel);
                tube(b, &[o + d * 9.0, o + d * 12.0], 7.4, 20);
                mat(b, M::Hose);
                tube(b, &[o + d * 12.0, o + d * 24.0, o + d * 34.0 + Vec3::Z * 2.0], 6.0, 18);
            }
        }
        Look::Bracket => b.with(shift(cx, cy, 0.0), |b| {
            model::pump_bracket(b);
            mat(b, M::Zinc);
            b.tube(0.0, 0.0, 30.0, 26.0, 3.2, 5.6, 56);
        }),
        Look::RadFins => {
            // Mellom rørene, med kantprofilene på langsidene.
            let n = 11;
            let pitch = (h - 8.0) / f64::from(n);
            for i in 0..n {
                let y = p.y0 + 4.0 + pitch * f64::from(i);
                cube(b, M::RadCore, [p.x0, y + 1.1, p.z0 + 2.0], [p.x1, y + pitch - 1.1, p.z1 - 2.0]);
            }
            for s in [-1.0, 1.0] {
                cube(b, M::Black, [p.x0, cy + s * (h / 2.0 - 1.5) - 1.5, p.z0], [p.x1, cy + s * (h / 2.0 - 1.5) + 1.5, p.z1]);
            }
        }
        Look::RadTubes => {
            let n = 12;
            for i in 0..n {
                let y = p.y0 + h * f64::from(i) / f64::from(n - 1);
                round(b, M::Nickel, [p.x0, y - 0.95, p.z0], [p.x1, y + 0.95, p.z1], 0.8);
                // Åpningen i enden, der væsken går inn.
                for x in [p.x0, p.x1] {
                    cube(b, M::Dark, [x - 0.1, y - 0.5, p.z0 + 1.2], [x + 0.1, y + 0.5, p.z1 - 1.2]);
                }
            }
        }
        Look::RadTank => round(b, M::Black, [p.x0, p.y0, p.z0], [p.x1, p.y1, p.z1], 3.2),
        Look::RadPorts => {
            let up = p.z0 > 0.0;
            let (r, z0, z1) = (p.r(), p.z0, p.z1);
            mat(b, M::AluDark);
            b.cylinder(cx, cy, r, if up { z0 - 0.2 } else { z0 + 3.0 }, if up { z1 - 3.0 } else { z1 + 0.2 }, 6, (true, true), None, None);
            mat(b, M::Nickel);
            b.tube(cx, cy, r * 0.8, r * 0.52, if up { z1 - 3.0 } else { z0 - 2.0 }, if up { z1 + 2.0 } else { z0 + 3.0 }, 24);
        }
        Look::AirBase => model::air_base(b),
        Look::AirPipes => model::air_pipes(b),
        Look::AirFins => model::air_fins(b),
        Look::Board(_) | Look::Fan(..) | Look::Rotor(_) => {}
    }
}

/// Merkingen på kretskortet i strømforsyningen: skillet mellom nettsiden og
/// lavspenningssiden, og loddepunkter.
fn psu_board(b: &mut MeshBuilder, p: &At) {
    let z = p.z1 + 0.04;
    mat(b, M::White);
    let at = |x: f64, y: f64| [p.x0 - 3.0 + x, p.y1 + 3.0 - y, z];
    for w in [([32.0, 101.0], [96.0, 101.0]), ([96.0, 101.0], [96.0, 64.0]), ([96.0, 64.0], [146.0, 64.0])].windows(1) {
        let (a, e) = w[0];
        let n = 14;
        for i in 0..n {
            let t = |k: f64| at(a[0] + (e[0] - a[0]) * k, a[1] + (e[1] - a[1]) * k);
            let (s, f) = (t(f64::from(i) / f64::from(n)), t((f64::from(i) + 0.55) / f64::from(n)));
            let (hx, hy) = if (a[0] - e[0]).abs() > 1.0 { (0.0, 0.35) } else { (0.35, 0.0) };
            b.quad([s[0] - hx, s[1] - hy, z], [f[0] + hx, f[1] - hy, z], [f[0] + hx, f[1] + hy, z], [s[0] - hx, s[1] + hy, z], [0.0, 0.0, 1.0], None);
        }
    }
    // Små motstander og dioder i ledige felt.
    let mut s = 7u32;
    for _ in 0..70 {
        s = s.wrapping_mul(1_103_515_245).wrapping_add(12345);
        let x = 34.0 + f64::from((s >> 8) & 1023) / 1023.0 * 100.0;
        s = s.wrapping_mul(1_103_515_245).wrapping_add(12345);
        let y = 60.0 + f64::from((s >> 8) & 1023) / 1023.0 * 78.0;
        let q = at(x, y);
        cube(b, if s & 64 == 0 { M::Chip } else { M::Mlcc }, [q[0] - 1.0, q[1] - 0.5, p.z1], [q[0] + 1.0, q[1] + 0.5, p.z1 + 0.6]);
    }
}

fn gpu_board(b: &mut MeshBuilder, p: &At) {
    // Skruehullene rundt brikken, og små deler langs kanten.
    let mut s = 3u32;
    for _ in 0..90 {
        s = s.wrapping_mul(1_103_515_245).wrapping_add(12345);
        let u = f64::from((s >> 8) & 1023) / 1023.0;
        s = s.wrapping_mul(1_103_515_245).wrapping_add(12345);
        let v = f64::from((s >> 8) & 1023) / 1023.0;
        let (x, y) = (p.x0 + 20.0 + (p.w() - 26.0) * u, if s & 64 == 0 { p.y0 + 3.0 + 5.0 * v } else { p.y1 - 3.0 - 4.0 * v });
        cube(b, if s & 128 == 0 { M::Chip } else { M::Mlcc }, [x - 0.9, y - 0.45, p.z1], [x + 0.9, y + 0.45, p.z1 + 0.6]);
    }
}

fn psu_cover(b: &mut MeshBuilder, p: &At) {
    let (cx, cy) = (p.cx(), p.cy());
    let (hw, hh) = (p.w() / 2.0, p.h() / 2.0);
    b.with(shift(cx, cy, p.z1), |b| {
        mat(b, M::Black);
        square_ring(b, 0.0, 0.0, hw, hh, 63.0, 0.0, 1.0);
        square_ring(b, 0.0, 0.0, hw, hh, 63.0, -1.2, -1.0);
        b.tube(0.0, 0.0, 63.6, 63.0, -3.0, 0.0, 56);
        mat(b, M::Zinc);
        for r in [14.0, 25.0, 36.0, 47.0, 58.0, 64.5] {
            let pts = ring_of(56, |a| Vec3::new((a.cos() * r) as f32, (a.sin() * r) as f32, 1.6));
            tube(b, &pts, 0.95, 6);
        }
        for k in 0..4 {
            let a = k as f32 * std::f32::consts::FRAC_PI_2 + 0.785;
            let d = Vec3::new(a.cos(), a.sin(), 0.0);
            tube(b, &[d * 14.0 + Vec3::Z, d * 71.0 + Vec3::Z], 1.1, 6);
            screw(b, f64::from(d.x) * 71.5, f64::from(d.y) * 71.5, 0.6, 3.0);
        }
        mat(b, M::Label);
        b.disc(0.0, 0.0, 13.6, 1.6, 1.0, 36, Some(region_uv("hub")), 0.0);
    });
    // Sideveggene følger med dekselet; den fremste bærer etiketten.
    let zc = (p.z0 + p.z1) / 2.0;
    for y in [p.y0, p.y1 - 1.2] {
        cube(b, M::Black, [p.x0, y, p.z0], [p.x1, y + 1.2, p.z1 - 0.2]);
    }
    b.with(shift(cx, p.y0, zc) * wall_y(0.0, -1.0), |b| {
        // Lokalt: x langs siden, y opp.
        face_z(b, M::Label, -58.0, -24.0, 58.0, 24.0, 0.08, Some(region_uv("psu")));
    });
}

/// Den støpte rammen i harddisken: bunn, vegger, og en åpning som følger
/// platene og armen.
fn casting(b: &mut MeshBuilder, p: &At, k: &Inside) {
    let (px, py, r) = (PLATTER.0 - k.w / 2.0, k.h / 2.0 - PLATTER.1, PLATTER.2 + 1.6);
    cube(b, M::Cast, [p.x0, p.y0, p.z0], [p.x1, p.y1, p.z0 + 2.4]);
    let t = 2.2;
    for (lo, hi) in [([p.x0, p.y0], [p.x1, p.y0 + t]), ([p.x0, p.y1 - t], [p.x1, p.y1]), ([p.x0, p.y0 + t], [p.x0 + 3.4, p.y1 - t]), ([p.x1 - t, p.y0 + t], [p.x1, p.y1 - t])] {
        cube(b, M::Cast, [lo[0], lo[1], p.z0 + 2.4], [hi[0], hi[1], p.z1]);
    }
    // Buen rundt platene på alle kanter unntatt der armen kommer inn.
    mat(b, M::Cast);
    b.arc_strip(px, py, r, r + 1.4, -2.55, 2.55, p.z0 + 2.4, p.z1 - 0.4, 72);
    // Hjørnene mellom buen og kassen er massive.
    for (sx, sy) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
        let edge = [if sx > 0.0 { p.x1 - t } else { px - r }, if sy > 0.0 { p.y1 - t } else { p.y0 + t }];
        let n = 8;
        let ang = |i: i32| {
            let u = f64::from(i) / f64::from(n) * (PI / 2.0);
            let a = if sx * sy > 0.0 { u } else { PI / 2.0 - u };
            [px + sx * a.cos() * r, py + sy * a.sin() * r]
        };
        for i in 0..n {
            let (a, e) = (ang(i), ang(i + 1));
            b.quad([a[0], a[1], p.z1 - 0.5], [e[0], e[1], p.z1 - 0.5], [edge[0], edge[1], p.z1 - 0.5], [edge[0], edge[1], p.z1 - 0.5], [0.0, 0.0, 1.0], None);
        }
        let (lx, ly) = (if sx > 0.0 { p.x1 - 5.0 } else { px - r + 5.0 }, if sy > 0.0 { p.y1 - 5.6 } else { p.y0 + 5.6 });
        mat(b, M::Dark);
        b.disc(lx, ly, 1.5, p.z1 - 0.44, 1.0, 14, None, 0.0);
        mat(b, M::Cast);
    }
    // Rampen der hodet parkeres, og filteret for støv.
    round(b, M::White, [px - r * 0.72, py - r * 0.84, p.z0 + 2.4], [px - r * 0.72 + 7.0, py - r * 0.84 + 8.0, 4.0], 0.6);
    round(b, M::Film, [p.x0 + 6.0, p.y1 - 26.0, p.z0 + 2.4], [p.x0 + 20.0, p.y1 - 8.0, 2.0], 0.6);
}

fn shroud(b: &mut MeshBuilder, p: &At, cfg: &Config) {
    let h = p.h();
    let n = cfg.gpu_fans.max(2) as usize;
    let l = layout::gpu_size(cfg.gpu_fans.max(2))[0];
    let (r, step) = (if n == 3 { 45.0 } else { 47.5 }, (l - 10.0) / n as f64);
    let hh = h / 2.0;
    b.with(shift(0.0, 0.0, p.z1), |b| {
        for i in 0..n {
            let x = -l / 2.0 + 6.0 + step * (i as f64 + 0.5);
            mat(b, M::Black);
            square_ring(b, x, 0.0, step / 2.0, hh - 4.0, r + 1.6, 0.0, 1.0);
            square_ring(b, x, 0.0, step / 2.0, hh - 4.0, r + 1.6, -1.6, -1.0);
            b.tube(x, 0.0, r + 2.4, r + 1.6, -14.0, 0.0, 48);
            if i > 0 {
                for s in [-1.0, 1.0] {
                    b.with(shift(x - step / 2.0, s * (hh - 20.0), 0.0) * Mat4::from_rotation_z((-24.0 * s as f32).to_radians()), |b| {
                        round(b, M::Brushed, [-1.6, -12.0, -0.6], [1.6, 12.0, 0.7], 0.3);
                    });
                }
            }
        }
        let a = -l / 2.0;
        for (x0, x1) in [(a + 2.0, a + 6.0), (a + 6.0 + step * n as f64, -a)] {
            cube(b, M::Black, [x0, -hh + 4.0, -1.6], [x1, hh - 4.0, 0.0]);
        }
    });
    // Sidene med navnet og lyslisten ut mot glasset.
    for s in [-1.0, 1.0] {
        mat(b, M::Black);
        let (y0, y1) = (s * (hh - 4.0), s * hh);
        for f in [1.0, -1.0] {
            let d = if f > 0.0 { 0.0 } else { -s * 1.2 };
            b.quad([p.x0, y0 + d, p.z1], [p.x1, y0 + d, p.z1], [p.x1, y1 + d, p.z1 - 5.0], [p.x0, y1 + d, p.z1 - 5.0], [0.0, s * 0.8 * f, 0.6 * f], None);
            b.quad([p.x0, y1 + d, p.z1 - 5.0], [p.x1, y1 + d, p.z1 - 5.0], [p.x1, y1 + d, p.z0], [p.x0, y1 + d, p.z0], [0.0, s * f, 0.0], None);
        }
    }
    b.with(shift(0.0, hh, 0.0) * wall_y(0.0, 1.0) * Mat4::from_rotation_z(std::f32::consts::PI), |b| {
        // Lokalt: x mot venstre, y opp mot viftene.
        face_z(b, M::Label, p.x1 - 146.0, -2.0, p.x1 - 26.0, 13.0, 0.08, Some(region_uv("gpuside")));
        round(b, M::Led, [p.x0 + 24.0, 16.6, -0.5], [p.x1 - 26.0, 18.6, 0.5], 0.4);
    });
}
