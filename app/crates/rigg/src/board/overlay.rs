//! Merkingen på kretskortet: rammer rundt komponenter og baner langs
//! strømveien. Samme figurer i 3D (mesh) og 2D (streker).

use super::parts::{self, Family};
use crate::lys3d::OverlayMesh;
use crate::lys3d::mesh::MeshBuilder;

/// Fargen for en gruppe nett (sRGB). `dark`: på mørk bunn.
pub fn color(f: Family, dark: bool) -> [f32; 3] {
    let c: u32 = match (f, dark) {
        (Family::Input, true) => 0xf2a93b,
        (Family::Core, true) => 0xff7a5c,
        (Family::Memory, true) => 0x5bb4ff,
        (Family::Aux, true) => 0xb99bff,
        (Family::Data, true) => 0x3fd1a8,
        (Family::Control, true) => 0xd5cf62,
        (Family::Ground, true) => 0x8d959f,
        (Family::Input, false) => 0xa35f00,
        (Family::Core, false) => 0xc03a1c,
        (Family::Memory, false) => 0x0b67b8,
        (Family::Aux, false) => 0x6a45c4,
        (Family::Data, false) => 0x0a7a5a,
        (Family::Control, false) => 0x716900,
        (Family::Ground, false) => 0x5d656e,
    };
    [16, 8, 0].map(|k| ((c >> k) & 255) as f32 / 255.0)
}

/// En bane på kortet. `inner`: går i et lag inne i kortet (stiplet).
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub pts: Vec<[f64; 2]>,
    pub width: f64,
    pub family: Family,
    pub inner: bool,
}

/// Alt som er merket nå.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overlay {
    pub frames: Vec<(usize, Family)>,
    pub routes: Vec<Route>,
}

impl Overlay {
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty() && self.routes.is_empty()
    }

    /// Flatene for 3D. Banene får løpende lengde på tvers av stykkene, så
    /// de tegnes fram i rekkefølge.
    pub fn meshes(&self) -> Vec<OverlayMesh> {
        let mut out: Vec<OverlayMesh> = Vec::new();
        let families = [Family::Input, Family::Core, Family::Memory, Family::Aux, Family::Data, Family::Control, Family::Ground];
        for f in families {
            let mut b = MeshBuilder::new();
            b.default_uv = [-1.0, 0.0];
            for (i, _) in self.frames.iter().filter(|(_, family)| *family == f) {
                frame(&mut b, &parts::all()[*i]);
            }
            if b.count() > 0 {
                out.push(OverlayMesh { data: b.build(), color: color(f, true), period: 3.0 });
            }
        }
        let mut start = 0.0;
        for r in &self.routes {
            let mut b = MeshBuilder::new();
            start = ribbon(&mut b, r, start);
            if b.count() > 0 {
                out.push(OverlayMesh { data: b.build(), color: color(r.family, true), period: (r.width * 1.7).max(1.1) as f32 });
            }
        }
        out
    }
}

/// Rammen rundt foten av en komponent, litt over loddemasken.
fn frame(b: &mut MeshBuilder, c: &parts::Comp) {
    let line = (c.w.min(c.h) * 0.09).clamp(0.08, 0.45);
    let gap = line * 0.8;
    let (x0, x1, y0, y1) = (c.x - c.w / 2.0 - gap, c.x + c.w / 2.0 + gap, c.y - c.h / 2.0 - gap, c.y + c.h / 2.0 + gap);
    let (z, n) = if c.back { (-crate::lys3d::layout::PCB_T - 0.07, -1.0) } else { (0.07, 1.0) };
    for [ax, ay, bx, by] in [[x0 - line, y0 - line, x1 + line, y0], [x0 - line, y1, x1 + line, y1 + line], [x0 - line, y0, x0, y1], [x1, y0, x1 + line, y1]] {
        b.quad([ax, ay, z], [bx, ay, z], [bx, by, z], [ax, by, z], [0.0, 0.0, n], None);
    }
}

/// Et bånd langs banen. Gir lengden der det slutter.
fn ribbon(b: &mut MeshBuilder, r: &Route, start: f64) -> f64 {
    let z = 0.12;
    let left = crate::lys3d::pcbtex::offset_path(&r.pts.iter().map(|p| (p[0], p[1])).collect::<Vec<_>>(), r.width / 2.0);
    let right = crate::lys3d::pcbtex::offset_path(&r.pts.iter().map(|p| (p[0], p[1])).collect::<Vec<_>>(), -r.width / 2.0);
    let mut at = start;
    for i in 0..r.pts.len() - 1 {
        let (a, c) = (r.pts[i], r.pts[i + 1]);
        let length = (c[0] - a[0]).hypot(c[1] - a[1]);
        // Et indre lag tegnes som korte stykker med mellomrom.
        let pieces = if r.inner { (length / 1.6).ceil().max(1.0) as usize } else { 1 };
        for k in 0..pieces {
            let (t0, t1) = (k as f64 / pieces as f64, (k as f64 + if r.inner { 0.55 } else { 1.0 }) / pieces as f64);
            let mix = |p: &[(f64, f64)], t: f64| [p[i].0 + (p[i + 1].0 - p[i].0) * t, p[i].1 + (p[i + 1].1 - p[i].1) * t, z];
            let (u0, u1) = ((at + length * t0) as f32, (at + length * t1) as f32);
            b.quad(mix(&right, t0), mix(&right, t1), mix(&left, t1), mix(&left, t0), [0.0, 0.0, 1.0], Some([[u0, -1.0], [u1, -1.0], [u1, 1.0], [u0, 1.0]]));
        }
        at += length;
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banene_far_lopende_lengde() {
        let route = |x: f64| Route { pts: vec![[x, 0.0], [x + 10.0, 0.0], [x + 10.0, 5.0]], width: 2.0, family: Family::Input, inner: x > 5.0 };
        let o = Overlay { frames: vec![(0, Family::Core)], routes: vec![route(0.0), route(10.0)] };
        let m = o.meshes();
        assert_eq!(m.len(), 3);
        let end = |m: &OverlayMesh| m.data.uv.chunks_exact(2).map(|u| u[0]).fold(-1.0, f32::max);
        assert_eq!(end(&m[0]), -1.0);
        assert!((end(&m[1]) - 15.0).abs() < 1e-4);
        assert!(end(&m[2]) > 25.0 && end(&m[2]) <= 30.0);
    }
}
