//! Geometrien i PC-modellen: kabinettet, hovedkortet med alle delene på det,
//! kjølingen, skjermkortet, strømforsyningen, diskene og kablene, bygd fra
//! målene i `layout.rs` med den delte nettbyggeren (`lys3d::mesh`).
//!
//! Hver del er ett nett med materialnummer per hjørne (`led_index` i
//! byggeren), så en hel del tegnes i ett kall. Slangene og kablene er ikke
//! faste nett: de bygges på nytt mellom endepunktene når delene glir
//! ([`ropes`]).

use super::layout::{self, Case, FAN_T, Form, HDD, Layer, PSU, RAD_T, Rect, SSD, WALL};
use super::sub::Sub;
use super::tags;
use super::textures::{board_uv, region_uv};
use super::{Comp, Config, Mount};
use crate::lys3d::mesh::{MeshBuilder, MeshData, UvRect};
use glam::{Mat4, Vec3};
use std::f64::consts::{PI, TAU};
use std::sync::atomic::{AtomicBool, Ordering};

/// Materialene. Rekkefølgen er indeksen i skyggeleggerens tabell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum M {
    Paint,
    PaintDark,
    Perf,
    Filter,
    Black,
    BlackGloss,
    Zinc,
    Alu,
    AluDark,
    Brushed,
    Nickel,
    Copper,
    Gold,
    Rubber,
    Hose,
    Wire,
    Pcb,
    BoardFront,
    BoardBack,
    Label,
    LabelMetal,
    Lcd,
    RadCore,
    Fins,
    FanFrame,
    Blade,
    Led,
    Glass,
    Choke,
    Chip,
    CapTop,
    White,
    Slot,
    SlotSteel,
    PortBlue,
    PortGreen,
    PortPink,
    Dark,
    Honey,
    /// Fra her: innsiden av komponentene og karbonkjølerne.
    Carbon,
    PcbBrown,
    PcbBlue,
    Winding,
    WireYellow,
    WireRed,
    WireOrange,
    WirePurple,
    WireBlue,
    WireGreen,
    WireGrey,
    Tape,
    Ferrite,
    Glue,
    Film,
    Ceramic,
    Sleeve,
    Die,
    Substrate,
    Mirror,
    Solder,
    PolyRed,
    PolyPurple,
    Mlcc,
    /// Etiketter i det andre atlaset (disker og smådeler).
    Tag,
    TagMetal,
    LedRed,
    /// Magnetplatene og den støpte rammen i en harddisk.
    Platter,
    Cast,
}
pub const MATS: usize = 68;

/// Farge (sRGB), ruhet, metall, mønster, glød og tekstur (0 ingen, 1
/// hovedkortet, 2 etikettene, 3 skjermen på pumpen, 4 disketikettene).
#[derive(Clone, Copy, Debug)]
pub struct MatDef {
    pub rgb: [f32; 3],
    pub rough: f32,
    pub metal: f32,
    pub kind: f32,
    pub glow: f32,
    pub tex: f32,
}

pub fn palette(cfg: &Config) -> Vec<MatDef> {
    let d = |rgb: u32, rough: f32, metal: f32, kind: f32| MatDef { rgb: [16, 8, 0].map(|s| ((rgb >> s) & 255) as f32 / 255.0), rough, metal, kind, glow: 0.0, tex: 0.0 };
    let t = |m: MatDef, tex: f32| MatDef { tex, ..m };
    let (paint, dark, perf) = match cfg.color.as_str() {
        "black" => (0x17181a, 0x111214, 0x141517),
        "white" => (0xc6c8cb, 0xb0b3b7, 0xbabdc0),
        _ => (0x34373c, 0x26292d, 0x2c2f34),
    };
    let pcb = if cfg.green { 0x0d4627 } else { 0x17191c };
    let mut v = vec![d(0xffffff, 0.6, 0.0, 0.0); MATS];
    let mut set = |m: M, x: MatDef| v[m as usize] = x;
    set(M::Paint, d(paint, 0.55, 0.25, 7.0));
    set(M::PaintDark, d(dark, 0.62, 0.2, 7.0));
    set(M::Perf, d(perf, 0.5, 0.3, 1.0));
    set(M::Filter, d(0x1c1d1f, 0.8, 0.0, 2.0));
    set(M::Black, d(0x1d1e20, 0.55, 0.0, 7.0));
    set(M::BlackGloss, d(0x141517, 0.22, 0.0, 0.0));
    set(M::Zinc, d(0xb4b8bb, 0.42, 0.85, 4.0));
    set(M::Alu, d(0xc9ccd0, 0.36, 0.9, 4.0));
    set(M::AluDark, d(0x4a4e54, 0.42, 0.75, 4.0));
    set(M::Brushed, d(0x71767d, 0.34, 0.85, 4.0));
    set(M::Nickel, d(0xc4c6c8, 0.24, 0.95, 4.0));
    set(M::Copper, d(0xc7784f, 0.28, 0.95, 4.0));
    set(M::Gold, d(0xd8b15a, 0.3, 0.95, 0.0));
    set(M::Rubber, d(0x26282a, 0.85, 0.0, 0.0));
    set(M::Hose, d(0x2b2d30, 0.6, 0.0, 6.0));
    set(M::Wire, d(0x25272a, 0.62, 0.0, 6.0));
    set(M::Pcb, d(pcb, 0.4, 0.05, 0.0));
    set(M::BoardFront, t(d(0xffffff, 0.42, 0.06, 0.0), 1.0));
    set(M::BoardBack, d(pcb, 0.45, 0.05, 8.0));
    set(M::Label, t(d(0xffffff, 0.55, 0.0, 0.0), 2.0));
    set(M::LabelMetal, t(d(0xffffff, 0.3, 0.85, 4.0), 2.0));
    set(M::Lcd, MatDef { glow: 1.0, ..t(d(0xffffff, 0.12, 0.0, 0.0), 3.0) });
    set(M::RadCore, d(0x33363a, 0.45, 0.5, 3.0));
    set(M::Fins, d(0xa9adb2, 0.4, 0.8, 5.0));
    set(M::FanFrame, d(if cfg.color == "white" { 0xc0c3c6 } else { 0x222427 }, 0.5, 0.0, 7.0));
    set(M::Blade, d(if cfg.color == "white" { 0xcdcfd2 } else { 0x303338 }, 0.42, 0.0, 0.0));
    set(M::Led, MatDef { glow: 1.0, ..d(0xc9ccd0, 0.5, 0.0, 9.0) });
    set(M::Glass, d(0x0c0e10, 0.05, 0.0, 10.0));
    set(M::Choke, d(0x3b3d41, 0.5, 0.35, 7.0));
    set(M::Chip, d(0x17181a, 0.42, 0.0, 0.0));
    set(M::CapTop, d(0xb9bcc0, 0.35, 0.8, 0.0));
    set(M::White, d(0xc9c9c5, 0.5, 0.0, 0.0));
    set(M::Slot, d(0x121314, 0.6, 0.0, 0.0));
    set(M::SlotSteel, d(0xa7abb0, 0.3, 0.9, 4.0));
    set(M::PortBlue, d(0x2f6fd0, 0.5, 0.0, 0.0));
    set(M::PortGreen, d(0x5cb85f, 0.5, 0.0, 0.0));
    set(M::PortPink, d(0xe08aa6, 0.5, 0.0, 0.0));
    set(M::Dark, d(0x0b0c0d, 0.9, 0.0, 0.0));
    set(M::Honey, d(0x2a2c2f, 0.5, 0.4, 1.0));
    set(M::Carbon, d(0x2e3135, 0.3, 0.25, 11.0));
    set(M::PcbBrown, d(0x5a4228, 0.5, 0.05, 8.0));
    set(M::PcbBlue, d(if cfg.green { 0x0f4d2c } else { 0x14304f }, 0.42, 0.05, 8.0));
    set(M::Winding, d(0xb8643a, 0.32, 0.8, 0.0));
    for (m, c) in [(M::WireYellow, 0xd9b021), (M::WireRed, 0xb52a22), (M::WireOrange, 0xd9711c), (M::WirePurple, 0x6d4396), (M::WireBlue, 0x2c5fa8), (M::WireGreen, 0x2f8a42), (M::WireGrey, 0x8a8e93)] {
        set(m, d(c, 0.5, 0.0, 0.0));
    }
    set(M::Tape, d(0xcfa52e, 0.45, 0.0, 0.0));
    set(M::Ferrite, d(0x2b2c2f, 0.6, 0.25, 7.0));
    set(M::Glue, d(0xd2cdbd, 0.7, 0.0, 0.0));
    set(M::Film, d(0x9a9da1, 0.55, 0.0, 0.0));
    set(M::Ceramic, d(0x2d6fae, 0.35, 0.0, 0.0));
    set(M::Sleeve, d(0x191b22, 0.38, 0.0, 0.0));
    set(M::Die, d(0x7a8090, 0.14, 0.85, 12.0));
    set(M::Substrate, d(0x1a4a2f, 0.38, 0.0, 15.0));
    set(M::Mirror, d(0xd6d9dc, 0.09, 1.0, 0.0));
    set(M::Solder, d(0xb4b6b8, 0.5, 0.7, 7.0));
    set(M::PolyRed, d(0xa8322a, 0.5, 0.0, 0.0));
    set(M::PolyPurple, d(0x5e4390, 0.5, 0.0, 0.0));
    set(M::Mlcc, d(0x8a6f4d, 0.5, 0.0, 0.0));
    set(M::Tag, t(d(0xffffff, 0.55, 0.0, 0.0), 4.0));
    set(M::TagMetal, t(d(0xffffff, 0.3, 0.85, 4.0), 4.0));
    set(M::LedRed, d(0xff4a3a, 0.4, 0.0, 13.0));
    set(M::Platter, d(0x8b9098, 0.1, 1.0, 14.0));
    set(M::Cast, d(0x7d8187, 0.46, 0.8, 7.0));
    v
}

/// Hvordan en bit tegnes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pass {
    Solid,
    /// Støvfilteret: jevnt gjennomsiktig.
    Filter,
    Glass,
}

pub struct Piece {
    pub mesh: usize,
    pub comp: Comp,
    /// Hvilken disk eller minnebrikke (ellers 0).
    pub unit: u8,
    /// Smådelen biten er, når komponenten er åpnet.
    pub sub: Option<Sub>,
    pub layer: Layer,
    pub at: Mat4,
    /// Omdreininger relativt til viftefarten (0: står stille).
    pub spin: f32,
    pub pass: Pass,
    pub cast: bool,
}

pub struct Model {
    pub meshes: Vec<MeshData>,
    pub pieces: Vec<Piece>,
    pub case: Case,
    /// Løftene i en åpnet komponent (`Layer::Lift`).
    pub lifts: Vec<super::inside::Lift>,
    /// Nettene som alt er tatt av en annen tråd ([`Model::shared`]).
    taken: Option<std::sync::Arc<Vec<AtomicBool>>>,
}

/// Trådene som bygger en modell, og hvor mange nett de kan dele på.
const HANDS: usize = 4;
const SHARE: usize = 256;

impl Model {
    pub(super) fn new(form: Form) -> Model {
        Model { meshes: Vec::new(), pieces: Vec::new(), case: layout::case(form), lifts: Vec::new(), taken: None }
    }

    /// Bygger modellen i flere tråder. Alle går gjennom den samme oppskriften
    /// og får de samme bitene i samme rekkefølge, men hvert nett bygges bare av
    /// den tråden som kommer først til det.
    pub(super) fn shared(form: Form, recipe: impl Fn(&mut Model) + Sync) -> Model {
        let taken = std::sync::Arc::new((0..SHARE).map(|_| AtomicBool::new(false)).collect::<Vec<_>>());
        let run = || {
            let mut m = Model { taken: Some(taken.clone()), ..Model::new(form) };
            recipe(&mut m);
            m
        };
        std::thread::scope(|s| {
            let others: Vec<_> = (1..HANDS).map(|_| s.spawn(run)).collect();
            let mut m = run();
            for o in others {
                let o = o.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
                for (mine, theirs) in m.meshes.iter_mut().zip(o.meshes) {
                    if mine.idx.is_empty() {
                        *mine = theirs;
                    }
                }
            }
            m.taken = None;
            m
        })
    }

    pub(super) fn mesh(&mut self, f: impl FnOnce(&mut MeshBuilder)) -> usize {
        let i = self.meshes.len();
        if self.taken.as_ref().and_then(|t| t.get(i)).is_some_and(|t| t.swap(true, Ordering::Relaxed)) {
            self.meshes.push(MeshData::default());
            return i;
        }
        let mut b = MeshBuilder::new();
        f(&mut b);
        let mut d = b.build();
        // Skrå kanter kommer uten normert lengde.
        for n in d.nrm.chunks_exact_mut(3) {
            let v = Vec3::new(n[0], n[1], n[2]).normalize_or(Vec3::Z);
            n.copy_from_slice(&v.to_array());
        }
        self.meshes.push(d);
        self.meshes.len() - 1
    }

    pub(super) fn put(&mut self, comp: Comp, layer: Layer, mesh: usize, at: Mat4) -> &mut Piece {
        let i = self.pieces.len();
        self.pieces.push(Piece { mesh, comp, unit: 0, sub: None, layer, at, spin: 0.0, pass: Pass::Solid, cast: true });
        &mut self.pieces[i]
    }

    pub(super) fn add(&mut self, comp: Comp, layer: Layer, f: impl FnOnce(&mut MeshBuilder)) -> &mut Piece {
        let m = self.mesh(f);
        self.put(comp, layer, m, Mat4::IDENTITY)
    }

    /// Rammen rundt en bit i samlet tilstand (før laget flyttes).
    pub fn piece_bounds(&self, p: &Piece) -> (Vec3, Vec3) {
        let d = &self.meshes[p.mesh];
        let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        for i in 0..8 {
            let c = Vec3::new(if i & 1 == 0 { d.min[0] } else { d.max[0] }, if i & 2 == 0 { d.min[1] } else { d.max[1] }, if i & 4 == 0 { d.min[2] } else { d.max[2] });
            let w = p.at.transform_point3(c);
            lo = lo.min(w);
            hi = hi.max(w);
        }
        (lo, hi)
    }
}

// ---------------------------------------------------------------- hjelpere

pub(super) fn mat(b: &mut MeshBuilder, m: M) {
    b.led_index = f32::from(m as u8);
}

/// Boks mellom to hjørner.
pub(super) fn cube(b: &mut MeshBuilder, m: M, lo: [f64; 3], hi: [f64; 3]) {
    mat(b, m);
    let c = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
    let s = [0, 1, 2].map(|k| (hi[k] - lo[k]).abs());
    b.boxs(c, s);
}

pub(super) fn round(b: &mut MeshBuilder, m: M, lo: [f64; 3], hi: [f64; 3], r: f64) {
    mat(b, m);
    let c = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
    let s = [0, 1, 2].map(|k| (hi[k] - lo[k]).abs());
    b.rounded_box(c, s, r, 2, None);
}

/// Firkant i planet z = `z` (normal +z) med uv.
#[allow(clippy::too_many_arguments)]
pub(super) fn face_z(b: &mut MeshBuilder, m: M, x0: f64, y0: f64, x1: f64, y1: f64, z: f64, uv: Option<UvRect>) {
    mat(b, m);
    b.quad([x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z], [0.0, 0.0, 1.0], uv.map(|u| [[u[0], u[1]], [u[2], u[1]], [u[2], u[3]], [u[0], u[3]]]));
}

/// Plate i xy-planet fra z = 0 bakover til −t, med rektangulære hull.
#[allow(clippy::too_many_arguments)]
pub(super) fn plate(b: &mut MeshBuilder, m: M, x0: f64, y0: f64, x1: f64, y1: f64, t: f64, holes: &[Rect]) {
    mat(b, m);
    let cut = |lo: f64, hi: f64, v: Vec<f64>| {
        let mut v: Vec<f64> = v.into_iter().filter(|x| *x > lo && *x < hi).collect();
        v.push(lo);
        v.push(hi);
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        v
    };
    let xs = cut(x0, x1, holes.iter().flat_map(|h| [h.x, h.x + h.w]).collect());
    let ys = cut(y0, y1, holes.iter().flat_map(|h| [h.y, h.y + h.h]).collect());
    let open = |x: f64, y: f64| holes.iter().any(|h| x > h.x && x < h.x + h.w && y > h.y && y < h.y + h.h);
    for w in ys.windows(2) {
        // Slå sammen naboceller i raden, så flatene blir få.
        let mut start: Option<f64> = None;
        for (i, c) in xs.windows(2).enumerate() {
            let hole = open((c[0] + c[1]) / 2.0, (w[0] + w[1]) / 2.0);
            if !hole && start.is_none() {
                start = Some(c[0]);
            }
            let last = i + 2 == xs.len();
            if let Some(s) = start
                && (hole || last)
            {
                let e = if hole { c[0] } else { c[1] };
                b.quad([s, w[0], 0.0], [e, w[0], 0.0], [e, w[1], 0.0], [s, w[1], 0.0], [0.0, 0.0, 1.0], None);
                b.quad([s, w[0], -t], [e, w[0], -t], [e, w[1], -t], [s, w[1], -t], [0.0, 0.0, -1.0], None);
                start = None;
            }
        }
    }
    let mut wall = |a: [f64; 2], c: [f64; 2], n: [f64; 3]| b.quad([a[0], a[1], 0.0], [c[0], c[1], 0.0], [c[0], c[1], -t], [a[0], a[1], -t], n, None);
    wall([x0, y0], [x1, y0], [0.0, -1.0, 0.0]);
    wall([x0, y1], [x1, y1], [0.0, 1.0, 0.0]);
    wall([x0, y0], [x0, y1], [-1.0, 0.0, 0.0]);
    wall([x1, y0], [x1, y1], [1.0, 0.0, 0.0]);
    for h in holes {
        let (a, c, d, e) = (h.x, h.x + h.w, h.y, h.y + h.h);
        wall([a, d], [c, d], [0.0, 1.0, 0.0]);
        wall([a, e], [c, e], [0.0, -1.0, 0.0]);
        wall([a, d], [a, e], [1.0, 0.0, 0.0]);
        wall([c, d], [c, e], [-1.0, 0.0, 0.0]);
    }
}

/// Rektangel med rundt hull i planet z, normal ±z.
#[allow(clippy::too_many_arguments)]
pub(super) fn square_ring(b: &mut MeshBuilder, cx: f64, cy: f64, hw: f64, hh: f64, r: f64, z: f64, dir: f64) {
    const N: usize = 72;
    let edge = |a: f64| {
        let (s, c) = a.sin_cos();
        let k = (hw / c.abs().max(1e-9)).min(hh / s.abs().max(1e-9));
        [cx + c * k, cy + s * k, z]
    };
    // Vinklene må treffe hjørnene, ellers kuttes de.
    let corner = (hh / hw).atan();
    let mut angles: Vec<f64> = (0..N).map(|i| i as f64 / N as f64 * TAU).collect();
    angles.extend([corner, PI - corner, PI + corner, TAU - corner]);
    angles.sort_by(f64::total_cmp);
    angles.push(TAU);
    for w in angles.windows(2) {
        if w[1] - w[0] < 1e-6 {
            continue;
        }
        let inner = |a: f64| [cx + a.cos() * r, cy + a.sin() * r, z];
        b.quad(inner(w[0]), edge(w[0]), edge(w[1]), inner(w[1]), [0.0, 0.0, dir], None);
    }
}

/// Rør langs punktene, med uv til flettemønsteret.
pub fn tube(b: &mut MeshBuilder, pts: &[Vec3], r: f32, sides: usize) {
    if pts.len() < 2 {
        return;
    }
    let mut up = {
        let t = (pts[1] - pts[0]).normalize_or(Vec3::X);
        t.any_orthonormal_vector()
    };
    let start = b.count();
    let mut along = 0.0f32;
    for i in 0..pts.len() {
        let t = (pts[(i + 1).min(pts.len() - 1)] - pts[i.saturating_sub(1)]).normalize_or(Vec3::X);
        up = (up - t * up.dot(t)).normalize_or(t.any_orthonormal_vector());
        let side = t.cross(up);
        if i > 0 {
            along += pts[i].distance(pts[i - 1]);
        }
        for j in 0..=sides {
            let a = j as f32 / sides as f32 * std::f32::consts::TAU;
            let n = up * a.cos() + side * a.sin();
            let p = pts[i] + n * r;
            b.vert([p.x, p.y, p.z].map(f64::from), [n.x, n.y, n.z].map(f64::from), Some([j as f32 / sides as f32, along]));
        }
    }
    let w = sides as u32 + 1;
    for i in 0..pts.len() as u32 - 1 {
        for j in 0..sides as u32 {
            let a = start + i * w + j;
            b.add_quad_oriented(a, a + 1, a + w + 1, a + w);
        }
    }
}

pub(super) fn bezier(p: [Vec3; 4], n: usize) -> Vec<Vec3> {
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            p[0] * (u * u * u) + p[1] * (3.0 * u * u * t) + p[2] * (3.0 * u * t * t) + p[3] * (t * t * t)
        })
        .collect()
}

pub(super) fn v3(p: [f64; 3]) -> Vec3 {
    Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32)
}

pub(super) fn shift(x: f64, y: f64, z: f64) -> Mat4 {
    Mat4::from_translation(Vec3::new(x as f32, y as f32, z as f32))
}

/// Skrue med kryss, normal +z.
pub(super) fn screw(b: &mut MeshBuilder, x: f64, y: f64, z: f64, r: f64) {
    mat(b, M::Zinc);
    b.cylinder(x, y, r, z, z + 1.2, 14, (false, true), None, Some(r * 0.86));
    mat(b, M::Dark);
    for (w, h) in [(r * 1.1, r * 0.22), (r * 0.22, r * 1.1)] {
        b.quad([x - w / 2.0, y - h / 2.0, z + 1.25], [x + w / 2.0, y - h / 2.0, z + 1.25], [x + w / 2.0, y + h / 2.0, z + 1.25], [x - w / 2.0, y + h / 2.0, z + 1.25], [0.0, 0.0, 1.0], None);
    }
}

// ---------------------------------------------------------------- vifter

/// Rammen til en vifte. Luften går langs +z; bladene synes fra −z.
pub(super) fn fan_frame(b: &mut MeshBuilder, size: f64) {
    let (s, r, h) = (size / 2.0, size / 2.0 - 3.6, FAN_T / 2.0);
    let fl = 3.6;
    mat(b, M::FanFrame);
    for (z0, z1) in [(-h, -h + fl), (h - fl, h)] {
        square_ring(b, 0.0, 0.0, s - 0.3, s - 0.3, r, z0, -1.0);
        square_ring(b, 0.0, 0.0, s - 0.3, s - 0.3, r, z1, 1.0);
        for k in 0..4 {
            b.with(Mat4::from_rotation_z(k as f32 * std::f32::consts::FRAC_PI_2), |b| {
                let e = s - 0.3;
                b.quad([e, -e, z0], [e, e, z0], [e, e, z1], [e, -e, z1], [1.0, 0.0, 0.0], None);
            });
        }
    }
    b.tube(0.0, 0.0, r + 1.6, r, -h, h, 56);
    // Motorfestet på utblåssiden: fire stag og nav med etikett.
    for k in 0..4 {
        b.with(Mat4::from_rotation_z(k as f32 * std::f32::consts::FRAC_PI_2 + 0.5), |b| {
            b.boxs([(19.0 + r) / 2.0, 0.0, h - 2.4], [r - 18.0, 4.2, 3.4]);
        });
    }
    b.cylinder(0.0, 0.0, 21.5, h - 6.0, h - 0.6, 36, (true, true), None, None);
    mat(b, M::Label);
    b.disc(0.0, 0.0, 17.5, h - 0.45, 1.0, 36, Some(region_uv("hub")), 0.0);
    // Gummiputer i hjørnene og skruehull, på begge sider.
    let c = s - 7.6;
    for (sx, sy) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
        mat(b, M::Rubber);
        round(b, M::Rubber, [sx * c - 5.6, sy * c - 5.6, -h - 0.45], [sx * c + 5.6, sy * c + 5.6, h + 0.45], 0.4);
        mat(b, M::Dark);
        b.disc(sx * c, sy * c, 2.3, h + 0.5, 1.0, 14, None, 0.0);
        b.disc(sx * c, sy * c, 2.3, -h - 0.5, -1.0, 14, None, 0.0);
    }
    // Diskret lysring innerst i rammen, synlig fra innsugsiden.
    mat(b, M::Led);
    b.disc(0.0, 0.0, r + 1.9, -h - 0.12, -1.0, 72, None, r + 0.3);
}

/// Rotoren til en 120 mm-vifte: nav og ni krumme blader.
pub(super) fn fan_rotor(b: &mut MeshBuilder) {
    let r1 = 120.0 / 2.0 - 5.0;
    let r0 = 19.0;
    mat(b, M::Blade);
    b.cylinder(0.0, 0.0, 20.0, -8.0, 6.0, 40, (false, true), None, None);
    b.with(Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)), |b| {
        b.grid(6, 41, |u, v| {
            // Kuppel over navet på innsugsiden.
            let a = u * TAU;
            let rr = 20.0 * (v * PI / 2.0).sin().max(0.01);
            [a.cos() * rr, a.sin() * rr, 8.0 + 2.6 * (v * PI / 2.0).cos()]
        });
    });
    const N: usize = 9;
    for k in 0..N {
        let base = k as f64 / N as f64 * TAU;
        b.grid(6, 9, |u, v| {
            let rr = r0 + (r1 - r0) * u;
            // Bladet feier fremover mot tuppen og vris ut av planet.
            let width = 0.62 - 0.12 * u;
            let a = base + 0.42 * u * u + (v - 0.5) * width;
            let pitch = 15.0 - 4.5 * u;
            let camber = (v * PI).sin() * 1.6;
            [a.cos() * rr, a.sin() * rr, (v - 0.5) * pitch - 1.0 + camber]
        });
    }
}

fn fan(m: &mut Model, comp: Comp, layer: Layer, frame: usize, rotor: usize, at: Mat4, size: f64) {
    m.put(comp, layer, frame, at);
    let s = (size / 120.0) as f32;
    m.put(comp, layer, rotor, at * Mat4::from_scale(Vec3::new(s, s, 1.0))).spin = 1.0;
}

// ---------------------------------------------------------------- kabinettet

/// Snur xy-planet til en vegg: `n` er utsiden.
pub(super) fn wall_x(x: f64, sign: f64) -> Mat4 {
    // Lokal x → −z (sign 1) eller +z, lokal y → y, normal → ±x.
    let s = sign as f32;
    Mat4::from_cols(glam::Vec4::new(0.0, 0.0, -s, 0.0), glam::Vec4::Y, glam::Vec4::new(s, 0.0, 0.0, 0.0), glam::Vec4::new(x as f32, 0.0, 0.0, 1.0))
}
pub(super) fn wall_y(y: f64, sign: f64) -> Mat4 {
    let s = sign as f32;
    Mat4::from_cols(glam::Vec4::X, glam::Vec4::new(0.0, 0.0, -s, 0.0), glam::Vec4::new(0.0, s, 0.0, 0.0), glam::Vec4::new(0.0, y as f32, 0.0, 1.0))
}

fn chassis(m: &mut Model, cfg: &Config) {
    let c = m.case.clone();
    let (l, h, w) = (c.l / 2.0, c.h / 2.0, c.w / 2.0);
    let bd = c.board.clone();
    let tray = c.tray_z();
    let right = c.bx + bd.w;
    m.add(Comp::Case, Layer::Frame, |b| {
        // Platen bak hovedkortet, med CPU-åpning og kabelgjennomføringer.
        b.with(shift(0.0, 0.0, tray), |b| {
            let sk = bd.socket;
            let mut holes = vec![Rect::new(c.bx + sk.x - 22.0, c.by - sk.y - sk.h - 22.0, sk.w + 44.0, sk.h + 44.0)];
            for (y, hh) in grommets(&c) {
                holes.push(Rect::new(right + 6.0, y - hh / 2.0, 18.0, hh));
            }
            holes.push(Rect::new(c.bx + 18.0, c.by + 1.0, 62.0, 12.0));
            holes.push(Rect::new(psu_hole(&c)[0] - 26.0, psu_hole(&c)[1] - 24.0, 52.0, 48.0));
            plate(b, M::PaintDark, -l + WALL, -h + WALL, l - 26.0, h - WALL, 1.4, &holes);
            // Pregede ribber i platen.
            for i in 0..3 {
                let x = right + 40.0 + 26.0 * f64::from(i);
                if x < l - 60.0 {
                    cube(b, M::PaintDark, [x, c.shroud_y + 128.0, 0.0], [x + 6.0, h - 40.0, 1.6]);
                }
            }
            // Gummi i gjennomføringene.
            for (y, hh) in grommets(&c) {
                mat(b, M::Rubber);
                b.boxs([right + 15.0, y, -0.6], [17.6, hh - 0.4, 0.8]);
                mat(b, M::Dark);
                b.boxs([right + 15.0, y, -0.2], [0.8, hh - 6.0, 0.3]);
            }
        });
        // Avstandsstykker mellom platen og kortet.
        for (x, y) in &bd.holes {
            let p = c.at(*x, *y, 0.0);
            mat(b, M::Gold);
            b.cylinder(p[0], p[1], 3.0, tray, c.bz - layout::PCB_T, 6, (false, false), None, None);
        }
        // Bakveggen: portene, viften, sporene og strømforsyningen.
        let rf = c.rear_mount(cfg);
        let io = bd.io;
        // Lokalt: x = −z·sign. Utsiden peker mot −x, så lokal x = z.
        let slots = if cfg.form == Form::Atx { 7 } else if cfg.form == Form::Matx { 4 } else { 2 };
        let slot0 = c.by - bd.x16[0].cy() + 9.0;
        let slot_h = slots as f64 * 20.32;
        let mut holes = vec![Rect::new(c.bz - 4.0, c.by - io.y - io.h - 1.0, 45.0, io.h + 2.0), Rect::new(rf[2] - 60.0, rf[1] - 60.0, 120.0, 120.0), Rect::new(c.bz + 4.0, slot0 - slot_h, 118.0, slot_h)];
        let pc = layout::psu_center(&c);
        holes.push(Rect::new(pc[2] - PSU[2] / 2.0 + 3.0, pc[1] - PSU[1] / 2.0 + 3.0, PSU[2] - 6.0, PSU[1] - 6.0));
        b.with(wall_x(-l, -1.0), |b| {
            plate(b, M::Paint, -w, -h, w, h, 1.6, &holes);
            // Viftegitteret og de tomme sporene.
            cube(b, M::Perf, [rf[2] - 60.0, rf[1] - 60.0, -1.4], [rf[2] + 60.0, rf[1] + 60.0, -0.6]);
            for i in 0..slots {
                let y1 = slot0 - 20.32 * f64::from(i);
                let taken = cfg.gpu_fans > 0 && i < 2;
                if !taken {
                    cube(b, M::Perf, [c.bz + 5.0, y1 - 19.0, -1.2], [c.bz + 116.0, y1 - 1.4, -0.4]);
                }
            }
        });
        // Bunnen med støvfilter og føtter.
        b.with(wall_y(-h, -1.0), |b| {
            plate(b, M::Paint, -l, -w, l, w, 1.6, &[Rect::new(-l + 24.0, -62.0, 118.0, 124.0)]);
            cube(b, M::Perf, [-l + 24.0, -62.0, -1.4], [-l + 142.0, 62.0, -0.6]);
        });
        for x in [-l + 46.0, l - 46.0] {
            round(b, M::Black, [x - 26.0, -h - 14.0, -w + 8.0], [x + 26.0, -h, w - 8.0], 3.0);
            for z in [-w + 24.0, w - 24.0] {
                round(b, M::Rubber, [x - 18.0, -h - 16.5, z - 10.0], [x + 18.0, -h - 13.0, z + 10.0], 1.0);
            }
        }
        // Toppen og fronten er rammer; platene deres er egne deler.
        b.with(wall_y(h, 1.0), |b| {
            plate(b, M::Paint, -l, -w, l, w, 1.8, &[Rect::new(-l + 22.0, -w + 22.0, c.l - 62.0, c.w - 44.0)]);
        });
        b.with(wall_x(l, 1.0), |b| {
            plate(b, M::Paint, -w, -h, w, h, 1.8, &[Rect::new(-w + 20.0, -h + 20.0, c.w - 40.0, c.h - 40.0)]);
        });
        // Hjørneprofilene ved sideglasset og bak.
        for (x0, x1) in [(-l, -l + 9.0), (l - 9.0, l)] {
            cube(b, M::Paint, [x0, -h, w - 9.0], [x1, h, w - 5.0]);
        }
        for (y0, y1) in [(-h, -h + 9.0), (h - 9.0, h)] {
            cube(b, M::Paint, [-l, y0, w - 9.0], [l, y1, w - 5.0]);
        }
        // Knapp og kontakter øverst foran.
        b.with(wall_y(h, 1.0), |b| {
            let x = l - 22.0;
            mat(b, M::AluDark);
            b.cylinder(x, -44.0, 7.0, 0.0, 1.8, 32, (false, true), None, Some(6.4));
            mat(b, M::Led);
            b.disc(x, -44.0, 8.6, 0.12, 1.0, 32, None, 7.4);
            for (y, col) in [(-18.0, M::PortBlue), (2.0, M::PortBlue)] {
                cube(b, M::Dark, [x - 3.4, y - 7.0, 0.0], [x + 3.4, y + 7.0, 0.35]);
                cube(b, col, [x - 0.4, y - 5.6, 0.2], [x + 1.6, y + 5.6, 0.6]);
            }
            round(b, M::Dark, [x - 2.0, 18.0, -0.5], [x + 2.0, 27.0, 0.4], 0.4);
            mat(b, M::Dark);
            b.cylinder(x, 42.0, 3.2, 0.0, 0.5, 20, (false, true), None, None);
        });
    });
    // Baksiden av kabinettet.
    m.add(Comp::Case, Layer::Back, |b| {
        b.with(Mat4::from_translation(Vec3::new(0.0, 0.0, -w as f32)) * Mat4::from_rotation_y(std::f32::consts::PI), |b| {
            plate(b, M::Paint, -l, -h, l, h, 1.4, &[]);
            for i in 0..2 {
                screw(b, l - 8.0, if i == 0 { h - 40.0 } else { -h + 40.0 }, 0.0, 3.4);
            }
        });
    });
    // Sideglasset: selve ruten tegnes i et eget pass; rammen er tett.
    let gm = m.mesh(|b| {
        mat(b, M::Glass);
        b.boxs([0.0, 0.0, w - 2.0], [c.l - 2.0, c.h - 2.0, 4.0]);
    });
    let p = m.put(Comp::Glass, Layer::Glass, gm, Mat4::IDENTITY);
    p.pass = Pass::Glass;
    p.cast = false;
    m.add(Comp::Glass, Layer::Glass, |b| {
        let z = w - 4.25;
        let (a, e) = (l - 1.0, h - 1.0);
        for (x0, y0, x1, y1) in [(-a, -e, a, -e + 13.0), (-a, e - 13.0, a, e), (-a, -e, -a + 13.0, e), (a - 13.0, -e, a, e)] {
            cube(b, M::BlackGloss, [x0, y0, z], [x1, y1, z + 0.2]);
        }
        for sx in [-1.0, 1.0] {
            for sy in [-1.0, 1.0] {
                let (x, y) = (sx * (a - 12.0), sy * (e - 12.0));
                mat(b, M::AluDark);
                b.cylinder(x, y, 6.6, w - 0.4, w + 4.4, 28, (false, true), None, Some(6.0));
                mat(b, M::Dark);
                b.disc(x, y, 2.2, w + 4.5, 1.0, 6, None, 0.0);
            }
        }
    })
    .cast = false;
    // Fronten: ramme med perforert stål og en smal lyslist.
    m.add(Comp::Front, Layer::Front, |b| {
        b.with(wall_x(l + 15.0, 1.0), |b| {
            let (hw, hh) = (w - 0.5, h - 0.5);
            let t = 13.0;
            for (x0, y0, x1, y1) in [(-hw, -hh, hw, -hh + 12.0), (-hw, hh - 12.0, hw, hh), (-hw, -hh + 12.0, -hw + 12.0, hh - 12.0), (hw - 12.0, -hh + 12.0, hw, hh - 12.0)] {
                round(b, M::Paint, [x0, y0, -t], [x1, y1, 0.0], 2.2);
            }
            cube(b, M::Perf, [-hw + 11.0, -hh + 11.0, -3.2], [hw - 11.0, hh - 11.0, -2.4]);
            // Avstivere bak nettet.
            for k in [-1.0, 1.0] {
                cube(b, M::PaintDark, [-hw + 11.0, k * hh / 3.0 - 2.0, -10.0], [hw - 11.0, k * hh / 3.0 + 2.0, -6.0]);
            }
            mat(b, M::Led);
            b.quad([-hw + 9.6, -hh + 30.0, 0.05], [-hw + 11.4, -hh + 30.0, 0.05], [-hw + 11.4, hh - 30.0, 0.05], [-hw + 9.6, hh - 30.0, 0.05], [0.0, 0.0, 1.0], None);
        });
    })
    .cast = false;
    // Toppfilteret: ramme og fin duk.
    let (fx0, fx1, fz) = (-l + 18.0, l - 36.0, w - 17.0);
    m.add(Comp::Top, Layer::Top, |b| {
        b.with(wall_y(h + 2.4, 1.0), |b| {
            for (x0, y0, x1, y1) in [(fx0, -fz, fx1, -fz + 7.0), (fx0, fz - 7.0, fx1, fz), (fx0, -fz + 7.0, fx0 + 7.0, fz - 7.0), (fx1 - 7.0, -fz + 7.0, fx1, fz - 7.0)] {
                round(b, M::Black, [x0, y0, -2.2], [x1, y1, 0.0], 0.8);
            }
            for i in 1..3 {
                let x = fx0 + (fx1 - fx0) * f64::from(i) / 3.0;
                cube(b, M::Black, [x - 1.5, -fz + 7.0, -1.8], [x + 1.5, fz - 7.0, -0.4]);
            }
        });
    })
    .cast = false;
    let fm = m.mesh(|b| {
        b.with(wall_y(h + 1.2, 1.0), |b| {
            mat(b, M::Filter);
            b.quad([fx0 + 5.0, -fz + 5.0, 0.0], [fx1 - 5.0, -fz + 5.0, 0.0], [fx1 - 5.0, fz - 5.0, 0.0], [fx0 + 5.0, fz - 5.0, 0.0], [0.0, 0.0, 1.0], None);
        });
    });
    let p = m.put(Comp::Top, Layer::Top, fm, Mat4::IDENTITY);
    p.pass = Pass::Filter;
    p.cast = false;
    if cfg.shroud {
        m.add(Comp::Shroud, Layer::Shroud, |b| {
            let (x0, x1, y1, z1) = (-l + WALL + 1.0, l - 27.0, c.shroud_y, w - 9.0);
            let pc = layout::psu_center(&c);
            b.with(wall_y(y1, 1.0), |b| {
                // Lufteåpninger over strømforsyningen og hull til kablene.
                let vent = Rect::new(pc[0] - 58.0, -72.0, 116.0, 116.0);
                let cable = Rect::new(right + 4.0, -w + 60.0, 30.0, 26.0);
                plate(b, M::Paint, x0, -z1, x1, -tray, 1.4, &[vent, cable]);
                cube(b, M::Perf, [vent.x, vent.y, -1.2], [vent.x + vent.w, vent.y + vent.h, -0.4]);
            });
            b.with(shift(0.0, 0.0, z1), |b| {
                let y0 = -h + WALL;
                // Vindu så navnet på strømforsyningen synes, og nett foran diskene.
                let win = Rect::new(pc[0] - 68.0, pc[1] - 32.0, 136.0, 66.0);
                let hd = Rect::new(x1 - 138.0, y0 + 12.0, 122.0, 72.0);
                plate(b, M::Paint, x0, y0, x1, y1, 1.4, &[win, hd]);
                cube(b, M::Perf, [hd.x, hd.y, -1.2], [hd.x + hd.w, hd.y + hd.h, -0.4]);
                let (a, e, f, g) = (win.x, win.x + win.w, win.y, win.y + win.h);
                for (p, q, r, s) in [(a - 1.4, f - 1.4, e + 1.4, f), (a - 1.4, g, e + 1.4, g + 1.4), (a - 1.4, f, a, g), (e, f, e + 1.4, g)] {
                    cube(b, M::AluDark, [p, q, 0.0], [r, s, 0.7]);
                }
            });
        });
    }
}

/// Gjennomføringene til høyre for hovedkortet: midten og høyden.
pub fn grommets(c: &Case) -> Vec<(f64, f64)> {
    let lo = c.by - c.board.h;
    let a = c.by - c.board.atx24.cy();
    let mut v = vec![(a, 62.0)];
    if a - 31.0 - 16.0 - 54.0 > lo - 6.0 {
        v.push((a - 31.0 - 16.0 - 27.0, 54.0));
    }
    v
}

/// Hullet i platen der strømkablene går bak hovedkortet.
fn psu_hole(c: &Case) -> [f64; 2] {
    let p = layout::psu_center(c);
    [p[0] + PSU[0] / 2.0 + 60.0, p[1] + 2.0]
}

// ---------------------------------------------------------------- hovedkortet

pub(super) fn mainboard(m: &mut Model, cfg: &Config) {
    let c = m.case.clone();
    let bd = c.board.clone();
    let org = shift(c.bx, c.by, c.bz);
    // I kortets plan: y nedover på tegningen er −y her.
    let part = |m: &mut Model, comp: Comp, sub: Sub, f: &dyn Fn(&mut MeshBuilder)| {
        m.add(comp, Layer::Board, |b| b.with(org, |b| f(b))).sub = Some(sub);
    };
    let bx = |b: &mut MeshBuilder, mm: M, r: &Rect, z0: f64, z1: f64| cube(b, mm, [r.x, -r.y - r.h, z0], [r.x + r.w, -r.y, z1]);
    let rbx = |b: &mut MeshBuilder, mm: M, r: &Rect, z0: f64, z1: f64, rad: f64| round(b, mm, [r.x, -r.y - r.h, z0], [r.x + r.w, -r.y, z1], rad);
    part(m, Comp::Board, Sub::BrdPcb, &|b| {
        let t = layout::PCB_T;
        face_z(b, M::BoardFront, 0.0, -bd.h, bd.w, 0.0, 0.0, Some(board_uv()));
        mat(b, M::BoardBack);
        b.quad([0.0, -bd.h, -t], [bd.w, -bd.h, -t], [bd.w, 0.0, -t], [0.0, 0.0, -t], [0.0, 0.0, -1.0], None);
        mat(b, M::Pcb);
        for (a, e, n) in [([0.0, 0.0], [bd.w, 0.0], [0.0, 1.0, 0.0]), ([0.0, -bd.h], [bd.w, -bd.h], [0.0, -1.0, 0.0]), ([0.0, 0.0], [0.0, -bd.h], [-1.0, 0.0, 0.0]), ([bd.w, 0.0], [bd.w, -bd.h], [1.0, 0.0, 0.0])] {
            b.quad([a[0], a[1], 0.0], [e[0], e[1], 0.0], [e[0], e[1], -t], [a[0], a[1], -t], n, None);
        }
        for (x, y) in &bd.holes {
            screw(b, *x, -*y, 0.0, 3.4);
        }
    });
    // Småbrikkene er hver sin smådel når kortet er åpnet.
    for (sub, r) in small_chips(cfg.form) {
        part(m, Comp::Board, sub, &|b| {
            if sub == Sub::DebugLed {
                for i in 0..4 {
                    let y = r.y + r.h * (f64::from(i) + 0.5) / 4.0;
                    cube(b, M::White, [r.x, -y - 0.8, 0.0], [r.x + r.w, -y + 0.8, 0.9]);
                    cube(b, M::LedRed, [r.x + r.w * 0.3, -y - 0.55, 0.85], [r.x + r.w * 0.7, -y + 0.55, 1.0]);
                }
                return;
            }
            cube(b, M::Chip, [r.x, -r.y - r.h, 0.1], [r.x + r.w, -r.y, 1.2]);
            // Beina rundt, og hakket som viser pinne én.
            mat(b, M::Zinc);
            let n = (r.w / 1.3) as usize;
            for i in 0..n {
                let k = (i as f64 + 0.5) / n as f64;
                for s in [0.0, 1.0] {
                    b.boxs([r.x + r.w * k, -r.y - r.h * s + if s > 0.5 { -0.5 } else { 0.5 }, 0.25], [0.45, 1.1, 0.3]);
                    b.boxs([r.x + r.w * s + if s > 0.5 { 0.5 } else { -0.5 }, -r.y - r.h * k, 0.25], [1.1, 0.45, 0.3]);
                }
            }
            mat(b, M::CapTop);
            b.disc(r.x + 1.2, -r.y - 1.2, 0.4, 1.22, 1.0, 10, None, 0.0);
        });
    }
    part(m, Comp::Vrm, Sub::VrmSink, &|b| {
        for (i, r) in bd.vrm.iter().enumerate() {
            carbon_sink(b, r, i == 0);
        }
    });
    part(m, Comp::Power, Sub::VrmChokes, &|b| {
        for k in &bd.chokes {
            rbx(b, M::Choke, k, 0.0, 7.2, 0.9);
            let s = region_uv("choke");
            face_z(b, M::Label, k.x + 1.2, -k.y - k.h + 1.2, k.x + k.w - 1.2, -k.y - 1.2, 7.25, Some(s));
        }
    });
    part(m, Comp::Power, Sub::VrmCaps, &|b| {
        for (x, y, r) in &bd.caps {
            capacitor(b, *x, -*y, *r, 8.6);
        }
    });
    // CPU-sokkelen (selve prosessoren er en egen del).
    part(m, Comp::Socket, Sub::BrdSocket, &|b| {
        let s = bd.socket;
        rbx(b, M::Slot, &s, 0.0, 3.0, 0.8);
        let inner = Rect::new(s.x + 7.0, s.y + 9.0, s.w - 14.0, s.h - 18.0);
        bx(b, M::Chip, &inner, 2.9, 3.5);
        // Kontaktfeltet: et rutenett av gullpunkter i etikettatlaset.
        face_z(b, M::Label, inner.x + 1.0, -inner.y - inner.h + 1.0, inner.x + inner.w - 1.0, -inner.y - 1.0, 3.55, Some(region_uv("pins")));
        // Låserammen og hendelen.
        for r in [Rect::new(s.x + 1.0, s.y + 1.5, s.w - 2.0, 6.0), Rect::new(s.x + 1.0, s.y + s.h - 7.5, s.w - 2.0, 6.0), Rect::new(s.x + 1.0, s.y + 7.0, 5.0, s.h - 14.0), Rect::new(s.x + s.w - 6.0, s.y + 7.0, 5.0, s.h - 14.0)] {
            rbx(b, M::SlotSteel, &r, 3.0, 5.4, 0.6);
        }
        mat(b, M::Zinc);
        let x = (s.x + s.w + 1.6) as f32;
        tube(b, &[Vec3::new(x, -s.y as f32 - 4.0, 2.6), Vec3::new(x, -(s.y + s.h) as f32 + 6.0, 2.6), Vec3::new(x + 1.5, -(s.y + s.h) as f32 + 2.0, 3.6)], 1.0, 8);
        for (dx, dy) in [(3.5, 4.5), (s.w - 3.5, 4.5), (3.5, s.h - 4.5), (s.w - 3.5, s.h - 4.5)] {
            screw(b, s.x + dx, -(s.y + dy), 5.3, 2.4);
        }
    });
    part(m, Comp::Chipset, Sub::PchSink, &|b| {
        let r = bd.chipset;
        // Kantet plate med avskårne hjørner, karbonfelt og en lysspalte på skrå.
        let (x0, x1, y0, y1) = (r.x, r.x + r.w, -r.y - r.h, -r.y);
        let c = r.w.min(r.h) * 0.2;
        mat(b, M::AluDark);
        b.extrude_convex(&[[x0, y0], [x1 - c, y0], [x1, y0 + c], [x1, y1], [x0 + c, y1], [x0, y1 - c]], 1.6, 9.0, true, true, true);
        let i = 2.2;
        mat(b, M::Carbon);
        b.extrude_convex(&[[x0 + i, y0 + i], [x1 - c - i * 0.5, y0 + i], [x1 - i, y0 + c + i * 0.5], [x1 - i, y1 - i], [x0 + c + i * 0.5, y1 - i], [x0 + i, y1 - c - i * 0.5]], 8.9, 10.6, true, false, true);
        let k = (r.w - 14.0).min(r.h - 14.0);
        let u = region_uv("chipset");
        face_z(b, M::LabelMetal, r.cx() - k * 0.42, -r.cy() - k * 0.42, r.cx() + k * 0.42, -r.cy() + k * 0.42, 10.7, Some(u));
        mat(b, M::Led);
        for (a, e) in [([x1 - c - 1.4, y0 + 0.9], [x1 - 0.9, y0 + c + 1.4]), ([x0 + 0.9, y1 - c - 1.4], [x0 + c + 1.4, y1 - 0.9])] {
            let d = [e[0] - a[0], e[1] - a[1]];
            let l = d[0].hypot(d[1]);
            let n = [-d[1] / l * 0.55, d[0] / l * 0.55];
            b.quad([a[0] - n[0], a[1] - n[1], 10.75], [e[0] - n[0], e[1] - n[1], 10.75], [e[0] + n[0], e[1] + n[1], 10.75], [a[0] + n[0], a[1] + n[1], 10.75], [0.0, 0.0, 1.0], None);
        }
    });
    part(m, Comp::DimmSlots, Sub::BrdDimm, &|b| {
        for (i, r) in bd.dimm.iter().enumerate() {
            bx(b, if i % 2 == 1 { M::Slot } else { M::Choke }, &Rect::new(r.x + 0.5, r.y + 5.0, r.w - 1.0, r.h - 10.0), 0.0, 5.2);
            bx(b, M::Dark, &Rect::new(r.x + r.w / 2.0 - 0.9, r.y + 6.0, 1.8, r.h - 12.0), 5.1, 5.35);
            for y in [r.y, r.y + r.h - 7.0] {
                rbx(b, M::Slot, &Rect::new(r.x, y, r.w, 7.0), 0.0, 9.6, 0.7);
            }
        }
    });
    for (sub, n0, n1) in [(Sub::BrdX16, 0, 1), (Sub::BrdPcie, 1, usize::MAX)] {
        if bd.x16.len() + bd.x1.len() <= n0 {
            continue;
        }
        part(m, Comp::Pcie, sub, &|b| {
        for (i, r) in bd.x16.iter().chain(&bd.x1).enumerate().filter(|(i, _)| *i >= n0 && *i < n1) {
            bx(b, M::Slot, r, 0.0, 10.6);
            bx(b, M::Dark, &Rect::new(r.x + 2.0, r.y + r.h / 2.0 - 1.0, r.w - 4.0, 2.0), 10.5, 10.75);
            bx(b, M::Slot, &Rect::new(r.x + 13.6, r.y, 1.8, r.h), 10.0, 10.9);
            // Det øverste sporet er forsterket med stål.
            if i == 0 {
                for y in [r.y - 0.5, r.y + r.h - 0.3] {
                    bx(b, M::SlotSteel, &Rect::new(r.x - 0.5, y, r.w + 1.0, 0.8), 0.0, 10.8);
                }
                for k in 0..6 {
                    let x = r.x + 4.0 + 15.0 * f64::from(k);
                    bx(b, M::SlotSteel, &Rect::new(x, r.y - 1.4, 3.0, 1.0), 0.0, 2.0);
                }
                rbx(b, M::White, &Rect::new(r.x + r.w, r.y + 0.6, 7.0, r.h - 1.2), 0.0, 13.0, 0.8);
            }
        }
        });
    }
    part(m, Comp::M2, Sub::BrdM2, &|b| {
        for r in &bd.m2 {
            rbx(b, M::Slot, &Rect::new(r.x - 3.0, r.y + 0.5, 6.0, r.h - 1.0), 0.0, 4.2, 0.5);
            screw(b, r.x + r.w - 2.0, -r.cy(), 1.6, 2.2);
            mat(b, M::Gold);
            b.cylinder(r.x + r.w - 2.0, -r.cy(), 2.6, 0.0, 1.8, 6, (false, true), None, None);
        }
    });
    part(m, Comp::Sata, Sub::BrdSata, &|b| {
        for r in &bd.sata {
            rbx(b, M::Slot, r, 0.0, 8.8, 0.6);
            // To åpninger ut mot kanten.
            for z in [1.6, 5.2] {
                cube(b, M::Dark, [r.x + r.w - 0.1, -r.y - r.h + 2.0, z], [r.x + r.w + 0.15, -r.y - 2.0, z + 2.2]);
                cube(b, M::Gold, [r.x + r.w + 0.1, -r.y - r.h + 3.4, z + 0.5], [r.x + r.w + 0.25, -r.y - 4.4, z + 0.9]);
            }
        }
    });
    part(m, Comp::Atx24, Sub::BrdAtx24, &|b| socket_block(b, &bd.atx24, 2, 12));
    part(m, Comp::Eps, Sub::BrdEps, &|b| {
        for r in &bd.eps {
            socket_block(b, r, 4, 2);
        }
    });
    part(m, Comp::Battery, Sub::BrdBattery, &|b| {
        let (x, y) = (bd.battery.0, -bd.battery.1);
        mat(b, M::Slot);
        b.cylinder(x, y, 11.6, 0.0, 2.6, 40, (false, true), None, None);
        mat(b, M::Nickel);
        b.cylinder(x, y, 10.0, 2.0, 4.6, 44, (false, false), None, Some(9.7));
        mat(b, M::LabelMetal);
        b.disc(x, y, 9.7, 4.6, 1.0, 44, Some(region_uv("cr2032")), 0.0);
        cube(b, M::SlotSteel, [x - 2.4, y + 6.4, 4.4], [x + 2.4, y + 12.4, 5.2]);
        cube(b, M::SlotSteel, [x - 2.4, y + 11.4, 0.0], [x + 2.4, y + 12.4, 5.2]);
    });
    part(m, Comp::Audio, Sub::AudioCaps, &|b| {
        for (x, y, r) in &bd.audio_caps {
            mat(b, M::Gold);
            b.cylinder(*x, -*y, *r, 0.0, 10.0, 24, (false, true), None, None);
            mat(b, M::Dark);
            b.disc(*x, -*y, *r * 0.5, 10.05, 1.0, 3, None, *r * 0.36);
        }
    });
    part(m, Comp::Audio, Sub::AudioChip, &|b| {
        let a = bd.audio;
        // Lydbrikken under skjerm.
        let k = Rect::new(a.x + 4.0, a.y + 4.0, 12.0, 12.0);
        rbx(b, M::Brushed, &k, 0.0, 2.6, 0.6);
        face_z(b, M::LabelMetal, k.x + 1.0, -k.y - 11.0, k.x + 11.0, -k.y - 1.0, 2.7, Some(region_uv("audio")));
    });
    part(m, Comp::Bios, Sub::BrdBios, &|b| {
        let r = bd.bios;
        rbx(b, M::Chip, &r, 0.4, 2.2, 0.3);
        mat(b, M::Zinc);
        for i in 0..4 {
            let x = r.x + 0.9 + (r.w - 2.3) * f64::from(i) / 3.0;
            b.boxs([x + 0.25, -r.y + 0.6, 0.3], [0.5, 1.6, 0.4]);
            b.boxs([x + 0.25, -r.y - r.h - 0.6, 0.3], [0.5, 1.6, 0.4]);
        }
        face_z(b, M::Label, r.x + 0.4, -r.y - r.h + 0.4, r.x + r.w - 0.4, -r.y - 0.4, 2.25, Some(region_uv("bios")));
    });
    part(m, Comp::Headers, Sub::BrdHeaders, &|b| {
        for r in &bd.headers {
            bx(b, M::Slot, r, 0.0, 2.6);
            let (nx, ny) = (((r.w / 2.6) as usize).max(1), ((r.h / 2.6) as usize).max(1));
            mat(b, M::Gold);
            for i in 0..nx {
                for j in 0..ny {
                    b.boxs([r.x + r.w * (i as f64 + 0.5) / nx as f64, -(r.y + r.h * (j as f64 + 0.5) / ny as f64), 5.0], [0.65, 0.65, 6.0]);
                }
            }
        }
    });
    part(m, Comp::Io, Sub::BrdIo, &|b| rear_io(b, &bd));
}

/// En karbonkledd kjøler med skråkant og ribber i siden. `tall`: står langs
/// bakpanelet.
pub(super) fn carbon_sink(b: &mut MeshBuilder, r: &Rect, tall: bool) {
    let (long, wide) = if tall { (r.h, r.w) } else { (r.w, r.h) };
    // Lokalt: x langs kjøleren, y på tvers, z ut fra kortet.
    let at = if tall { shift(r.cx(), -r.cy(), 0.0) * Mat4::from_rotation_z(-std::f32::consts::FRAC_PI_2) } else { shift(r.cx(), -r.cy(), 0.0) };
    b.with(at, |b| {
        let (l, w) = (long / 2.0, wide / 2.0);
        round(b, M::AluDark, [-l, -w, 1.2], [l, w, 7.0], 0.8);
        let n = (long / 5.2) as usize;
        let pitch = (long - 3.0) / n as f64;
        for i in 0..n {
            let x = -l + 1.5 + pitch * i as f64;
            cube(b, M::AluDark, [x, -w + 0.5, 6.8], [x + pitch * 0.55, w - 0.5, 19.0]);
        }
        // Dekselet: tverrsnittet er skåret av på den ene siden.
        let turn = Mat4::from_cols(glam::Vec4::Y, glam::Vec4::Z, glam::Vec4::X, glam::Vec4::W);
        b.with(turn, |b| {
            mat(b, M::Carbon);
            b.extrude_convex(&[[-w, 18.5], [w, 18.5], [w, 22.0], [w * 0.45, 27.0], [-w, 27.0]], -l, l, true, true, true);
            mat(b, M::Brushed);
            let (a, e) = (w * 0.72, w * 0.9);
            let z = |y: f64| 27.06 - (y - w * 0.45) / (w * 0.55) * 5.0;
            b.quad([a, z(a), -l + 6.0], [e, z(e), -l + 6.0], [e, z(e), l - 6.0], [a, z(a), l - 6.0], [0.6, 0.8, 0.0], None);
        });
        // Tre skrå spor som deler flaten.
        for k in [-1.0, 0.0, 1.0] {
            let x = l * 0.34 + 4.0 * k;
            let (y0, y1) = (-w + 0.8, w * 0.4);
            mat(b, M::Dark);
            b.quad([x - 3.0, y0, 27.05], [x - 1.8, y0, 27.05], [x + 1.2, y1, 27.05], [x, y1, 27.05], [0.0, 0.0, 1.0], None);
        }
        for x in [-l + 4.0, l - 4.0] {
            screw(b, x, -w * 0.3, 27.0, 1.7);
        }
    });
}

/// Småbrikkene på kortet: hva de er, og hvor de sitter.
pub fn small_chips(form: Form) -> Vec<(Sub, Rect)> {
    let v: &[(Sub, [f64; 4])] = match form {
        Form::Itx => &[(Sub::VrmPwm, [114.0, 22.0, 6.0, 6.0]), (Sub::SuperIo, [112.0, 95.0, 9.0, 9.0]), (Sub::BrdLan, [40.5, 146.0, 6.0, 6.0]), (Sub::DebugLed, [150.0, 1.5, 4.0, 11.0])],
        Form::Matx => &[(Sub::VrmPwm, [141.0, 49.0, 7.0, 7.0]), (Sub::SuperIo, [206.0, 159.0, 10.0, 10.0]), (Sub::BrdLan, [18.0, 164.0, 10.0, 10.0]), (Sub::DebugLed, [222.0, 16.0, 5.0, 14.0])],
        Form::Atx => &[(Sub::VrmPwm, [141.0, 49.0, 7.0, 7.0]), (Sub::SuperIo, [146.0, 238.0, 10.0, 10.0]), (Sub::BrdLan, [18.0, 164.0, 10.0, 10.0]), (Sub::DebugLed, [222.0, 16.0, 5.0, 14.0])],
    };
    v.iter().map(|(s, r)| (*s, Rect::new(r[0], r[1], r[2], r[3]))).collect()
}

pub(super) fn capacitor(b: &mut MeshBuilder, x: f64, y: f64, r: f64, h: f64) {
    mat(b, M::Slot);
    b.cylinder(x, y, r + 0.3, 0.0, 1.0, 20, (false, true), None, None);
    mat(b, M::CapTop);
    b.cylinder(x, y, r, 1.0, h, 20, (false, true), None, None);
    mat(b, M::Slot);
    // Merkingen av minuspolen dekker en flik av toppen.
    b.disc(x, y, r * 0.98, h + 0.05, 1.0, 20, None, r * 0.62);
}

/// Strømkontakt med rader av hull.
pub(super) fn socket_block(b: &mut MeshBuilder, r: &Rect, nx: usize, ny: usize) {
    round(b, M::Slot, [r.x, -r.y - r.h, 0.0], [r.x + r.w, -r.y, 12.0], 0.7);
    mat(b, M::Dark);
    let (px, py) = (r.w / nx as f64, r.h / ny as f64);
    for i in 0..nx {
        for j in 0..ny {
            let (x, y) = (r.x + px * (i as f64 + 0.5), -(r.y + py * (j as f64 + 0.5)));
            let s = px.min(py) * 0.36;
            b.quad([x - s, y - s, 12.06], [x + s, y - s, 12.06], [x + s, y + s, 12.06], [x - s, y + s, 12.06], [0.0, 0.0, 1.0], None);
        }
    }
    cube(b, M::Slot, if ny > nx { [r.x - 1.4, -r.cy() - 3.0, 5.0] } else { [r.cx() - 3.0, -r.y - r.h - 1.4, 5.0] }, if ny > nx { [r.x, -r.cy() + 3.0, 13.0] } else { [r.cx() + 3.0, -r.y - r.h, 13.0] });
}

fn rear_io(b: &mut MeshBuilder, bd: &layout::Board) {
    let io = bd.io;
    // Portene bak: stablet USB, nettverk, skjerm og lyd.
    let mut y = io.y + 3.0;
    let end = io.y + io.h - 3.0;
    let port = |b: &mut MeshBuilder, y: f64, h: f64, z0: f64, z1: f64, inner: M| {
        cube(b, M::Zinc, [-2.0, -y - h, z0], [19.0, -y, z1]);
        cube(b, M::Dark, [-2.2, -y - h + 1.0, z0 + 1.0], [-1.95, -y - 1.0, z1 - 1.0]);
        cube(b, inner, [-2.3, -y - h + 2.4, (z0 + z1) / 2.0 - 0.8], [-2.0, -y - 2.4, (z0 + z1) / 2.0 + 0.8]);
    };
    let blocks: &[(f64, M)] = &[(14.5, M::Dark), (14.5, M::PortBlue), (16.0, M::PortBlue), (16.0, M::Dark), (14.5, M::PortBlue)];
    for (h, inner) in blocks {
        if y + h > end - 24.0 {
            break;
        }
        port(b, y, *h, 1.0, 8.6, *inner);
        port(b, y, *h, 9.4, 17.0, *inner);
        y += h + 2.4;
    }
    // Tre lydkontakter nederst.
    let mut ay = end - 6.0;
    for col in [M::PortPink, M::PortGreen, M::PortBlue] {
        if ay < y + 4.0 {
            break;
        }
        b.with(shift(0.0, -ay, 0.0) * wall_x(-2.0, -1.0), |b| {
            for z in [7.0, 20.0] {
                mat(b, col);
                b.cylinder(z, 0.0, 4.2, -14.0, 0.0, 20, (false, false), None, None);
                b.disc(z, 0.0, 4.2, 0.0, 1.0, 20, None, 2.0);
                mat(b, M::Dark);
                b.disc(z, 0.0, 2.0, -0.4, 1.0, 16, None, 0.0);
            }
        });
        ay -= 12.0;
    }
    // Dekselet over portene, med skråkant og merke.
    let (x0, x1, y0, y1) = (3.0, io.x + io.w, -io.y - io.h, -io.y);
    mat(b, M::Black);
    b.with(Mat4::from_cols(glam::Vec4::X, glam::Vec4::Z, glam::Vec4::NEG_Y, glam::Vec4::W), |b| {
        // Lokalt: x langs kortet, y ut fra kortet, z nedover langs kanten.
        b.extrude_convex(&[[x0, 18.2], [x1, 18.2], [x1, 27.0], [x1 - 6.0, 33.5], [x0, 33.5]], -y1, -y0, true, true, true);
    });
    cube(b, M::Black, [x1 - 2.0, y0, 0.0], [x1, y1, 19.0]);
    let uv = region_uv("io");
    let (w, len) = (x1 - 6.0 - x0 - 5.0, (y1 - y0) * 0.86);
    let cy = (y0 + y1) / 2.0;
    mat(b, M::Label);
    // Teksten leses nedenfra og opp.
    let (a, e) = (x0 + 2.5, x0 + 2.5 + w);
    b.quad([e, cy - len / 2.0, 33.6], [e, cy + len / 2.0, 33.6], [a, cy + len / 2.0, 33.6], [a, cy - len / 2.0, 33.6], [0.0, 0.0, 1.0], Some([[uv[0], uv[1]], [uv[2], uv[1]], [uv[2], uv[3]], [uv[0], uv[3]]]));
    mat(b, M::Led);
    b.quad([x1 - 5.7, y0 + 6.0, 33.3], [x1 - 4.6, y0 + 6.0, 32.1], [x1 - 4.6, y1 - 6.0, 32.1], [x1 - 5.7, y1 - 6.0, 33.3], [0.7, 0.0, 0.7], None);
}

// ---------------------------------------------------------------- delene i sporene

/// Samme illustrative kontaktmønster som i sokkelen. Ett felt i
/// etikettatlaset holder også når prosessoren vises alene.
pub(super) fn cpu_contacts(b: &mut MeshBuilder) {
    b.with(Mat4::from_rotation_y(std::f32::consts::PI), |b| {
        face_z(b, M::Label, -18.0, -21.0, 18.0, 21.0, 0.03, Some(region_uv("pins")));
    });
}

pub(super) fn processor(m: &mut Model) {
    let c = m.case.clone();
    let s = c.board.socket;
    m.add(Comp::Cpu, Layer::Cpu, |b| {
        b.with(shift(c.bx + s.cx(), c.by - s.cy(), c.bz + 3.6), |b| {
            let (w, h) = (39.0, 45.0);
            cube(b, M::Pcb, [-w / 2.0, -h / 2.0, 0.0], [w / 2.0, h / 2.0, 1.4]);
            cpu_contacts(b);
            // Kondensatorer langs kanten av underlaget.
            for i in 0..9 {
                let x = -w / 2.0 + 4.0 + 3.9 * f64::from(i);
                for y in [-h / 2.0 + 1.4, h / 2.0 - 1.4] {
                    cube(b, M::CapTop, [x - 0.8, y - 0.5, 1.3], [x + 0.8, y + 0.5, 2.0]);
                }
            }
            // Varmesprederen: bred fot og hevet midtfelt.
            round(b, M::Nickel, [-17.4, -20.0, 1.2], [17.4, 20.0, 2.6], 0.6);
            round(b, M::Nickel, [-15.2, -17.6, 2.0], [15.2, 17.6, 4.4], 0.9);
            face_z(b, M::LabelMetal, -14.0, -16.4, 14.0, 16.4, 4.45, Some(region_uv("cpu")));
            mat(b, M::Gold);
            b.quad([-w / 2.0 + 0.6, -h / 2.0 + 0.6, 1.45], [-w / 2.0 + 3.0, -h / 2.0 + 0.6, 1.45], [-w / 2.0 + 0.6, -h / 2.0 + 3.0, 1.45], [-w / 2.0 + 0.6, -h / 2.0 + 0.6, 1.45], [0.0, 0.0, 1.0], None);
        });
    })
    .sub = Some(Sub::BrdCpu);
}

/// Sporene brikkene står i: én i spor 2, to i 2 og 4, fire i alle.
pub fn ram_slots(cfg: &Config) -> Vec<usize> {
    let n = if cfg.form == Form::Itx { 2 } else { 4 };
    match (cfg.ram, n) {
        (1, 2) => vec![1],
        (1, _) => vec![1],
        (_, 2) => vec![0, 1],
        (2, _) => vec![1, 3],
        _ => vec![0, 1, 2, 3],
    }
}

pub(super) fn memory(m: &mut Model, cfg: &Config) {
    let c = m.case.clone();
    let mesh = m.mesh(|b| {
        let len = 133.0;
        let (y0, y1) = (-len / 2.0, len / 2.0);
        cube(b, M::Pcb, [-0.65, y0, 0.0], [0.65, y1, 31.0]);
        // Kontaktene nederst, med hakk.
        for sx in [-1.0, 1.0] {
            mat(b, M::Gold);
            let x = sx * 0.72;
            for (a, e) in [(y0 + 3.0, -3.0), (0.6, y1 - 3.0)] {
                b.quad([x, a, 0.4], [x, e, 0.4], [x, e, 4.0], [x, a, 4.0], [sx, 0.0, 0.0], None);
            }
        }
        // Kjøleribben på hver side: plate, tre langsgående trinn og skråkuttet topp.
        for sx in [-1.0, 1.0] {
            let f = if sx < 0.0 { Mat4::from_rotation_z(std::f32::consts::PI) } else { Mat4::IDENTITY };
            b.with(f, |b| {
                round(b, M::AluDark, [0.7, y0 + 0.6, 6.0], [2.7, y1 - 0.6, 36.0], 0.5);
                for (a, e, z0, z1) in [(y0 + 6.0, y0 + 40.0, 11.0, 33.0), (y1 - 40.0, y1 - 6.0, 11.0, 33.0)] {
                    for k in 0..7 {
                        let y = a + (e - a) * f64::from(k) / 7.0;
                        cube(b, M::AluDark, [2.6, y, z0 + f64::from(k % 2) * 1.5], [3.4, y + 2.8, z1]);
                    }
                }
                round(b, M::Brushed, [2.6, -24.0, 13.0], [3.2, 24.0, 30.0], 0.25);
                mat(b, M::LabelMetal);
                let u = region_uv("ram");
                b.quad([3.25, -21.0, 14.5], [3.25, 21.0, 14.5], [3.25, 21.0, 28.5], [3.25, -21.0, 28.5], [1.0, 0.0, 0.0], Some([[u[0], u[1]], [u[2], u[1]], [u[2], u[3]], [u[0], u[3]]]));
            });
        }
        // Lysdiffusoren langs toppen, delt i felt, mellom to skinner.
        round(b, M::Led, [-2.1, y0 + 5.0, 34.0], [2.1, y1 - 5.0, 40.4], 1.2);
        for sx in [-1.0, 1.0] {
            round(b, M::AluDark, [sx * 2.7 - 0.55, y0 + 2.0, 33.0], [sx * 2.7 + 0.55, y1 - 2.0, 39.0], 0.4);
        }
        for y in [y0 + 3.0, -1.6, y1 - 6.2] {
            round(b, M::AluDark, [-3.1, y, 33.0], [3.1, y + 3.2, 41.0], 0.5);
        }
    });
    for (i, slot) in ram_slots(cfg).into_iter().enumerate() {
        let r = c.board.dimm[slot];
        let p = m.put(Comp::Ram, Layer::Ram(i as u8), mesh, shift(c.bx + r.cx(), c.by - r.cy(), c.bz + 3.2));
        (p.unit, p.sub) = (i as u8, Some(Sub::BrdRam));
    }
}

/// NVMe-diskene og kjøleplatene over dem.
pub(super) fn m2_drives(m: &mut Model, cfg: &Config) {
    let c = m.case.clone();
    let slots = &c.board.m2;
    for (i, r) in slots.iter().enumerate() {
        let at = shift(c.bx + r.x, c.by - r.cy(), c.bz);
        if i < cfg.nvme as usize {
            let p = m.add(Comp::Nvme, Layer::Nvme, |b| {
                b.with(at, |b| {
                    cube(b, M::Pcb, [0.0, -11.0, 2.2], [80.0, 11.0, 3.0]);
                    cube(b, M::Gold, [-2.6, -9.6, 2.3], [0.4, 9.6, 2.9]);
                    round(b, M::Chip, [9.0, -6.5, 2.9], [22.0, 6.5, 4.2], 0.3);
                    cube(b, M::CapTop, [10.6, -4.9, 4.15], [20.4, 4.9, 4.3]);
                    round(b, M::Chip, [25.5, -5.0, 2.9], [34.5, 5.0, 4.0], 0.3);
                    for x in [38.0, 57.0] {
                        round(b, M::Chip, [x, -7.0, 2.9], [x + 16.0, 7.0, 4.2], 0.3);
                    }
                    face_z(b, M::Tag, 24.0, -8.6, 76.0, 8.6, 4.35, tags::disk_uv(Comp::Nvme, i as u8));
                });
            });
            (p.unit, p.sub) = (i as u8, Some(Sub::BrdNvme));
        }
        // Kjøleplaten hører til hovedkortet og løftes over disken.
        m.add(Comp::M2, Layer::M2Cover, |b| {
            b.with(at, |b| {
                round(b, M::AluDark, [3.6, -11.2, 5.0], [r.w - 5.0, 11.2, 10.2], 1.0);
                for k in 0..5 {
                    let x = 7.0 + 2.6 * f64::from(k);
                    cube(b, M::Dark, [x, -9.6, 10.15], [x + 1.0, 9.6, 10.32]);
                }
                face_z(b, M::LabelMetal, 23.0, -8.0, 71.0, 8.0, 10.35, Some(region_uv("m2")));
                screw(b, r.w - 2.0, 0.0, 5.0, 2.4);
            });
        })
        .sub = Some(Sub::M2Shield);
    }
}

fn storage(m: &mut Model, cfg: &Config) {
    let c = m.case.clone();
    let ssd = m.mesh(ssd_body);
    for i in 0..cfg.ssd {
        let p = layout::ssd_center(&c, i as usize);
        let at = shift(p[0], p[1], p[2]);
        m.put(Comp::Ssd, Layer::Ssd(i), ssd, at).unit = i;
        let tag = m.mesh(|b| face_z(b, M::Tag, -SSD[0] / 2.0 + 5.0, -SSD[1] / 2.0 + 9.0, SSD[0] / 2.0 - 5.0, SSD[1] / 2.0 - 7.0, SSD[2] / 2.0 + 0.06, tags::disk_uv(Comp::Ssd, i)));
        m.put(Comp::Ssd, Layer::Ssd(i), tag, at).unit = i;
    }
    let hdd = m.mesh(hdd_body);
    for i in 0..cfg.hdd {
        let p = layout::hdd_center(&c, cfg.hdd, i as usize);
        let at = shift(p[0], p[1], p[2]);
        m.put(Comp::Hdd, Layer::Hdd(i), hdd, at).unit = i;
        let [x, y, z] = HDD.map(|v| v / 2.0);
        let tag = m.mesh(|b| {
            b.with(shift(0.0, y + 0.06, 0.0) * wall_y(0.0, 1.0), |b| face_z(b, M::Tag, -44.0, -z + 8.0, x - 8.0, z - 8.0, 0.0, tags::disk_uv(Comp::Hdd, i)));
            // Det samme navnet på langsiden, som er det du ser i buret.
            face_z(b, M::Tag, -58.0, -7.5, 30.0, 6.5, z + 0.07, Some(tags::side_uv(i)));
        });
        m.put(Comp::Hdd, Layer::Hdd(i), tag, at).unit = i;
    }
    if cfg.hdd > 0 {
        m.add(Comp::Case, Layer::Frame, |b| cage(b, &c, cfg.hdd));
    }
}

fn ssd_body(b: &mut MeshBuilder) {
    let (x, y, z) = (SSD[0] / 2.0, SSD[1] / 2.0, SSD[2] / 2.0);
    round(b, M::Brushed, [-x, -y, -z], [x, y, z], 1.6);
    // Kontakten nederst og monteringsrammen.
    cube(b, M::Dark, [-14.0, -y - 0.2, -2.0], [22.0, -y + 0.1, 1.6]);
    for (sx, sy) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
        screw(b, sx * (x + 3.6), sy * (y - 12.0), -z - 1.2, 2.6);
        cube(b, M::PaintDark, [sx * (x + 3.6) - 5.0, sy * (y - 12.0) - 6.0, -z - 3.0], [sx * (x + 3.6) + 5.0, sy * (y - 12.0) + 6.0, -z - 1.0]);
    }
}

fn hdd_body(b: &mut MeshBuilder) {
    let [x, y, z] = HDD.map(|v| v / 2.0);
    round(b, M::Alu, [-x, -y, -z], [x, y - 1.6, z], 1.6);
    round(b, M::Brushed, [-x + 1.6, y - 2.0, -z + 1.6], [x - 1.6, y, z - 1.6], 0.8);
    b.with(shift(0.0, y + 0.06, 0.0) * wall_y(0.0, 1.0), |b| {
        for (sx, sy) in [(-1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (1.0, -1.0)] {
            screw(b, sx * (x - 5.0), sy * (z - 5.0), 0.0, 2.4);
        }
    });
    // Skuffen disken sitter i.
    for sz in [-1.0, 1.0] {
        cube(b, M::Black, [-x - 4.0, -y - 2.0, sz * (z + 0.8) - 0.8], [x + 6.0, -y + 4.5, sz * (z + 0.8) + 0.8]);
    }
    round(b, M::Black, [x + 3.0, -y - 2.0, -z - 1.6], [x + 9.0, y - 2.0, z + 1.6], 1.4);
    cube(b, M::Dark, [-x - 0.2, -y + 4.0, -20.0], [-x + 0.2, -y + 11.0, 22.0]);
    for k in [48.0, 62.0] {
        mat(b, M::Dark);
        b.with(shift(k, 1.0, z + 0.05), |b| {
            b.disc(0.0, 0.0, 1.7, 0.0, 1.0, 14, None, 0.0);
        });
    }
}

/// Buret harddiskene står i: fire stolper og en skinne under hver disk.
fn cage(b: &mut MeshBuilder, c: &Case, n: u8) {
    let [x, y, z] = HDD.map(|v| v / 2.0);
    for deep in 0..2 {
        let mine: Vec<[f64; 3]> = (0..n as usize).map(|i| layout::hdd_center(c, n, i)).filter(|p| (p[2] < 0.0) == (deep == 1)).collect();
        let (Some(first), Some(top)) = (mine.first(), mine.iter().map(|p| p[1]).max_by(f64::total_cmp)) else { continue };
        let (y0, y1) = (-c.h / 2.0 + WALL, top + y + 1.0);
        for sx in [-1.0, 1.0] {
            for sz in [-1.0, 1.0] {
                let (px, pz) = (first[0] + sx * (x - 8.0), first[2] + sz * (z + 2.9));
                cube(b, M::PaintDark, [px - 5.0, y0, pz - 0.7], [px + 5.0, y1, pz + 0.7]);
            }
        }
        for p in &mine {
            for sz in [-1.0, 1.0] {
                let pz = first[2] + sz * (z + 2.4);
                cube(b, M::Zinc, [p[0] - x + 2.0, p[1] - y - 3.4, pz - 1.0], [p[0] + x - 2.0, p[1] - y - 2.2, pz + 1.0]);
            }
        }
    }
}

// ---------------------------------------------------------------- kjølingen

/// Kjølefestet over prosessoren (z over kretskortet).
pub const COOLER_Z: f64 = 8.1;

/// Festebøylen med fire fjærskruer.
pub(super) fn pump_bracket(b: &mut MeshBuilder) {
    for k in 0..4 {
        b.with(Mat4::from_rotation_z((45.0 + 90.0 * k as f32).to_radians()), |b| {
            round(b, M::Zinc, [26.0, -6.0, 3.2], [49.0, 6.0, 5.6], 0.8);
            mat(b, M::AluDark);
            b.cylinder(44.0, 0.0, 4.6, 2.0, 15.0, 22, (true, true), None, Some(4.0));
            mat(b, M::Dark);
            b.disc(44.0, 0.0, 1.8, 15.05, 1.0, 6, None, 0.0);
        });
    }
}

fn pump(m: &mut Model) {
    let p = m.case.socket();
    m.add(Comp::Pump, Layer::Cooler, |b| {
        b.with(shift(p[0], p[1], p[2] + COOLER_Z), |b| {
            round(b, M::Copper, [-27.0, -27.0, 0.0], [27.0, 27.0, 3.4], 0.7);
            pump_bracket(b);
            mat(b, M::Black);
            b.cylinder(0.0, 0.0, 34.0, 3.4, 9.0, 64, (true, false), None, Some(36.0));
            b.cylinder(0.0, 0.0, 36.0, 9.0, 40.0, 64, (false, false), None, Some(35.0));
            mat(b, M::Led);
            b.cylinder(0.0, 0.0, 35.2, 40.0, 42.4, 64, (false, false), None, Some(35.0));
            mat(b, M::BlackGloss);
            b.cylinder(0.0, 0.0, 35.2, 42.4, 46.5, 64, (false, false), None, Some(33.0));
            b.disc(0.0, 0.0, 33.0, 46.5, 1.0, 64, None, 30.0);
            mat(b, M::Lcd);
            b.disc(0.0, 0.0, 30.0, 46.4, 1.0, 64, Some([0.0, 0.0, 1.0, 1.0]), 0.0);
            // Vinkelstusser ut mot RAM-siden.
            for (o, d) in pump_ports() {
                let (o, d) = (v3(o), v3(d));
                mat(b, M::AluDark);
                tube(b, &[Vec3::new(o.x * 0.86, o.y, o.z), o], 7.6, 20);
                tube(b, &[o - d * 3.0, o + d * 3.0, o + d * 9.0], 7.0, 20);
                mat(b, M::Nickel);
                tube(b, &[o + d * 9.0, o + d * 12.0], 7.4, 20);
            }
        });
    });
}

/// Slangestussene på pumpen (lokalt): punkt og retning.
pub(super) fn pump_ports() -> [([f64; 3], [f64; 3]); 2] {
    let d = [0.5, 0.5, std::f64::consts::FRAC_1_SQRT_2];
    [([38.0, 11.0, 24.0], d), ([38.0, -11.0, 24.0], d)]
}

fn radiator(m: &mut Model, cfg: &Config, frame: usize, rotor: usize) {
    let r = layout::radiator(cfg.radiator);
    let place = layout::rad_place(&m.case, cfg);
    let dir = if cfg.mount == Mount::Front { 1.0 } else { -1.0 };
    let mesh = m.mesh(|b| {
        let (hl, hw, ht) = (r.len / 2.0, r.wid / 2.0, RAD_T / 2.0);
        let core = r.fan * r.fans as f64 / 2.0 - 1.0;
        // Lamellpakken mellom flate rør (mønster i skyggeleggeren).
        cube(b, M::RadCore, [-core, -hw + 3.0, -ht + 2.0], [core, hw - 3.0, ht - 2.0]);
        for sy in [-1.0, 1.0] {
            cube(b, M::Black, [-core, sy * (hw - 1.5) - 1.5, -ht], [core, sy * (hw - 1.5) + 1.5, ht]);
        }
        // Endekamrene.
        for sx in [-1.0, 1.0] {
            let (a, e) = if sx < 0.0 { (-hl, -core) } else { (core, hl) };
            round(b, M::Black, [a, -hw, -ht], [e, hw, ht], 3.4);
        }
        // Festepunkter til viftene mellom hver vifte.
        for k in 0..=r.fans {
            let x = (-core + 1.4 + (2.0 * core - 2.8) * k as f64 / r.fans as f64).clamp(-core, core);
            for z in [-ht, ht - 1.0] {
                cube(b, M::Black, [x - 1.4, -hw + 2.0, z], [x + 1.4, hw - 2.0, z + 1.0]);
            }
        }
        for (o, d) in rad_ports(&r, dir) {
            let (o, d) = (v3(o), v3(d));
            mat(b, M::AluDark);
            tube(b, &[o - d * 9.0, o - d * 2.0], 8.2, 20);
            mat(b, M::Nickel);
            tube(b, &[o - d * 3.0, o + d * 2.0], 7.2, 20);
        }
        // Påfyllingsskruen.
        mat(b, M::AluDark);
        b.with(shift(-hl + 9.0, 0.0, 0.0), |b| {
            b.cylinder(0.0, 24.0, 4.0, ht - 0.2, ht + 1.4, 6, (false, true), None, None);
        });
    });
    m.put(Comp::Radiator, Layer::Rad, mesh, place.m);
    let start = -(r.fan * (r.fans as f64 - 1.0)) / 2.0;
    for i in 0..r.fans {
        let x = start + r.fan * i as f64;
        fan(m, Comp::Push, Layer::Push, frame, rotor, place.m * shift(x, 0.0, place.push), r.fan);
        if cfg.push_pull {
            fan(m, Comp::Pull, Layer::Pull, frame, rotor, place.m * shift(x, 0.0, place.pull), r.fan);
        }
    }
}

/// Slangestussene på radiatoren (lokalt).
pub(super) fn rad_ports(r: &layout::Rad, dir: f64) -> [([f64; 3], [f64; 3]); 2] {
    let x = r.len / 2.0 - 9.4;
    let z = dir * (RAD_T / 2.0 + 8.0);
    [([x, 21.0, z], [0.0, 0.0, dir]), ([x, -21.0, z], [0.0, 0.0, dir])]
}

pub const TOWER_H: f64 = 150.0;

/// Foten med festebøylen.
pub(super) fn air_base(b: &mut MeshBuilder) {
    round(b, M::Copper, [-20.0, -21.0, 0.0], [20.0, 21.0, 4.0], 0.6);
    round(b, M::Alu, [-19.0, -20.0, 4.0], [19.0, 20.0, 15.0], 0.8);
    round(b, M::Zinc, [-8.0, -45.0, 7.0], [8.0, 45.0, 9.4], 0.7);
    for y in [-40.0, 40.0] {
        mat(b, M::AluDark);
        b.cylinder(0.0, y, 4.4, 2.0, 17.0, 20, (true, true), None, None);
    }
}

/// Seks varmerør i U-form gjennom foten og opp i lamellene.
pub(super) fn air_pipes(b: &mut MeshBuilder) {
    for i in 0..6 {
        let k = f64::from(i);
        let x = -15.0 + 6.0 * k;
        let out = 34.0 + 13.0 * f64::from((i + 1) % 2);
        let mut pts = vec![Vec3::new(x as f32, -14.0, 7.0)];
        mat(b, M::Copper);
        for s in [1.0f32, -1.0] {
            pts.clear();
            let (o, x) = (out as f32, x as f32);
            pts.push(Vec3::new(x, 8.0 * s, 7.0));
            pts.push(Vec3::new(x, (o - 13.0) * s, 7.0));
            for j in 0..=8 {
                let a = j as f32 / 8.0 * std::f32::consts::FRAC_PI_2;
                pts.push(Vec3::new(x, (o - 13.0 + 13.0 * a.sin()) * s, 20.0 - 13.0 * a.cos()));
            }
            pts.push(Vec3::new(x, o * s, TOWER_H as f32 - 2.0));
            tube(b, &pts, 3.0, 14);
            b.with(shift(f64::from(x), f64::from(o * s), 0.0), |b| {
                b.cylinder(0.0, 0.0, 3.0, TOWER_H - 2.0, TOWER_H + 1.0, 14, (false, true), None, Some(1.6));
            });
        }
    }
}

/// Lamellpakken.
pub(super) fn air_fins(b: &mut MeshBuilder) {
    let n = 44;
    for i in 0..n {
        let z = 38.0 + (TOWER_H - 42.0) * f64::from(i) / f64::from(n - 1);
        cube(b, M::Alu, [-24.0, -62.0, z], [24.0, 62.0, z + 0.55]);
    }
    for y in [-62.0, 61.4] {
        cube(b, M::Alu, [-8.0, y, 38.0], [8.0, y + 0.6, TOWER_H - 4.0]);
    }
    round(b, M::Black, [-24.6, -62.4, TOWER_H - 3.6], [24.6, 62.4, TOWER_H - 0.6], 0.9);
}

fn air_cooler(m: &mut Model, frame: usize, rotor: usize) {
    let p = m.case.socket();
    let at = shift(p[0], p[1], p[2] + COOLER_Z);
    m.add(Comp::AirCooler, Layer::Cooler, |b| {
        b.with(at, |b| {
            air_base(b);
            air_pipes(b);
            air_fins(b);
        });
    });
    // Viften blåser bakover (−x), midt på lamellene.
    let turn = Mat4::from_cols(glam::Vec4::Z, glam::Vec4::Y, glam::Vec4::NEG_X, glam::Vec4::W);
    fan(m, Comp::AirCooler, Layer::Cooler, frame, rotor, at * shift(24.6 + FAN_T / 2.0 + 0.6, 0.0, 91.0) * turn, 120.0);
}

// ---------------------------------------------------------------- skjermkortet

/// Skjermkortets lokale mål: x langs kortet (−: brakett), y tykkelsen (−:
/// viftene) og z ut fra hovedkortet.
fn graphics(m: &mut Model, cfg: &Config, rotor: usize) {
    let c = m.case.clone();
    let [l, h, t] = layout::gpu_size(cfg.gpu_fans);
    let g = layout::gpu_center(&c, cfg);
    let at = shift(g[0], g[1], g[2]);
    let (hl, hh, ht) = (l / 2.0, h / 2.0, t / 2.0);
    let n = cfg.gpu_fans as usize;
    let r = if n == 3 { 45.0 } else { 47.5 };
    let step = (l - 10.0) / n as f64;
    let fx: Vec<f64> = (0..n).map(|i| -hl + 6.0 + step * (i as f64 + 0.5)).collect();
    let py = 19.0;
    m.add(Comp::Gpu, Layer::Gpu, |b| {
        b.with(at, |b| {
            // Kretskortet med kontaktene mot PCIe-sporet.
            cube(b, M::Pcb, [-hl + 3.0, py - 0.8, -hh + 3.0], [hl - 26.0, py + 0.8, hh - 8.0]);
            let sx = c.bx + c.board.x16[0].x - g[0];
            cube(b, M::Pcb, [sx + 1.0, py - 0.8, -hh - 7.0], [sx + 88.0, py + 0.8, -hh + 4.0]);
            for (a, e) in [(sx + 2.0, sx + 13.4), (sx + 15.6, sx + 87.0)] {
                cube(b, M::Gold, [a, py - 0.95, -hh - 6.6], [e, py + 0.95, -hh - 0.5]);
            }
            // Bakplaten med navnet, åpen i enden så luften går gjennom.
            b.with(wall_y(ht, 1.0), |b| {
                // Lokal y = −z.
                let hole = Rect::new(hl - 62.0, -hh + 20.0, 50.0, h - 40.0);
                plate(b, M::Brushed, -hl + 2.0, -hh + 2.0, hl, hh - 2.0, 1.6, &[hole]);
                cube(b, M::Honey, [hole.x, hole.y, -1.4], [hole.x + hole.w, hole.y + hole.h, -0.6]);
                let w = (l - 90.0).min(210.0);
                let x0 = -hl + 14.0;
                face_z(b, M::LabelMetal, x0, -w * 0.15, x0 + w, w * 0.15, 0.08, Some(region_uv("gpuback")));
                for (x, y) in [(-hl + 9.0, -hh + 9.0), (-hl + 9.0, hh - 9.0), (hl - 70.0, -hh + 9.0), (hl - 70.0, hh - 9.0), (0.0, -hh + 9.0), (0.0, hh - 9.0)] {
                    screw(b, x, y, 0.0, 2.3);
                }
            });
            // Lamellene inni dekselet, synlige fra endene og mellom viftene.
            cube(b, M::Fins, [-hl + 8.0, -ht + 15.0, -hh + 7.0], [hl - 4.0, py - 2.0, hh - 5.0]);
            for i in 0..4 {
                let z = -hh + 26.0 + 22.0 * f64::from(i);
                mat(b, M::Copper);
                tube(b, &[Vec3::new((hl - 8.0) as f32, 3.0, z as f32), Vec3::new((hl - 0.6) as f32, 3.0, z as f32)], 3.0, 12);
            }
            // Dekselet: forsiden med runde åpninger og nedfelte kanter.
            b.with(wall_y(-ht, -1.0), |b| {
                // Lokal y = z.
                mat(b, M::Black);
                for x in &fx {
                    square_ring(b, *x, 0.0, step / 2.0, hh - 4.0, r + 1.6, 0.0, 1.0);
                    b.tube(*x, 0.0, r + 2.4, r + 1.6, -14.0, 0.0, 56);
                }
                for (a, e) in [(-hl + 2.0, -hl + 6.0), (-hl + 6.0 + step * n as f64, hl)] {
                    b.quad([a, -hh + 4.0, 0.0], [e, -hh + 4.0, 0.0], [e, hh - 4.0, 0.0], [a, hh - 4.0, 0.0], [0.0, 0.0, 1.0], None);
                }
                // Smale aksentlister mellom viftene.
                for x in fx.windows(2) {
                    let x = (x[0] + x[1]) / 2.0;
                    for sy in [-1.0, 1.0] {
                        b.with(shift(x, sy * (hh - 20.0), 0.0) * Mat4::from_rotation_z((-24.0 * sy as f32).to_radians()), |b| {
                            round(b, M::Brushed, [-1.6, -12.0, -0.6], [1.6, 12.0, 0.7], 0.3);
                        });
                    }
                }
            });
            // Skrå overgang og sider.
            for sz in [-1.0, 1.0] {
                mat(b, M::Black);
                let (z0, z1) = (sz * (hh - 4.0), sz * hh);
                b.quad([-hl + 2.0, -ht, z0], [hl, -ht, z0], [hl, -ht + 5.0, z1], [-hl + 2.0, -ht + 5.0, z1], [0.0, -0.6, sz * 0.8], None);
                b.quad([-hl + 2.0, -ht + 5.0, z1], [hl, -ht + 5.0, z1], [hl, 9.0, z1], [-hl + 2.0, 9.0, z1], [0.0, 0.0, sz], None);
                b.quad([-hl + 2.0, 9.0, z1], [hl, 9.0, z1], [hl, 9.0, z0], [-hl + 2.0, 9.0, z0], [0.0, 1.0, 0.0], None);
            }
            // Enden: ramme rundt lamellene.
            for (y0, y1, z0, z1) in [(-ht, -ht + 6.0, -hh + 4.0, hh - 4.0), (4.0, 9.0, -hh, hh), (-ht + 5.0, 5.0, -hh, -hh + 6.0), (-ht + 5.0, 5.0, hh - 6.0, hh)] {
                cube(b, M::Black, [hl - 2.0, y0, z0], [hl, y1, z1]);
                cube(b, M::Black, [-hl + 2.0, y0, z0], [-hl + 4.0, y1, z1]);
            }
            // Sidekanten mot glasset: navnet og lyslisten.
            let w = 120.0;
            face_z(b, M::Label, -hl + 26.0, -13.0, -hl + 26.0 + w, 2.0, hh + 0.08, Some(region_uv("gpuside")));
            round(b, M::Led, [-hl + 26.0, -18.6, hh - 0.6], [hl - 22.0, -16.6, hh + 0.5], 0.4);
            // Strømkontakten.
            let px = gpu_plug_x(cfg);
            round(b, M::Slot, [px - 19.0, 10.4, hh - 16.0], [px + 19.0, py - 1.0, hh - 1.0], 0.6);
            for i in 0..8 {
                let x = px - 16.6 + 4.2 * f64::from(i) + f64::from(i / 4) * 2.4;
                cube(b, M::Dark, [x, 11.4, hh - 1.05], [x + 2.8, 14.0, hh - 0.95]);
                cube(b, M::Dark, [x, 14.8, hh - 1.05], [x + 2.8, 17.4, hh - 0.95]);
            }
            // Braketten med skjermutganger.
            let bxr = -hl - 1.0;
            b.with(shift(bxr, 0.0, 0.0) * wall_x(0.0, -1.0), |b| {
                // Lokal x = z.
                plate(b, M::Zinc, -hh - 8.0, -ht + 3.0, hh - 4.0, ht, 1.2, &[]);
                for (i, tall) in [(0, 0.0), (1, 0.0), (2, 0.0), (3, 1.0)] {
                    let z = -hh + 14.0 + 22.0 * f64::from(i);
                    cube(b, M::Dark, [z, py - 9.0 - tall, 0.0], [z + 16.0, py - 2.6, 0.3]);
                    cube(b, M::Slot, [z + 2.4, py - 6.8, 0.2], [z + 13.6, py - 5.0, 0.5]);
                }
                cube(b, M::Honey, [-hh + 12.0, -ht + 7.0, 0.05], [hh - 12.0, 4.0, 0.3]);
            });
        });
    });
    for (i, x) in fx.iter().enumerate() {
        let s = (r / 55.0) as f32;
        let mm = at * shift(*x, -ht + 8.0, 0.0) * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2) * Mat4::from_scale(Vec3::new(s, s, 0.72));
        m.put(Comp::Gpu, Layer::Gpu, rotor, mm).spin = if i % 2 == 0 { 1.0 } else { -1.0 };
    }
}

pub(super) fn gpu_plug_x(cfg: &Config) -> f64 {
    layout::gpu_size(cfg.gpu_fans)[0] * 0.17
}

// ---------------------------------------------------------------- strømforsyningen

fn supply(m: &mut Model, rotor: usize) {
    let p = layout::psu_center(&m.case);
    let at = shift(p[0], p[1], p[2]);
    let [x, y, z] = PSU.map(|v| v / 2.0);
    m.add(Comp::Psu, Layer::Psu, |b| {
        b.with(at, |b| {
            // Kassen: sider, bunn og topplate med rund vifteåpning.
            for (lo, hi) in [([-x, -y, -z], [x, -y + 1.2, z]), ([-x, -y, -z], [x, y, -z + 1.2]), ([-x, -y, z - 1.2], [x, y, z]), ([x - 1.2, -y, -z], [x, y, z]), ([-x, -y, -z], [-x + 1.2, y, z])] {
                cube(b, M::Black, lo, hi);
            }
            b.with(wall_y(y, 1.0), |b| {
                mat(b, M::Black);
                square_ring(b, 0.0, 0.0, x, z, 63.0, 0.0, 1.0);
                b.tube(0.0, 0.0, 64.0, 63.0, -20.0, 0.0, 56);
                mat(b, M::Dark);
                b.disc(0.0, 0.0, 63.0, -26.0, 1.0, 40, None, 0.0);
                // Viftegitteret: ringer og eiker av tråd.
                mat(b, M::Zinc);
                for r in [14.0, 25.0, 36.0, 47.0, 58.0, 64.5] {
                    let pts: Vec<Vec3> = (0..=56).map(|i| (i as f32 / 56.0 * std::f32::consts::TAU).sin_cos()).map(|(s, c)| Vec3::new(c * r, s * r, 1.6)).collect();
                    tube(b, &pts, 0.95, 7);
                }
                for k in 0..4 {
                    let a = k as f32 * std::f32::consts::FRAC_PI_2 + 0.785;
                    let d = Vec3::new(a.cos(), a.sin(), 0.0);
                    tube(b, &[d * 14.0 + Vec3::Z * 1.0, d * 71.0 + Vec3::Z * 1.0], 1.1, 7);
                    screw(b, f64::from(d.x) * 71.5, f64::from(d.y) * 71.5, 0.6, 3.0);
                }
                mat(b, M::Label);
                b.disc(0.0, 0.0, 13.6, 1.6, 1.0, 40, Some(region_uv("hub")), 0.0);
            });
            // Etiketten med navnet brukeren har satt.
            face_z(b, M::Label, -58.0, -24.0, 58.0, 24.0, z + 0.08, Some(region_uv("psu")));
            // Baksiden: nett, strøminntak og av/på-bryter.
            b.with(shift(-x, 0.0, 0.0) * wall_x(0.0, -1.0), |b| {
                cube(b, M::Honey, [-z + 6.0, -y + 6.0, 0.0], [z - 6.0, y - 6.0, 0.35]);
                round(b, M::BlackGloss, [z - 62.0, -14.0, 0.0], [z - 30.0, 14.0, 2.0], 1.2);
                round(b, M::Dark, [z - 58.0, -10.0, 1.6], [z - 34.0, 10.0, 2.2], 0.4);
                for (dx, dy) in [(-6.0, 0.0), (6.0, 0.0), (0.0, 5.0)] {
                    cube(b, M::Zinc, [z - 46.0 + dx - 1.0, dy - 2.4, 1.9], [z - 46.0 + dx + 1.0, dy + 2.4, 3.2]);
                }
                round(b, M::BlackGloss, [z - 26.0, -11.0, 0.0], [z - 10.0, 11.0, 2.0], 1.0);
                b.with(shift(z - 18.0, 0.0, 2.0) * Mat4::from_rotation_x(0.16), |b| {
                    round(b, M::Slot, [-6.0, -8.6, -0.6], [6.0, 8.6, 2.4], 0.8);
                    cube(b, M::White, [-0.5, 3.0, 2.3], [0.5, 6.6, 2.5]);
                    mat(b, M::White);
                    b.disc(0.0, -4.6, 2.1, 2.45, 1.0, 20, None, 1.4);
                });
            });
            // Fronten: modulære kontakter.
            b.with(shift(x, 0.0, 0.0) * wall_x(0.0, 1.0), |b| {
                let plug = |b: &mut MeshBuilder, x0: f64, y0: f64, nx: usize, ny: usize| {
                    let (w, h) = (nx as f64 * 4.2 + 2.0, ny as f64 * 4.6 + 2.0);
                    round(b, M::Slot, [x0, y0, 0.0], [x0 + w, y0 + h, 3.4], 0.6);
                    mat(b, M::Dark);
                    for i in 0..nx {
                        for j in 0..ny {
                            let (a, e) = (x0 + 1.6 + 4.2 * i as f64, y0 + 1.6 + 4.6 * j as f64);
                            b.quad([a, e, 3.46], [a + 2.8, e, 3.46], [a + 2.8, e + 2.9, 3.46], [a, e + 2.9, 3.46], [0.0, 0.0, 1.0], None);
                        }
                    }
                };
                plug(b, -66.0, 6.0, 12, 2);
                for i in 0..3 {
                    plug(b, -6.0 + 24.0 * f64::from(i), 6.0, 4, 2);
                }
                for i in 0..4 {
                    plug(b, -66.0 + 34.0 * f64::from(i), -20.0, 5, 1);
                }
            });
        });
    });
    let s = 60.0 / 55.0;
    let rm = at * shift(0.0, y - 13.0, 0.0) * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2) * Mat4::from_scale(Vec3::new(s, s, 0.8));
    m.put(Comp::Psu, Layer::Psu, rotor, rm).spin = 0.45;
}

// ---------------------------------------------------------------- kabler og slanger

/// Et endepunkt som følger et lag: punkt, retning ut og bredderetning.
#[derive(Clone, Copy)]
struct End {
    layer: Layer,
    p: Vec3,
    d: Vec3,
    side: Vec3,
}

struct Rope {
    comp: Comp,
    a: End,
    b: End,
    /// Tråder i bredden og høyden, avstand og radius.
    grid: (usize, usize),
    pitch: f32,
    r: f32,
    mat: M,
    /// Kontrollpunktenes lengde relativt til avstanden, minst så mye.
    pull: (f32, f32),
    sides: usize,
}

impl Rope {
    /// Leddene langs en tråd: buntene er tynne og klarer seg med færre.
    fn steps(&self) -> usize {
        if self.grid.0 > 1 { 22 } else { 40 }
    }
}

fn rope_list(c: &Case, cfg: &Config) -> Vec<Rope> {
    let bd = &c.board;
    let tray = c.tray_z();
    let right = c.bx + bd.w + 15.0;
    let end = |layer: Layer, p: [f64; 3], d: [f64; 3], side: [f64; 3]| End { layer, p: v3(p), d: v3(d).normalize(), side: v3(side) };
    let mut v = Vec::new();
    if cfg.aio {
        let rad = layout::rad_place(c, cfg);
        let r = layout::radiator(cfg.radiator);
        let dir = if cfg.mount == Mount::Front { 1.0 } else { -1.0 };
        let s = c.socket();
        for ((o, d), (q, e)) in pump_ports().into_iter().zip(rad_ports(&r, dir)) {
            let start = [s[0] + o[0] + d[0] * 12.0, s[1] + o[1] + d[1] * 12.0, s[2] + COOLER_Z + o[2] + d[2] * 12.0];
            let p = rad.m.transform_point3(v3(q));
            let e = rad.m.transform_vector3(v3(e));
            v.push(Rope {
                comp: Comp::Hoses,
                a: end(Layer::Cooler, start, d, [0.0, 1.0, 0.0]),
                b: End { layer: Layer::Rad, p, d: e, side: Vec3::X },
                grid: (1, 1),
                pitch: 0.0,
                r: 6.0,
                mat: M::Hose,
                pull: (0.42, 70.0),
                sides: 18,
            });
        }
    }
    let gr = grommets(c);
    let a24 = bd.atx24;
    let plug = |r: &Rect| c.at(r.cx(), r.cy(), 11.0);
    v.push(Rope {
        comp: Comp::Cables,
        a: end(Layer::Frame, [right, gr[0].0, tray - 4.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        b: end(Layer::Board, plug(&a24), [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        grid: (12, 2),
        pitch: 4.2,
        r: 1.75,
        mat: M::Wire,
        pull: (0.5, 34.0),
        sides: 7,
    });
    for r in &bd.eps {
        v.push(Rope {
            comp: Comp::Cables,
            a: end(Layer::Frame, [c.bx + r.cx(), c.by + 7.0, tray - 4.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
            b: end(Layer::Board, plug(r), [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
            grid: (4, 2),
            pitch: 4.4,
            r: 1.75,
            mat: M::Wire,
            pull: (0.5, 26.0),
            sides: 7,
        });
    }
    if cfg.gpu_fans > 0 {
        let g = layout::gpu_center(c, cfg);
        let h = layout::gpu_size(cfg.gpu_fans)[1] / 2.0;
        let gy = gr.get(1).map_or(gr[0].0 - 6.0, |g| g.0);
        v.push(Rope {
            comp: Comp::Cables,
            a: end(Layer::Frame, [right, gy, tray - 4.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
            b: end(Layer::Gpu, [g[0] + gpu_plug_x(cfg), g[1] + 14.4, g[2] + h - 2.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
            grid: (8, 2),
            pitch: 4.4,
            r: 1.75,
            mat: M::Wire,
            pull: (0.42, 46.0),
            sides: 7,
        });
    }
    // Fra strømforsyningen og inn bak hovedkortplaten.
    let p = layout::psu_center(c);
    let hole = psu_hole(c);
    for (i, (dy, dz)) in [(18.0, 44.0), (18.0, -14.0), (-12.0, 40.0), (-12.0, 4.0)].into_iter().enumerate() {
        v.push(Rope {
            comp: Comp::Cables,
            a: end(Layer::Psu, [p[0] + PSU[0] / 2.0 + 2.0, p[1] + dy - 1.0, p[2] + dz], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            b: end(Layer::Frame, [hole[0] - 12.0 + 8.0 * i as f64, hole[1] + 12.0 - 8.0 * i as f64, tray - 6.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
            grid: (3, 2),
            pitch: 3.6,
            r: 1.75,
            mat: M::Wire,
            pull: (0.45, 40.0),
            sides: 7,
        });
    }
    v
}

/// Slangene og kablene slik de går når glideren står på `e`: ett nett per
/// komponent.
#[cfg(test)]
pub fn ropes(c: &Case, cfg: &Config, e: f64) -> Vec<(Comp, MeshData)> {
    ropes_at(c, cfg, |_, l| layout::layer_matrix(l, cfg, c, e))
}

/// Slangene og kablene når `at` sier hvor laget i hver ende står.
pub fn ropes_at(c: &Case, cfg: &Config, at: impl Fn(Comp, Layer) -> Mat4) -> Vec<(Comp, MeshData)> {
    let mut out = [(Comp::Hoses, MeshData::default()), (Comp::Cables, MeshData::default())];
    let list = rope_list(c, cfg);
    for (comp, d) in &mut out {
        let n: usize = list.iter().filter(|r| r.comp == *comp).map(|r| r.grid.0 * r.grid.1 * (r.steps() + 1) * (r.sides + 1)).sum();
        d.pos.reserve(n * 3);
        d.nrm.reserve(n * 3);
        d.uv.reserve(n * 2);
        d.led.reserve(n);
        d.idx.reserve(n * 6);
    }
    for r in list {
        let place = |x: &End| {
            let m = at(r.comp, x.layer);
            (m.transform_point3(x.p), m.transform_vector3(x.d).normalize_or(Vec3::Z), m.transform_vector3(x.side).normalize_or(Vec3::Y))
        };
        let ((p0, d0, s0), (p3, d3, s3)) = (place(&r.a), place(&r.b));
        let k = (p0.distance(p3) * r.pull.0).max(r.pull.1);
        let Some((_, b)) = out.iter_mut().find(|x| x.0 == r.comp) else { continue };
        let ring: Vec<(f32, f32)> = (0..=r.sides).map(|j| (j as f32 / r.sides as f32 * std::f32::consts::TAU).sin_cos()).collect();
        let (nx, ny) = r.grid;
        let (up0, up3) = (d0.cross(s0), d3.cross(s3));
        for i in 0..nx {
            for j in 0..ny {
                let (u, w) = ((i as f32 - (nx as f32 - 1.0) / 2.0) * r.pitch, (j as f32 - (ny as f32 - 1.0) / 2.0) * r.pitch);
                // Litt uro mellom trådene, så bunten ikke blir en plate.
                let jitter = if nx > 1 { ((i * 7 + j * 5) % 5) as f32 * 0.7 } else { 0.0 };
                let a = p0 + s0 * u + up0 * w;
                let z = p3 + s3 * u + up3 * w;
                let pts = bezier([a, a + d0 * (k + jitter), z + d3 * (k + jitter), z], r.steps());
                cord(b, r.mat, &pts, r.r, &ring);
            }
        }
    }
    for (_, d) in &mut out {
        let (lo, hi) = d.pos.as_chunks::<3>().0.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p))));
        (d.min, d.max) = (lo.to_array(), hi.to_array());
    }
    out.into_iter().filter(|(_, d)| !d.idx.is_empty()).collect()
}

/// Det samme røret som [`tube`], skrevet rett i nettet: slangene lages på nytt
/// for hvert bilde mens delene glir. `ring` er sinus og cosinus rundt røret.
fn cord(d: &mut MeshData, m: M, pts: &[Vec3], r: f32, ring: &[(f32, f32)]) {
    let start = d.led.len() as u32;
    let sides = ring.len() - 1;
    let mut up = (pts[1] - pts[0]).normalize_or(Vec3::X).any_orthonormal_vector();
    let mut along = 0.0f32;
    for i in 0..pts.len() {
        let t = (pts[(i + 1).min(pts.len() - 1)] - pts[i.saturating_sub(1)]).normalize_or(Vec3::X);
        up = (up - t * up.dot(t)).normalize_or(t.any_orthonormal_vector());
        let side = t.cross(up);
        if i > 0 {
            along += pts[i].distance(pts[i - 1]);
        }
        for (j, (sin, cos)) in ring.iter().enumerate() {
            let n = up * *cos + side * *sin;
            d.pos.extend_from_slice(&(pts[i] + n * r).to_array());
            d.nrm.extend_from_slice(&n.to_array());
            d.uv.extend_from_slice(&[j as f32 / sides as f32, along]);
        }
    }
    d.led.resize(d.led.len() + pts.len() * ring.len(), f32::from(m as u8));
    let w = ring.len() as u32;
    for i in 0..pts.len() as u32 - 1 {
        for j in 0..sides as u32 {
            let a = start + i * w + j;
            d.idx.extend_from_slice(&[a, a + 1, a + w + 1, a, a + w + 1, a + w]);
        }
    }
}

// ---------------------------------------------------------------- hele modellen

pub fn build(cfg: &Config) -> Model {
    Model::shared(cfg.form, |m| recipe(m, cfg))
}

pub(super) fn recipe(m: &mut Model, cfg: &Config) {
    let rotor = m.mesh(fan_rotor);
    let f120 = m.mesh(|b| fan_frame(b, 120.0));
    chassis(m, cfg);
    mainboard(m, cfg);
    processor(m);
    memory(m, cfg);
    m2_drives(m, cfg);
    storage(m, cfg);
    if cfg.aio {
        pump(m);
        let f = if cfg.radiator == 280 { m.mesh(|b| fan_frame(b, 140.0)) } else { f120 };
        radiator(m, cfg, f, rotor);
    } else {
        air_cooler(m, f120, rotor);
    }
    if cfg.gpu_fans > 0 {
        graphics(m, cfg, rotor);
    }
    supply(m, rotor);
    // Radiatoren erstatter viftene på samme feste.
    let c = m.case.clone();
    let turn = Mat4::from_cols(glam::Vec4::Z, glam::Vec4::Y, glam::Vec4::NEG_X, glam::Vec4::W);
    if cfg.mount != Mount::Rear {
        let rf = c.rear_fan();
        fan(m, Comp::Fans, Layer::FanRear, f120, rotor, shift(rf[0], rf[1], rf[2]) * turn, 120.0);
    }
    if cfg.mount != Mount::Front {
        for (y, size) in front_fans(&c, cfg.form) {
            let f = if size == 140.0 { m.mesh(|b| fan_frame(b, 140.0)) } else { f120 };
            fan(m, Comp::Fans, Layer::FanFront, f, rotor, shift(c.l / 2.0 - WALL - FAN_T / 2.0, y, 10.0) * turn, size);
        }
    }
}

/// Frontviftene: midten i høyden og størrelsen.
pub fn front_fans(c: &Case, form: Form) -> Vec<(f64, f64)> {
    let (n, size) = match form {
        Form::Atx => (3, 120.0),
        Form::Matx => (2, 140.0),
        Form::Itx => (2, 120.0),
    };
    let mid = (c.shroud_y + c.h / 2.0 - WALL) / 2.0;
    (0..n).map(|i| (mid + (f64::from(i) - (f64::from(n) - 1.0) / 2.0) * (size + 2.0), size)).collect()
}
