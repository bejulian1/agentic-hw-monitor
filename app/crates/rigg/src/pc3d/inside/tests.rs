//! Innsiden av komponentene: planen, geometrien, plukkingen og løftene.

use super::super::parts::COMPS;
use super::super::{Found, Pass, Setup};
use super::*;
use std::collections::BTreeSet;

fn setups() -> Vec<Config> {
    let found = Found { gpu: Some("GeForce RTX 3080".into()), gpu_fans: Some(3), disks: Some([4, 6, 6]) };
    let mut v = Vec::new();
    for form in ["atx", "matx", "itx"] {
        for (cooler, radiator, gpu) in [("aio-push-pull", 360, "3"), ("aio-single", 280, "2"), ("air", 240, "auto")] {
            v.push(Config::resolve(&Setup { form: form.into(), cooler: cooler.into(), radiator, gpu: gpu.into(), ..Default::default() }, &found));
        }
    }
    v
}

fn labels(cpu: &str) -> Labels {
    Labels { cpu: cpu.into(), ..Default::default() }
}

/// Alle komponentene som kan åpnes, i alle oppsettene.
fn each(f: impl Fn(&Config, Inside)) {
    for cfg in setups() {
        for c in cfg.comps() {
            if Target::from(c).inside() != Some(c.into()) {
                continue;
            }
            for cpu in ["AMD Ryzen 7 2700X", "AMD Ryzen 9 7950X3D", "Intel Core i7-13700K"] {
                if c == Comp::Cpu || cpu.contains("2700X") {
                    f(&cfg, plan(c.into(), &cfg, &labels(cpu)));
                }
            }
        }
    }
}

#[test]
fn geometrien_er_hel_og_hver_smaadel_har_en_bit() {
    each(|cfg, k| {
        let m = shape::build(&k, cfg);
        let who = k.target;
        let mut tris = 0;
        for d in &m.meshes {
            assert!(!d.idx.is_empty(), "{who:?}: tomt nett");
            assert!(d.pos.iter().chain(&d.nrm).chain(&d.uv).all(|v| v.is_finite()), "{who:?}");
            assert!(d.idx.iter().all(|i| (*i as usize) < d.pos.len() / 3), "{who:?}");
            assert!(d.led.iter().all(|v| *v >= 0.0 && (*v as usize) < model::MATS), "{who:?} har et ukjent materiale");
            for (n, m) in d.nrm.chunks_exact(3).zip(&d.led) {
                assert!((n[0].hypot(n[1]).hypot(n[2]) - 1.0).abs() < 0.2, "{who:?} har skjeve normaler: {n:?} i materiale {m}");
            }
        }
        for p in &m.pieces {
            tris += m.meshes[p.mesh].idx.len() / 3;
            assert!(matches!(p.layer, Layer::Lift(i) if (i as usize) < k.lifts.len()), "{who:?}: {:?}", p.layer);
        }
        assert!((150..260_000).contains(&tris), "{who:?}: {tris} trekanter");
        let have: BTreeSet<&str> = m.pieces.iter().filter(|p| p.pass != Pass::Glass).filter_map(|p| p.sub).map(Sub::id).collect();
        let want: BTreeSet<&str> = k.subs().into_iter().map(Sub::id).collect();
        assert_eq!(have, want, "{who:?} i {:?}", cfg.form);
    });
}

#[test]
fn hver_smaadel_kan_treffes_i_2d() {
    each(|cfg, k| {
        for want in k.subs() {
            let found = k.parts.iter().filter(|p| p.sub == want).any(|p| {
                let r = paint::place(&k, p, 1.0);
                (0..=40).any(|a| (0..=40).any(|b| paint::hit(&k, 1.0, r.x + r.w * (0.01 + 0.0245 * f64::from(a)), r.y + r.h * (0.01 + 0.0245 * f64::from(b))) == Some(want)))
            });
            assert!(found, "{want:?} i {:?} kan ikke treffes ({:?})", k.target, cfg.form);
        }
        assert_eq!(paint::hit(&k, 1.0, 9000.0, 0.0), None);
    });
}

#[test]
fn det_som_loftes_av_ligger_fritt_naar_delen_er_aapen() {
    let bad = std::cell::RefCell::new(BTreeSet::new());
    each(|cfg, k| {
        for (i, a) in k.parts.iter().enumerate() {
            for b in &k.parts[i + 1..] {
                let (la, lb) = (k.lifts[a.lift as usize], k.lifts[b.lift as usize]);
                // Det som bare løftes rett opp, står fortsatt over plassen sin.
                let stays = |l: Lift| l.lid && l.flat == (0.0, 0.0);
                if a.lift == b.lift || !(la.lid || lb.lid) || stays(la) || stays(lb) {
                    continue;
                }
                if paint::place(&k, a, 1.0).overlaps(&paint::place(&k, b, 1.0)) {
                    bad.borrow_mut().insert(format!("{:?} {:?}: {:?} over {:?}", k.target.comp, cfg.form, a.sub, b.sub));
                }
            }
        }
    });
    assert!(bad.borrow().is_empty(), "{:#?}", bad.borrow());
}

#[test]
fn loftene_gaar_ikke_inn_i_hverandre_i_3d() {
    let bad = std::cell::RefCell::new(BTreeSet::new());
    each(|cfg, k| {
        let m = shape::build(&k, cfg);
        let bounds = |i: usize| {
            let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
            for p in m.pieces.iter().filter(|p| p.layer == Layer::Lift(i as u8)) {
                let (a, b) = m.piece_bounds(p);
                lo = lo.min(a);
                hi = hi.max(b);
            }
            let s = k.lifts[i].matrix(1.0).transform_point3(Vec3::ZERO);
            (lo + s, hi + s)
        };
        for a in 0..k.lifts.len() {
            for b in a + 1..k.lifts.len() {
                // Bakpanelet gjør rammen rundt hovedkortet høyere enn kortet er.
                if k.target.comp == Comp::Board && a == 0 {
                    continue;
                }
                let (x, y) = (bounds(a), bounds(b));
                let gap = (x.0 - y.1).max(y.0 - x.1).max_element();
                if gap < 0.0 {
                    bad.borrow_mut().insert(format!("{:?} {:?}: løft {a} og {b} ({gap:.1})", k.target.comp, cfg.form));
                }
            }
        }
    });
    assert!(bad.borrow().is_empty(), "{:#?}", bad.borrow());
}

#[test]
fn delene_ligger_innenfor_planen_og_er_ikke_oppaa_hverandre() {
    let bad = std::cell::RefCell::new(BTreeSet::new());
    let whole = Rect::new(-26.0, -26.0, 52.0, 52.0);
    each(|cfg, k| {
        let room = Rect::new(whole.x, whole.y, k.w + whole.w, k.h + whole.h);
        for (i, a) in k.parts.iter().enumerate() {
            assert!(a.z.1 > a.z.0 && a.r.w > 0.0 && a.r.h > 0.0, "{a:?}");
            assert!(room.contains(a.r.x, a.r.y) && room.contains(a.r.x + a.r.w, a.r.y + a.r.h), "{:?}: {a:?}", k.target);
            for b in &k.parts[i + 1..] {
                let same = a.lift == b.lift && a.sub != b.sub && a.z.0 < b.z.1 - 0.2 && b.z.0 < a.z.1 - 0.2;
                // Kassen, rammen og kjøleribben har noe inni seg med vilje.
                let nests = |p: &Part| matches!(p.look, Look::Pcb(_) | Look::Tray | Look::Casting | Look::Shell(_) | Look::Board(_) | Look::Platters | Look::Arm | Look::AirBase | Look::AirPipes | Look::House | Look::Shroud | Look::Ports);
                if same && !nests(a) && !nests(b) && a.r.overlaps(&b.r) {
                    bad.borrow_mut().insert(format!("{:?} {:?}: {:?} {:?} og {:?} {:?}", k.target.comp, cfg.form, a.sub, a.r, b.sub, b.r));
                }
            }
        }
    });
    assert!(bad.borrow().is_empty(), "{:#?}", bad.borrow());
}

#[test]
fn komponenten_staar_paa_plassen_sin_uten_aa_speiles() {
    for cfg in setups() {
        for c in COMPS {
            for unit in [0, 1, 5, 9] {
                let (_, m) = home(Target::new(c, unit), &cfg);
                assert!((m.determinant() - 1.0).abs() < 1e-3, "{c:?} {unit}: {}", m.determinant());
                assert!(m.is_finite());
            }
        }
    }
}

#[test]
fn navnet_avgjor_brikkene_i_prosessoren() {
    for (name, ccd, cache) in [
        ("AMD Ryzen 7 2700X Eight-Core Processor", 0, false),
        ("AMD Ryzen 5 3600 6-Core Processor", 1, false),
        ("AMD Ryzen 9 5950X 16-Core Processor", 2, false),
        ("AMD Ryzen 7 5700X 8-Core Processor", 1, false),
        ("AMD Ryzen 7 5700 8-Core Processor", 0, false),
        ("AMD Ryzen 5 5500X3D 6-Core Processor", 1, true),
        ("AMD Ryzen 3 3300X 4-Core Processor", 1, false),
        ("AMD Ryzen 7 5700G with Radeon Graphics", 0, false),
        ("AMD Ryzen 7 9800X3D 8-Core Processor", 1, true),
        ("AMD Ryzen 9 7950X3D 16-Core Processor", 2, true),
        ("AMD Ryzen 5 8600G w/ Radeon 760M Graphics", 0, false),
        ("AMD Ryzen Threadripper 3970X 32-Core Processor", 0, false),
        ("13th Gen Intel(R) Core(TM) i7-13700K", 0, false),
        ("", 0, false),
    ] {
        assert_eq!(chiplets(name), Chiplets { ccd, cache }, "{name}");
    }
}
