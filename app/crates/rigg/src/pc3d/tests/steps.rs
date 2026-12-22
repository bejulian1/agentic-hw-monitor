//! Byggeveiledningen og delen alene: rekkefølgen for alle oppsett, hva som er
//! med i hvert trinn, og kameraet hele veien rundt.

use super::super::guide::{self, Id, Play};
use super::super::layout::{self, Layer};
use super::super::*;
use super::{inner_of, layer_bounds, setups, whole};
use glam::Vec2;
use std::collections::BTreeMap;

fn ids(cfg: &Config) -> Vec<Id> {
    guide::plan(cfg).iter().map(|s| s.id).collect()
}

fn from(s: Setup, disks: [usize; 3]) -> Config {
    Config::resolve(&s, &Found { gpu: Some(String::new()), gpu_fans: Some(3), disks: Some(disks) })
}

#[test]
fn hver_bit_kommer_i_ett_av_trinnene() {
    for cfg in setups() {
        let m = model::build(&cfg);
        let plan = ids(&cfg);
        assert!(plan.windows(2).all(|w| w[0] < w[1]), "{plan:?}");
        for p in &m.pieces {
            let id = guide::id_of(p.comp, p.layer, &cfg);
            assert!(plan.contains(&id), "{:?} i {:?} mangler trinn ({cfg:?})", p.comp, p.layer);
        }
        // Og motsatt: ingen trinn uten noe å sette inn.
        for id in plan.into_iter().filter(|i| !matches!(i, Id::Mount | Id::Cables)) {
            assert!(m.pieces.iter().any(|p| guide::id_of(p.comp, p.layer, &cfg) == id), "{id:?} er tomt ({cfg:?})");
        }
        // Delene som er oppgitt, finnes i modellen og hører til trinnet.
        for s in guide::plan(&cfg) {
            for (c, n) in s.parts {
                assert!(n > 0);
                if m.pieces.iter().any(|p| p.comp == c) {
                    assert!(m.pieces.iter().any(|p| p.comp == c && s.id.takes(guide::id_of(c, p.layer, &cfg))), "{c:?} i {:?}", s.id);
                }
            }
        }
    }
}

#[test]
fn trinnene_folger_oppsettet() {
    let full = from(Setup::default(), [2, 2, 3]);
    let plan = guide::plan(&full);
    let count = |id: Id| plan.iter().find(|s| s.id == id).map(|s| s.parts.clone());
    assert_eq!(count(Id::Ram), Some(vec![(Comp::Ram, 4)]));
    assert_eq!((count(Id::Nvme), count(Id::Ssd), count(Id::Hdd)), (Some(vec![(Comp::Nvme, 2)]), Some(vec![(Comp::Ssd, 2)]), Some(vec![(Comp::Hdd, 3)])));
    assert_eq!(count(Id::Radiator), Some(vec![(Comp::Radiator, 1), (Comp::Push, 3), (Comp::Pull, 3)]));
    assert_eq!(count(Id::Fans), Some(vec![(Comp::Fans, 4)]), "én bak og tre foran");
    assert_eq!(count(Id::Air), None);
    // Luftkjøler i stedet for AIO.
    let air = ids(&from(Setup { cooler: "air".into(), ..Default::default() }, [1, 1, 1]));
    assert!(air.contains(&Id::Air) && !air.contains(&Id::Pump) && !air.contains(&Id::Radiator));
    // Radiatoren foran tar plassen til viftene der.
    let front = guide::plan(&from(Setup { placement: "front".into(), ..Default::default() }, [1, 1, 1]));
    assert_eq!(front.iter().find(|s| s.id == Id::Fans).unwrap().parts, vec![(Comp::Fans, 1)]);
    // Uten skjermkort, disker og deksel.
    let bare = from(Setup { gpu: "none".into(), shroud: false, disks: "manual".into(), nvme: 0, ssd: 0, hdd: 0, ..Default::default() }, [0; 3]);
    let plan = guide::plan(&bare);
    for id in [Id::Gpu, Id::Nvme, Id::Ssd, Id::Hdd, Id::Shroud] {
        assert!(plan.iter().all(|s| s.id != id), "{id:?}");
    }
    let plugs = |c: &Config| guide::plan(c).iter().find(|s| s.id == Id::Cables).unwrap().parts[0].1;
    assert_eq!(plugs(&bare) + 1, plugs(&full), "ingen plugg til et kort som ikke er der");
}

#[test]
fn rekkefolgen_kan_bygges() {
    for cfg in setups() {
        let plan = ids(&cfg);
        let at = |id: Id| plan.iter().position(|i| *i == id);
        let before = |a: Id, b: Id| if let (Some(a), Some(b)) = (at(a), at(b)) { assert!(a < b, "{cfg:?}") };
        before(Id::Cpu, Id::Pump);
        before(Id::Cpu, Id::Air);
        before(Id::Nvme, Id::Covers);
        before(Id::Case, Id::Mount);
        before(Id::Mount, Id::Gpu);
        before(Id::Radiator, Id::Pump);
        before(Id::Psu, Id::Cables);
        before(Id::Gpu, Id::Cables);
        before(Id::Cables, Id::Shroud);
        before(Id::Cables, Id::Back);
        assert_eq!((plan[0], plan[plan.len() - 1]), (Id::Board, Id::Glass));
    }
}

#[test]
fn trinnene_bygger_opp_maskinen_og_kan_snus() {
    for cfg in setups() {
        let m = model::build(&cfg);
        let plan = ids(&cfg);
        for (i, id) in plan.iter().copied().enumerate() {
            for p in &m.pieces {
                let (c, l) = (p.comp, p.layer);
                let mine = guide::id_of(c, l, &cfg);
                let end = guide::shift(id, 1.0, c, l, &cfg);
                assert_eq!(end.is_some(), mine <= id, "senere deler er skjult");
                // Slutten på et trinn er starten på det neste.
                if let (Some(end), Some(next)) = (end, plan.get(i + 1)) {
                    let start = guide::shift(*next, 0.0, c, l, &cfg).unwrap();
                    assert_eq!(start, end, "{c:?} hopper mellom {id:?} og {next:?}");
                }
                if id == Id::Glass {
                    assert_eq!(end, Some([0.0; 3]), "{c:?} er ikke på plass til slutt");
                }
                // Det som er montert, står i ro.
                if mine < id && id != Id::Mount {
                    assert_eq!(guide::shift(id, 0.0, c, l, &cfg), end);
                }
            }
        }
    }
}

#[test]
fn like_deler_gaar_en_om_gangen_og_alle_kommer_fram() {
    for cfg in setups() {
        let ram: Vec<Layer> = (0..cfg.units(Comp::Ram)).map(Layer::Ram).collect();
        for (i, l) in ram.iter().enumerate() {
            assert_eq!((guide::progress(*l, &cfg, 0.0), guide::progress(*l, &cfg, 1.0)), (0.0, 1.0));
            if i > 0 {
                assert!(guide::progress(*l, &cfg, 0.4) < guide::progress(ram[i - 1], &cfg, 0.4));
            }
        }
        for l in (0..cfg.hdd).map(Layer::Hdd).chain((0..cfg.ssd).map(Layer::Ssd)) {
            assert_eq!((guide::progress(l, &cfg, 0.0), guide::progress(l, &cfg, 1.0)), (0.0, 1.0));
        }
    }
}

#[test]
fn avspillingen_stopper_av_seg_selv() {
    let run = |mut p: Play, full: bool| {
        let mut n = 0;
        while p.tick(0.016, full) {
            n += 1;
            assert!(n < 400, "tegner uten stopp");
        }
        (p, n)
    };
    let (p, n) = run(Play::new(Id::Gpu, false, true), true);
    assert_eq!((p.t, p.seen), (1.0, 1.0));
    assert!(n > 60, "bevegelsen skal rekke å bli sett");
    assert_eq!(run(Play::new(Id::Gpu, true, true), true).0.t, 0.0, "demontert er delen ute");
    // Redusert bevegelse: delen står utenfor plassen til glideren flytter den.
    for apart in [false, true] {
        let (p, n) = run(Play::new(Id::Gpu, apart, false), false);
        assert_eq!((p.t, p.seen, n), (0.0, 1.0, 0));
    }
    // Pilene er der til delen er på plass, og hele tiden når den tas av.
    let mut p = Play::new(Id::Gpu, false, true);
    let mut hint = |t: f64| {
        p.put(t);
        p.hint()
    };
    assert_eq!((hint(0.0), hint(0.5), hint(1.0)), (1.0, 1.0, 0.0));
    let mut off = Play::new(Id::Gpu, true, true);
    off.put(1.0);
    assert_eq!(off.hint(), 1.0);
    let mut p = Play::new(Id::Gpu, false, true);
    p.put(0.3);
    assert_eq!(run(p, true).0.t, 0.3, "glideren bestemmer");
    assert!(!Play::new(Id::Board, false, false).tick(0.016, false));
}

fn vec3(p: [f64; 3]) -> Vec3 {
    Vec3::from_array(p.map(|v| v as f32))
}

fn view(aspect: f32) -> View {
    let mut v = View::new();
    v.aspect = aspect;
    v.motion = Level::Off;
    v
}

/// Hjørnene i bildet: alt skal være innenfor.
fn inside_frame(f: &Frame, pts: &[Vec3], what: &str) -> (Vec2, Vec2) {
    let (mut lo, mut hi) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
    for p in pts {
        let q = f.view_proj.project_point3(*p);
        assert!(q.x.abs() <= 1.0 && q.y.abs() <= 1.0 && (0.0..=1.0).contains(&((q.z + 1.0) / 2.0)), "{what}: {q}");
        lo = lo.min(q.truncate());
        hi = hi.max(q.truncate());
    }
    (lo, hi)
}

#[test]
fn hvert_trinn_faar_plass_i_bildet() {
    let mut list = vec![from(Setup::default(), [2, 2, 3]), from(Setup { form: "itx".into(), radiator: 240, placement: "front".into(), ..Default::default() }, [1, 1, 1])];
    list.push(from(Setup { form: "matx".into(), cooler: "air".into(), ..Default::default() }, [1, 6, 6]));
    for cfg in list {
        let m = model::build(&cfg);
        let s = Scene::new(&cfg, &m);
        for aspect in [0.8, 1.3, 2.4] {
            for id in ids(&cfg) {
                let mut v = view(aspect);
                v.set_guide(Some((id, false)));
                v.fit(whole(&s));
                for t in [0.0, 0.5, 1.0] {
                    v.guide.as_mut().unwrap().put(t);
                    let (f, targets) = v.frame(whole(&s), &[], (1000.0 * aspect) as i32, 1000, 1.0);
                    let g = v.guide.unwrap();
                    let pts = v.corners(&s, 0.0, None, |c, l| g.shift(c.comp, l, &cfg).is_some());
                    inside_frame(&f, &pts, &format!("{id:?} {t} {aspect}"));
                    // Pilen er også med når delen er lengst ute.
                    if t == 0.0 {
                        for c in guide3d::cues(&s, &g) {
                            let lift = vec3(g.stand(Comp::Board, c.lead, &cfg)) - if id.bench() { Vec3::Z * guide::PARK as f32 } else { Vec3::ZERO };
                            let (a, b) = (Vec3::from(c.arrow.min) + lift, Vec3::from(c.arrow.max) + lift);
                            inside_frame(&f, &[(a + b) / 2.0], &format!("pilen i {id:?} {aspect}"));
                        }
                    }
                    // Det som ikke er tilført, tegnes ikke og kan ikke velges.
                    for (i, p) in s.pieces.iter().enumerate() {
                        let drawn = f.draws.iter().any(|d| matches!(d.mesh, MeshRef::Piece(n) if n == i));
                        assert_eq!(drawn, guide::id_of(p.target.comp, p.layer, &cfg) <= id, "{:?} i {id:?}", p.target);
                    }
                    assert!(targets.iter().all(|t| s.pieces.iter().any(|p| p.target == *t && guide::id_of(t.comp, p.layer, &cfg) <= id)));
                }
            }
        }
    }
}

#[test]
fn pilene_peker_inn_og_ut() {
    let cfg = from(Setup::default(), [2, 2, 3]);
    let m = model::build(&cfg);
    let s = Scene::new(&cfg, &m);
    for id in ids(&cfg) {
        for apart in [false, true] {
            let c = guide3d::cues(&s, &Play::new(id, apart, false));
            assert_eq!(c.len(), guide::groups(id, &cfg).len(), "{id:?}");
            for c in &c {
                assert!(c.arrow.verts() > 0 && c.rails.verts() > 0, "{id:?}");
            }
        }
    }
    assert_eq!(guide::groups(Id::Fans, &cfg).len(), 2, "viftene bak og foran går hver sin vei");
}

#[test]
fn kameraet_folger_trinnene_til_du_vrir_selv() {
    let cfg = from(Setup::default(), [1, 1, 1]);
    let m = model::build(&cfg);
    let s = Scene::new(&cfg, &m);
    let mut v = view(1.3);
    v.set_guide(Some((Id::Gpu, false)));
    v.fit(whole(&s));
    assert!((wrap(v.goal.yaw - guide::view(Id::Gpu).0)).abs() < 1e-3);
    v.set_guide(Some((Id::Back, false)));
    assert!((wrap(v.goal.yaw - guide::view(Id::Back).0)).abs() < 1e-3);
    v.rotate_by(37.0, 0.0);
    let own = v.goal.yaw;
    v.set_guide(Some((Id::Panels, false)));
    assert_eq!(v.goal.yaw, own, "vinkelen du valgte, blir stående");
    v.reset_guide();
    assert!((wrap(v.goal.yaw - guide::view(Id::Panels).0)).abs() < 1e-3);
}

/// Alle vinklene en del kan ses fra, også rett under og opp ned.
fn around() -> impl Iterator<Item = (f32, f32)> {
    (0..8).flat_map(|y| [-180.0, -135.0, -90.0, -45.0, 0.0, 45.0, 90.0, 135.0].map(|p| (y as f32 * 45.0, p)))
}

/// Vrir delen hele veien rundt og kontrollerer at den er alene, midt i bildet
/// og innenfor, uten at avstanden eller sentrum endres.
fn turn_around(v: &mut View, w: World, f: Target) {
    v.fit(w);
    let (dist, mid) = (v.cam.dist, v.cam.target);
    let pts = v.points_of(w, f);
    assert!(!pts.is_empty(), "{f:?}");
    let mut biggest = 0.0f32;
    for (yaw, pitch) in around() {
        (v.cam.yaw, v.cam.pitch, v.goal.yaw, v.goal.pitch) = (yaw, pitch, yaw, pitch);
        v.fit(w);
        assert_eq!((v.cam.dist, v.cam.target), (dist, mid), "{f:?} hopper når den vris");
        assert_eq!((v.goal.yaw, v.goal.pitch), (yaw, pitch), "{f:?}: vinkelen tvinges tilbake");
        let (frame, targets) = v.frame(w, &[], (1000.0 * v.aspect) as i32, 1000, 1.0);
        assert!(frame.view_proj.is_finite());
        let (lo, hi) = inside_frame(&frame, &pts, &format!("{f:?} {yaw} {pitch}"));
        biggest = biggest.max((hi - lo).max_element());
        assert!(targets.iter().all(|t| solo::belongs(f, *t)), "{f:?}: {targets:?} er også med");
        assert!(!frame.draws.is_empty() || matches!(f.comp, Comp::Hoses | Comp::Cables), "{f:?} er borte");
    }
    assert!(biggest > 1.0 / v.aspect.max(1.0), "{f:?} er for liten: {biggest}");
}

#[test]
fn hver_del_kan_ses_alene_hele_veien_rundt() {
    let cfg = from(Setup::default(), [2, 2, 3]);
    let m = model::build(&cfg);
    let s = Scene::new(&cfg, &m);
    for aspect in [0.8, 1.6] {
        for f in cfg.targets() {
            let mut v = view(aspect);
            // Slangene og kablene er egne nett; rammen kommer når de er laget.
            v.rope_box = vec![(Comp::Hoses, Vec3::new(-60.0, 0.0, 10.0), Vec3::new(80.0, 60.0, 60.0)), (Comp::Cables, Vec3::new(-90.0, -80.0, -10.0), Vec3::new(80.0, 90.0, 40.0))];
            v.fit(whole(&s));
            v.set_solo(Some(f));
            turn_around(&mut v, whole(&s), f);
        }
    }
}

#[test]
fn smaadelene_kan_ses_alene_hele_veien_rundt() {
    let cfg = from(Setup::default(), [1, 1, 1]);
    let m = model::build(&cfg);
    let s = Scene::new(&cfg, &m);
    for t in cfg.targets().into_iter().filter(|t| t.inside() == Some(*t)) {
        let k = inner_of(&cfg, t);
        let w = World { s: &s, inner: Some(&k) };
        let mut subs: Vec<Target> = k.pieces.iter().map(|p| p.target).collect();
        subs.dedup();
        for f in subs {
            let mut v = view(1.3);
            v.fit(whole(&s));
            v.open = Some(t);
            v.inner_goal = 1.0;
            v.enter(&k);
            v.fit(w);
            v.set_solo(Some(f));
            turn_around(&mut v, w, f);
        }
    }
}

#[test]
fn tilbake_er_trinnet_og_kameraet_de_samme() {
    let cfg = from(Setup::default(), [1, 1, 1]);
    let m = model::build(&cfg);
    let s = Scene::new(&cfg, &m);
    let mut v = view(1.3);
    v.set_guide(Some((Id::Gpu, false)));
    v.fit(whole(&s));
    v.rotate_by(12.0, 4.0);
    v.goal.zoom = 1.4;
    v.focus = Some(Comp::Gpu.into());
    v.fit(whole(&s));
    let (goal, focus, step) = (v.goal, v.focus, v.guide.unwrap().id);
    v.set_solo(Some(Comp::Gpu.into()));
    v.fit(whole(&s));
    v.set_side("under");
    assert_eq!(v.side(), Some("under"));
    v.rotate_by(500.0, 130.0);
    v.fit(whole(&s));
    assert_eq!(v.guide.unwrap().id, step);
    // Tilbakestilling mens delen er alene gir vinkelen den startet med.
    v.reset_solo();
    assert!(wrap(v.goal.yaw - goal.yaw).abs() < 1e-2 && wrap(v.goal.pitch - goal.pitch).abs() < 1e-2);
    v.rotate_by(77.0, 200.0);
    // En annen del tar over uten at utgangspunktet går tapt.
    v.set_solo(Some(Comp::Psu.into()));
    v.fit(whole(&s));
    v.set_solo(None);
    assert!(wrap(v.goal.yaw - goal.yaw).abs() < 1e-2, "{} {}", v.goal.yaw, goal.yaw);
    assert_eq!((v.goal.pitch, v.goal.zoom, v.goal.dist, v.goal.target, v.focus), (goal.pitch, goal.zoom, goal.dist, goal.target, focus));
    assert_eq!(v.guide.unwrap().id, step);
    assert!(v.solo.stash.is_none());
}

#[test]
fn du_kan_vri_helt_rundt_bare_naar_delen_er_alene() {
    let mut v = view(1.3);
    v.rotate_by(0.0, 500.0);
    assert!(v.goal.pitch <= PITCH.1, "maskinen kan ikke snus opp ned");
    v.set_solo(Some(Comp::Gpu.into()));
    let from = v.goal.pitch;
    v.rotate_by(0.0, 180.0);
    assert!((v.goal.pitch - from).abs() > 40.0, "ingen stopp over eller under");
    for (id, ..) in solo::SIDES {
        v.set_side(id);
        assert_eq!(v.side(), Some(id));
    }
}

#[test]
fn delene_i_trinnet_kan_treffes_i_2d() {
    for cfg in setups() {
        let c = layout::case(cfg.form);
        let all = flat::items(&cfg, &c, 0.0, Hide::None);
        let mut missed: BTreeMap<String, ()> = BTreeMap::new();
        for id in ids(&cfg) {
            let mut p = Play::new(id, false, false);
            for t in [0.0, 1.0] {
                p.put(t);
                let now: Vec<_> = all.iter().filter_map(|i| guide2d::at(i, &p, &cfg, &c).map(|r| flat::Item { r: r.0, ..*i })).collect();
                assert!(now.iter().all(|i| guide::id_of(i.target.comp, i.layer, &cfg) <= id), "senere deler er skjult");
                assert!(now.iter().all(|i| i.r.w > 0.0 && i.r.h > 0.0));
                let whole = guide2d::reach(&all, &p, &cfg, &c);
                for i in &now {
                    assert!(whole.x <= i.r.x + 0.01 && whole.x + whole.w >= i.r.x + i.r.w - 0.01, "{:?} i {id:?} er utenfor utsnittet", i.target);
                }
                // Hoveddelen kan klikkes der den står. Bakplaten synes ikke forfra.
                let main = guide::plan(&cfg).into_iter().find(|s| s.id == id).unwrap().parts[0].0;
                let hit = now.iter().filter(|i| i.target.comp == main).any(|i| {
                    (0..=8).any(|a| (0..=8).any(|b| flat::hit_in(&now, &cfg, &c, 0.0, i.r.x + i.r.w * (0.02 + 0.12 * f64::from(a)), i.r.y + i.r.h * (0.02 + 0.12 * f64::from(b))).is_some_and(|t| t.comp == main)))
                });
                if !hit {
                    missed.insert(format!("{main:?} i {id:?} ved {t}"), ());
                }
            }
        }
        assert!(missed.is_empty(), "{missed:#?} ({cfg:?})");
    }
}

#[test]
fn delen_er_midt_i_bildet_ogsaa_mens_den_staar_utenfor_plassen_sin() {
    let cfg = from(Setup::default(), [2, 2, 3]);
    let m = model::build(&cfg);
    let s = Scene::new(&cfg, &m);
    for step in guide::plan(&cfg) {
        for apart in [false, true] {
            for (c, _) in step.parts.iter().filter(|p| !matches!(p.0, Comp::Hoses | Comp::Cables)) {
                let f = Target::from(*c);
                let mut v = view(1.3);
                v.set_guide(Some((step.id, apart)));
                v.fit(whole(&s));
                v.set_solo(Some(f));
                v.fit(whole(&s));
                let (frame, _) = v.frame(whole(&s), &[], 1300, 1000, 1.0);
                let drawn: Vec<Vec3> = s
                    .pieces
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| frame.draws.iter().any(|d| matches!(d.mesh, MeshRef::Piece(n) if n == *i)))
                    .flat_map(|(_, p)| box_corners(p, v.place(&s, p.target.comp, p.layer, 0.0)))
                    .collect();
                assert!(!drawn.is_empty(), "{f:?} i {:?}", step.id);
                let (lo, hi) = inside_frame(&frame, &drawn, &format!("{f:?} i {:?}, demontering {apart}", step.id));
                assert!(((lo + hi) / 2.0).length() < 0.35, "{f:?} i {:?} står skjevt: {lo} {hi}", step.id);
            }
        }
    }
    // Dekslene er ikke satt på ennå, så de følger ikke med hovedkortet.
    let mut v = view(1.3);
    v.set_guide(Some((Id::Board, false)));
    v.set_solo(Some(Comp::Board.into()));
    v.fit(whole(&s));
    let (frame, _) = v.frame(whole(&s), &[], 1300, 1000, 1.0);
    let has = |l: Layer| s.pieces.iter().enumerate().any(|(i, p)| p.layer == l && frame.draws.iter().any(|d| matches!(d.mesh, MeshRef::Piece(n) if n == i)));
    assert!(has(Layer::Board) && !has(Layer::M2Cover));
}

#[test]
fn det_tegnes_bare_mens_noe_beveger_seg() {
    let cfg = from(Setup::default(), [1, 1, 1]);
    let m = model::build(&cfg);
    let s = Scene::new(&cfg, &m);
    let mut v = view(1.3);
    v.motion = Level::Full;
    let mut now = 10.0;
    let mut settle = |v: &mut View, what: &str| {
        for n in 0..1500 {
            now += 0.016;
            let (busy, draw) = v.advance(now, whole(&s));
            if draw {
                v.dirty = false;
            }
            if !busy && !v.dirty {
                return n;
            }
        }
        panic!("{what}: tegner uten stopp");
    };
    // På benken er det ingen vifter, så alt faller til ro.
    v.set_guide(Some((Id::Cpu, false)));
    assert!(settle(&mut v, "trinnet") > 60, "delen skal gå på plass mens du ser på");
    assert_eq!(v.guide.unwrap().t, 1.0);
    v.set_solo(Some(Comp::Cpu.into()));
    settle(&mut v, "delen alene");
    v.set_side("under");
    settle(&mut v, "undersiden");
    assert_eq!(v.side(), Some("under"));
    assert!(View::axes(v.cam.yaw, v.cam.pitch).0.dot(Vec3::NEG_Z) > 0.999, "kontaktfeltet vender mot kameraet");
    v.set_side("over");
    settle(&mut v, "oversiden");
    assert!(View::axes(v.cam.yaw, v.cam.pitch).0.dot(Vec3::Z) > 0.999, "lokket vender mot kameraet");
    v.set_solo(None);
    settle(&mut v, "tilbake");
    assert_eq!(v.guide.unwrap().id, Id::Cpu);
    // Med viftene i bildet: delen alene stopper det som ikke synes.
    v.set_guide(Some((Id::Gpu, false)));
    v.set_solo(Some(Comp::Nvme.into()));
    settle(&mut v, "viftene er ikke med");
}

#[test]
fn bakradiator_erstatter_bakviften_og_blaser_ut() {
    for form in ["atx", "matx", "itx"] {
        let cfg = from(Setup { form: form.into(), placement: "rear".into(), ..Default::default() }, [1, 1, 1]);
        let m = model::build(&cfg);
        assert_eq!(cfg.radiator, 120);
        let rad = layout::rad_place(&m.case, &cfg);
        assert!(rad.m.z_axis.x < -0.99);
        let parts = guide::plan(&cfg);
        let step = |id| parts.iter().find(|s| s.id == id).unwrap();
        assert_eq!(step(Id::Radiator).parts, [(Comp::Radiator, 1), (Comp::Push, 1), (Comp::Pull, 1)]);
        assert_eq!(guide::groups(Id::Fans, &cfg), [vec![Layer::FanFront]]);
        assert!(!m.pieces.iter().any(|p| p.layer == Layer::FanRear));
        let flat = flat::items(&cfg, &m.case, 0.0, Hide::None);
        assert!(!flat.iter().any(|p| p.layer == Layer::FanRear));
        assert_eq!(flat.iter().filter(|p| p.layer == Layer::FanFront).count(), step(Id::Fans).parts[0].1);
        let pull = layer_bounds(&m, &cfg, Layer::Pull, 0.0).unwrap();
        assert!(pull.0.x >= -m.case.l as f32 / 2.0);
        for layer in [Layer::Push, Layer::Rad, Layer::Pull] {
            let (lo, hi) = layer_bounds(&m, &cfg, layer, 0.0).unwrap();
            for other in [Layer::Cooler, Layer::Gpu] {
                let (a, b) = layer_bounds(&m, &cfg, other, 0.0).unwrap();
                assert!((lo - b).max(a - hi).max_element() >= 0.0, "{form}: {layer:?} og {other:?}");
            }
        }
    }
}
