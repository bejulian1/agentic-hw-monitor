//! Byggeveiledningen i 3D: hvilke biter som er med i trinnet, hvor de står, og
//! pilene og monteringslinjene som viser veien inn.

use super::guide::{self, Id, Play};
use super::layout::{self, Layer};
use super::model::{self, M};
use super::renderer::{Draw, MeshRef};
use super::{Comp, Inner, PcView, Scene, Target, View, World, box_corners, wrap};
use crate::lys3d::mesh::{MeshBuilder, MeshData};
use crate::motion::Level;
use glam::{Mat3, Mat4, Quat, Vec3};

fn vec(p: [f64; 3]) -> Vec3 {
    Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32)
}

/// Veien et lag går i trinnet, regnet fra plassen sin.
fn path(id: Id, layer: Layer, cfg: &super::Config) -> Vec3 {
    if id == Id::Mount { Vec3::new(0.0, 0.0, guide::PARK as f32) } else { vec(guide::from(layer, cfg)) }
}

/// Laget pilen til en gruppe følger, det som er framme sist, og veien det går.
fn lead(id: Id, g: &[Layer], cfg: &super::Config) -> Option<(Layer, Vec3)> {
    let far = |l: Layer| path(id, l, cfg).length();
    let l = *g.iter().max_by(|a, b| guide::ends(**a, cfg).total_cmp(&guide::ends(**b, cfg)).then(far(**a).total_cmp(&far(**b))))?;
    Some((l, path(id, l, cfg)))
}

/// Mellomrommet mellom delen og pilen, og lengden på pilen når delen går `dist`.
const GAP: f32 = 9.0;
fn arrow_len(dist: f32) -> f32 {
    (dist * 0.42).clamp(30.0, 92.0)
}

/// Ledetrådene til en gruppe deler: pilen, som følger laget, og linjene, som
/// står stille.
pub(super) struct Cue {
    pub lead: Layer,
    pub arrow: MeshData,
    pub rails: MeshData,
}

/// Pilene og linjene for trinnet. `scene` gir plassen til delene.
pub(super) fn cues(s: &Scene, p: &Play) -> Vec<Cue> {
    let cfg = &s.cfg;
    guide::groups(p.id, cfg)
        .into_iter()
        .filter_map(|g| {
            let (lead, way) = lead(p.id, &g, cfg)?;
            let (dist, dir) = (way.length(), way.normalize_or(Vec3::Z));
            let mine = |q: &super::PieceMeta| if p.id == Id::Mount { guide::id_of(q.target.comp, q.layer, cfg).bench() } else { g.contains(&q.layer) };
            // Plassen delen skal på: hovedkortet står ute på benken i de første trinnene.
            let base = if p.id.bench() { Vec3::new(0.0, 0.0, guide::PARK as f32) } else { Vec3::ZERO };
            let pts: Vec<Vec3> = s.pieces.iter().filter(|q| mine(q)).flat_map(|q| box_corners(q, Mat4::from_translation(base))).collect();
            if pts.is_empty() || dist < 1.0 {
                return None;
            }
            // Rammen rundt gruppen i pilens egne akser: z er veien ut.
            let turn = Quat::from_rotation_arc(Vec3::Z, dir);
            let back = turn.inverse();
            let (lo, hi) = pts.iter().map(|q| back * *q).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), q| (a.min(q), b.max(q)));
            let m = Mat4::from_quat(turn);
            let mid = (lo + hi) / 2.0;
            let len = arrow_len(dist);
            let mut b = MeshBuilder::new();
            model::mat(&mut b, M::Dark);
            // Spissen står like utenfor delen, og peker inn eller ut.
            let tip = hi.z + GAP;
            let (point, tail) = if p.apart { (tip + len, tip) } else { (tip, tip + len) };
            b.with(m * Mat4::from_translation(Vec3::new(mid.x, mid.y, 0.0)), |b| arrow(b, point, tail));
            let arrow = b.build();
            let mut b = MeshBuilder::new();
            model::mat(&mut b, M::Dark);
            let r = if p.id.bench() { 0.75 } else { 1.35 };
            let inset = |a: f32, b: f32| { let d = ((b - a) * 0.08).min(9.0); (a + d, b - d) };
            let ((x0, x1), (y0, y1)) = (inset(lo.x, hi.x), inset(lo.y, hi.y));
            for (x, y) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)] {
                dashes(&mut b, m.transform_point3(Vec3::new(x, y, lo.z)), dir, dist, r);
            }
            Some(Cue { lead, arrow, rails: b.build() })
        })
        .collect()
}

/// En rund pil langs z, fra enden til spissen.
fn arrow(b: &mut MeshBuilder, point: f32, tail: f32) {
    let len = (point - tail).abs();
    let (r, head) = (f64::from(len) * 0.075, len * 0.4);
    let neck = point + (tail - point).signum() * head;
    let (z0, z1) = (f64::from(neck.min(tail)), f64::from(neck.max(tail)));
    b.cylinder(0.0, 0.0, r, z0, z1, 20, (true, true), None, None);
    let wide = r * 2.9;
    // Kjeglen står med bunnen mot skaftet.
    if point < neck {
        b.cylinder(0.0, 0.0, 0.01, f64::from(point), f64::from(neck), 28, (false, true), None, Some(wide));
    } else {
        b.cylinder(0.0, 0.0, wide, f64::from(neck), f64::from(point), 28, (true, false), None, Some(0.01));
    }
}

/// En stiplet linje.
fn dashes(b: &mut MeshBuilder, from: Vec3, dir: Vec3, dist: f32, r: f32) {
    let step = 7.0 * r + 4.0;
    let mut at = 0.0;
    while at < dist {
        let end = (at + step * 0.58).min(dist);
        model::tube(b, &[from + dir * at, from + dir * end], r, 6);
        at += step;
    }
}

impl View {
    /// Der et lag står: eksplodert, eller der trinnet i veiledningen har det.
    pub(super) fn place(&self, s: &Scene, c: Comp, layer: Layer, e: f64) -> Mat4 {
        match &self.guide {
            Some(g) => Mat4::from_translation(vec(g.stand(c, layer, &s.cfg))),
            None => layout::layer_matrix(layer, &s.cfg, &s.case, e),
        }
    }

    /// Hvor langt en bit er med: 0 når den kommer i et senere trinn.
    pub(super) fn there(&self, s: &Scene, c: Comp, layer: Layer) -> f32 {
        let Some(g) = &self.guide else { return 1.0 };
        let mine = guide::id_of(c, layer, &s.cfg);
        if mine > g.id {
            0.0
        } else if mine == g.id {
            g.seen as f32
        } else {
            1.0
        }
    }

    /// Hjørnene til bitene som er med. `t` setter trinnet et bestemt sted.
    pub(super) fn corners(&self, s: &Scene, e: f64, t: Option<f64>, want: impl Fn(Target, Layer) -> bool) -> Vec<Vec3> {
        let guide = self.guide.map(|g| Play { t: t.unwrap_or(g.t), ..g });
        s.pieces
            .iter()
            .filter(|p| want(p.target, p.layer))
            .flat_map(|p| {
                let m = match &guide {
                    Some(g) => Mat4::from_translation(vec(g.stand(p.target.comp, p.layer, &s.cfg))),
                    None => layout::layer_matrix(p.layer, &s.cfg, &s.case, e),
                };
                box_corners(p, m)
            })
            .collect()
    }

    /// Utsnittet for trinnet: alt som er montert, og hele veien delene går.
    pub(super) fn guide_points(&self, s: &Scene) -> Option<Vec<Vec3>> {
        let g = self.guide?;
        let mut pts = Vec::new();
        // Pilen står utenfor delen når den er lengst ute.
        for (l, way) in guide::groups(g.id, &s.cfg).iter().filter_map(|q| lead(g.id, q, &s.cfg)) {
            let out = self.corners(s, 0.0, Some(0.0), |_, x| x == l);
            if !out.is_empty() {
                let dir = way.normalize_or(Vec3::Z);
                let mid = out.iter().sum::<Vec3>() / out.len() as f32;
                let edge = out.iter().map(|p| (*p - mid).dot(dir)).fold(0.0, f32::max);
                pts.push(mid + dir * (edge + GAP + arrow_len(way.length())));
            }
        }
        for t in [0.0, 1.0] {
            pts.extend(self.corners(s, 0.0, Some(t), |c, l| self.there(s, c.comp, l) > 0.0 || self.guide.is_some_and(|g| g.takes(c.comp, l, &s.cfg))));
        }
        Some(pts)
    }

    /// Går til et trinn, eller ut av veiledningen. Kameraet følger trinnets
    /// egen vinkel til du har vridd selv.
    pub(super) fn set_guide(&mut self, step: Option<(Id, bool)>) {
        let full = self.eff_motion() == Level::Full;
        self.guide = step.map(|(id, apart)| Play::new(id, apart, full));
        if step.is_none() {
            self.guide_own = false;
        }
        self.vel = 0.0;
        self.focus = None;
        self.guide_view();
        self.fit_soon = true;
        self.ropes_dirty = true;
        self.shadow_dirty = true;
        self.touch();
    }

    fn guide_view(&mut self) {
        if let Some(g) = self.guide.filter(|_| !self.guide_own) {
            let (yaw, pitch) = guide::view(g.id);
            self.goal.yaw = self.cam.yaw + wrap(yaw - self.cam.yaw);
            self.goal.pitch = pitch;
        }
    }

    /// Tilbake til vinkelen trinnet er laget for.
    pub(super) fn reset_guide(&mut self) {
        self.guide_own = false;
        self.goal.zoom = 1.0;
        self.focus = None;
        self.vel = 0.0;
        self.guide_view();
        self.fit_soon = true;
        self.touch();
    }

    /// Der den åpnede komponenten står.
    pub(super) fn pose(&self, s: &Scene, k: &Inner, e: f64, t: f32) -> Mat4 {
        match &self.guide {
            Some(_) => self.place(s, k.plan.target.comp, k.home.0, 0.0) * k.pose(s, 0.0, t),
            None => k.pose(s, e, t),
        }
    }

    /// Er noen av viftene med? Ellers er det ingenting som beveger seg.
    pub(super) fn fans_shown(&self, w: World) -> bool {
        let inside = self.into >= 1.0;
        let any = |t: Target, spin: f32, v: f32| spin != 0.0 && self.solo_vis(t, v) > 0.02;
        if inside { w.inner.is_some_and(|k| k.pieces.iter().any(|p| any(p.target, p.spin, 1.0))) } else { w.s.pieces.iter().any(|p| any(p.target, p.spin, self.there(w.s, p.target.comp, p.layer))) }
    }

    /// Legger pilene og linjene etter slangene og kablene.
    pub(super) fn set_ropes(&mut self, s: &Scene, comps: &[Comp], data: &mut Vec<MeshData>) {
        self.rope_box = comps.iter().zip(data.iter()).map(|(c, d)| (*c, Vec3::from_array(d.min), Vec3::from_array(d.max))).collect();
        self.cues.clear();
        for c in self.guide.iter().flat_map(|g| cues(s, g)) {
            self.cues.push(c.lead);
            data.extend([c.arrow, c.rails]);
        }
    }

    /// Tegner pilene og linjene i markeringsfargen. De kan ikke velges, og
    /// kaster ingen skygge.
    pub(super) fn push_cues(&self, s: &Scene, first: usize, vis: f32, draws: &mut Vec<Draw>) {
        let Some(g) = self.guide.filter(|g| vis * g.hint() as f32 > 0.02) else { return };
        for (i, lead) in self.cues.iter().enumerate() {
            let layer = *lead;
            let rest = if g.id.bench() { guide::PARK } else { 0.0 };
            let at = vec(g.stand(Comp::Board, layer, &s.cfg)) - Vec3::new(0.0, 0.0, rest as f32);
            for (j, model) in [(0, Mat4::from_translation(at)), (1, Mat4::IDENTITY)] {
                draws.push(Draw {
                    mesh: MeshRef::Rope(first + i * 2 + j),
                    model,
                    nmat: Mat3::from_mat4(model).inverse().transpose(),
                    pass: 0,
                    fade: vis * g.hint() as f32,
                    highlight: 7.0,
                    depth: 0.0,
                    pick: 0,
                    cast: false,
                    selected: false,
                    hovered: false,
                });
            }
        }
    }

    /// Ett steg i avspillingen. `true` når noe er flyttet.
    pub(super) fn guide_tick(&mut self, dt: f64, full: bool) -> bool {
        let Some(g) = self.guide.as_mut() else { return false };
        let moved = g.tick(dt, full);
        // Slangene følger pumpen, og pluggene går inn i kontaktene.
        self.ropes_dirty |= moved && matches!(g.id, Id::Pump | Id::Cables);
        moved
    }

    /// Endene til slangene og kablene. Pluggene løftes litt når det er
    /// kablene som monteres.
    pub(super) fn rope_place(&self, s: &Scene, c: Comp, layer: Layer) -> Mat4 {
        let m = self.place(s, if c == Comp::Hoses { Comp::Pump } else { Comp::Board }, layer, self.explode);
        match &self.guide {
            Some(g) if g.id == Id::Cables && c == Comp::Cables && matches!(layer, Layer::Board | Layer::Gpu) => Mat4::from_translation(Vec3::new(0.0, 0.0, 74.0 * (1.0 - layout::ease(g.t)) as f32)) * m,
            _ => m,
        }
    }
}

impl PcView {
    pub fn set_guide(&self, step: Option<(Id, bool)>) {
        self.with(|v| v.set_guide(step));
        self.change();
    }

    pub fn guide(&self) -> Option<Play> {
        self.view.borrow().guide
    }

    /// Setter delene i trinnet der glideren står.
    pub fn put_guide(&self, t: f64) {
        self.with(|v| {
            if let Some(g) = v.guide.as_mut() {
                g.put(t);
                v.ropes_dirty = true;
                v.shadow_dirty = true;
                v.dirty = true;
            }
        });
        self.wake();
    }

    pub fn reset_guide(&self) {
        self.with(View::reset_guide);
        self.change();
    }
}
