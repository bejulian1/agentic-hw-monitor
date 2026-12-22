//! Nettene slått sammen til ett hjørnebuffer, så hele PC-en tegnes med noen få
//! kall. Hvert hjørne vet hvilken bit det hører til, og biten slår opp
//! matrisen og utseendet sitt i en felles tabell (`pieces.glsl`). Dermed kan
//! også deler som glir hver sin vei, tegnes i ett.
//!
//! Nett som brukes flere ganger (viftene, minnebrikkene), står bare én gang i
//! bufferet og tegnes som instanser.

use crate::lys3d::mesh::MeshData;

/// Plassene i tabellen. Grensen er den minste GLES 3.0 lover (16 KB).
pub const SLOTS: usize = 204;
/// De åtte siste plassene rommer slanger, kabler og to par piler og skinner.
pub const INNER: usize = 146;
pub const ROPES: usize = 196;

/// 32 byte, så et hjørne aldri deles mellom to linjer i hurtigbufferet.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 3],
    /// Normalen som normerte 16-biters tall.
    pub nrm: [i16; 4],
    pub uv: [f32; 2],
    pub mat: u16,
    pub slot: u16,
}

/// En bit som står alene i bufferet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub slot: usize,
    pub first: usize,
    pub count: usize,
}

/// Et nett flere biter deler.
#[derive(Clone, Debug, PartialEq)]
pub struct Shared {
    pub first: usize,
    pub count: usize,
    pub slots: Vec<u32>,
}

#[derive(Default)]
pub struct Batch {
    pub verts: Vec<Vertex>,
    pub idx: Vec<u32>,
    pub spans: Vec<Span>,
    pub shared: Vec<Shared>,
}

impl Batch {
    /// `pieces` er nettet til hver bit, og om den må kunne tegnes alene
    /// (glass og filter sorteres etter avstand). Bitene får plassene fra `base`.
    pub fn new(meshes: &[MeshData], pieces: &[(usize, bool)], base: usize) -> Batch {
        let mut uses = vec![0usize; meshes.len()];
        pieces.iter().filter(|p| !p.1).for_each(|p| uses[p.0] += 1);
        let cost = |i: usize| (meshes[i].pos.len() / 3, meshes[i].idx.len());
        let (nv, ni) = pieces.iter().map(|p| cost(p.0)).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        let mut b = Batch { verts: Vec::with_capacity(nv), idx: Vec::with_capacity(ni), ..Batch::default() };
        for (i, (mesh, alone)) in pieces.iter().enumerate() {
            if *alone || uses[*mesh] == 1 {
                let (first, count) = b.push(&meshes[*mesh], base + i);
                b.spans.push(Span { slot: base + i, first, count });
            }
        }
        for (mesh, _) in uses.iter().enumerate().filter(|(_, n)| **n > 1) {
            let slots = pieces.iter().enumerate().filter(|(_, p)| p.0 == mesh && !p.1).map(|(i, _)| (base + i) as u32).collect();
            let (first, count) = b.push(&meshes[mesh], 0);
            b.shared.push(Shared { first, count, slots });
        }
        b
    }

    fn push(&mut self, d: &MeshData, slot: usize) -> (usize, usize) {
        let (base, first) = (self.verts.len() as u32, self.idx.len());
        let snorm = |v: f32| (v * 32767.0).round().clamp(-32767.0, 32767.0) as i16;
        let hjorner = d.pos.as_chunks::<3>().0.iter().zip(d.nrm.as_chunks::<3>().0).zip(d.uv.as_chunks::<2>().0.iter().zip(&d.led));
        self.verts.extend(hjorner.map(|((p, n), (uv, m))| Vertex { pos: *p, nrm: [snorm(n[0]), snorm(n[1]), snorm(n[2]), 0], uv: *uv, mat: m.max(0.0) as u16, slot: slot as u16 }));
        self.idx.extend(d.idx.iter().map(|i| i + base));
        (first, d.idx.len())
    }
}

/// De sammenhengende stykkene av bufferet som skal tegnes: naboer slås
/// sammen, så alt som synes samtidig, blir ett kall.
pub fn runs(spans: &[Span], want: impl Fn(usize) -> bool) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for s in spans.iter().filter(|s| want(s.slot)) {
        match out.last_mut() {
            Some(l) if l.0 + l.1 == s.first => l.1 += s.count,
            _ => out.push((s.first, s.count)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mesh(n: usize) -> MeshData {
        let k = n * 3;
        MeshData { pos: vec![1.0; k * 3], nrm: [0.0, 0.0, 1.0].repeat(k), uv: vec![0.5; k * 2], led: vec![7.0; k], idx: (0..k as u32).collect(), min: [0.0; 3], max: [1.0; 3] }
    }

    #[test]
    fn felles_nett_staar_en_gang_og_resten_i_rekkefoelge() {
        let meshes = [mesh(1), mesh(2), mesh(3), mesh(4)];
        // Nett 1 brukes av tre biter; den ene må kunne tegnes alene.
        let b = Batch::new(&meshes, &[(0, false), (1, false), (2, false), (1, false), (1, true), (3, false)], 10);
        assert_eq!(b.spans.iter().map(|s| (s.slot, s.count)).collect::<Vec<_>>(), [(10, 3), (12, 9), (14, 6), (15, 12)]);
        assert_eq!(b.shared, [Shared { first: 30, count: 6, slots: vec![11, 13] }]);
        assert!(b.idx.iter().all(|i| (*i as usize) < b.verts.len()));
        assert_eq!(b.verts[0].slot, 10);
        assert_eq!((b.verts[0].nrm, b.verts[0].mat), ([0, 0, 32767, 0], 7));
        assert_eq!(std::mem::size_of::<Vertex>(), 32);
    }

    #[test]
    fn synlige_naboer_blir_ett_kall() {
        let b = Batch::new(&[mesh(1), mesh(2), mesh(3)], &[(0, false), (1, false), (2, false)], 0);
        assert_eq!(runs(&b.spans, |_| true), [(0, 18)]);
        assert_eq!(runs(&b.spans, |s| s != 1), [(0, 3), (9, 9)]);
        assert_eq!(runs(&b.spans, |_| false), []);
    }
}
