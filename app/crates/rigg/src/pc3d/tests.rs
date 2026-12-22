//! Oppsett, autovalg, geometri, plukking og eksplodering, uten GL.

use super::flat::{self, Kind};
use super::*;
use serde_json::json;

mod steps;

fn setups() -> Vec<Config> {
    let mut out = Vec::new();
    let found = |disks| Found { gpu: Some("NVIDIA GeForce RTX 3080".into()), gpu_fans: Some(3), disks: Some(disks) };
    for form in ["atx", "matx", "itx"] {
        for cooler in ["aio-push-pull", "aio-single", "air"] {
            for radiator in [120, 240, 280, 360] {
                for placement in ["top", "front", "rear"] {
                    for ram in [1, 2, 4] {
                        if (placement == "rear" && radiator != 120) || (cooler == "air" && (radiator != 240 || placement == "front")) || (ram != 4 && radiator != 240) {
                            continue;
                        }
                        let s = Setup { form: form.into(), cooler: cooler.into(), radiator, placement: placement.into(), ram, ..Default::default() };
                        // Fullt av disker, og noen færre; de står ulikt.
                        for disks in [[4, 6, 6], [2, 3, 4], [1, 1, 3], [1, 2, 1]] {
                            let c = Config::resolve(&s, &found(disks));
                            if !out.contains(&c) {
                                out.push(c);
                            }
                        }
                    }
                }
            }
        }
    }
    out.push(Config::resolve(&Setup { gpu: "none".into(), shroud: false, disks: "manual".into(), nvme: 0, ssd: 0, hdd: 0, ..Default::default() }, &found([0; 3])));
    out
}

#[test]
fn auto_avgjores_av_det_som_er_funnet() {
    let auto = Setup::default();
    let none = Config::resolve(&auto, &Found::default());
    assert_eq!((none.gpu_fans, none.nvme, none.ssd, none.hdd), (0, 0, 0, 0), "ingenting tegnes før det er funnet");
    assert_eq!((none.ram, none.push_pull, none.radiator, none.mount == Mount::Top), (4, true, 360, true));
    let f = Found { gpu: Some("RTX 3080".into()), gpu_fans: Some(2), disks: Some([1, 2, 9]) };
    let c = Config::resolve(&auto, &f);
    assert_eq!((c.gpu_fans, c.nvme, c.ssd, c.hdd), (2, 1, 2, 6), "harddiskene stopper der buret er fullt");
    assert_eq!(Config::resolve(&auto, &Found { gpu_fans: Some(3), ..f.clone() }).gpu_fans, 3);
    let manual = Setup { gpu: "none".into(), disks: "manual".into(), nvme: 2, ssd: 0, hdd: 1, form: "itx".into(), ..Default::default() };
    let c = Config::resolve(&manual, &f);
    assert_eq!((c.gpu_fans, c.nvme, c.ssd, c.hdd, c.ram, c.radiator), (0, 1, 0, 1, 2, 240), "Mini-ITX har ett M.2-spor og to minnespor");
    assert!(!c.comps().contains(&Comp::Gpu) && !c.comps().contains(&Comp::Ssd));
}

#[test]
fn usb_disker_telles_ikke_med_i_kabinettet() {
    let v = json!({"disks": {"disks": [
        {"id": "nvme0n1", "kind": "NVMe", "bus": "nvme", "removable": false},
        {"id": "sda", "kind": "SSD", "bus": "sata", "removable": false},
        {"id": "sdb", "kind": "HDD", "bus": "sata", "removable": false},
        {"id": "sdc", "kind": "HDD", "bus": "usb", "removable": false},
        {"id": "sdd", "kind": "SSD", "bus": "USB", "removable": true},
        {"id": "sde", "bus": "sata"}
    ]}});
    assert_eq!(count_disks(&v), Some([1, 2, 1]));
    assert_eq!(count_disks(&json!({"disks": {"disks": []}})), Some([0; 3]));
    assert_eq!(count_disks(&json!({})), None, "disklisten er ikke lest ennå");
}

#[test]
fn geometrien_er_hel_i_alle_oppsett() {
    for cfg in setups() {
        let m = model::build(&cfg);
        assert!(m.meshes.len() > 20);
        let mut tris = 0;
        for (i, d) in m.meshes.iter().enumerate() {
            assert!(!d.idx.is_empty(), "{cfg:?}: nett {i} er tomt");
            assert!(d.pos.iter().chain(&d.nrm).chain(&d.uv).all(|v| v.is_finite()), "{cfg:?}: nett {i}");
            assert!(d.idx.iter().all(|k| (*k as usize) < d.pos.len() / 3), "nett {i}");
            assert!(d.led.iter().all(|v| *v >= 0.0 && (*v as usize) < model::MATS), "nett {i} har et ukjent materiale");
            assert!(d.nrm.chunks_exact(3).all(|n| (n[0].hypot(n[1]).hypot(n[2]) - 1.0).abs() < 0.2), "nett {i} har skjeve normaler");
        }
        for p in &m.pieces {
            tris += m.meshes[p.mesh].idx.len() / 3;
        }
        assert!((20_000..420_000).contains(&tris), "{tris} trekanter");
        // Hver del i listen har minst én bit som kan pekes på, og omvendt.
        let mut have: Vec<Comp> = m.pieces.iter().filter(|p| p.pass != Pass::Glass).map(|p| p.comp).collect();
        have.extend(model::ropes(&m.case, &cfg, 0.0).into_iter().map(|r| r.0));
        have.sort_by_key(|c| c.index());
        have.dedup();
        assert_eq!(have, cfg.comps(), "{cfg:?}");
    }
    assert_eq!(model::palette(&Config::default()).len(), model::MATS);
}

/// Bare maskinen, uten noe åpnet.
fn whole(s: &Scene) -> World<'_> {
    World { s, inner: None }
}

/// Rammen rundt et lag når glideren står på `e`.
fn layer_bounds(m: &model::Model, cfg: &Config, l: Layer, e: f64) -> Option<(Vec3, Vec3)> {
    let mat = layout::layer_matrix(l, cfg, &m.case, e);
    let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for p in m.pieces.iter().filter(|p| p.layer == l) {
        let (a, b) = m.piece_bounds(p);
        for i in 0..8 {
            let c = mat.transform_point3(Vec3::new(if i & 1 == 0 { a.x } else { b.x }, if i & 2 == 0 { a.y } else { b.y }, if i & 4 == 0 { a.z } else { b.z }));
            lo = lo.min(c);
            hi = hi.max(c);
        }
    }
    lo.is_finite().then_some((lo, hi))
}

#[test]
fn eksploderte_lag_kolliderer_ikke() {
    let mut bad = std::collections::BTreeMap::new();
    for cfg in setups() {
        let m = model::build(&cfg);
        let mut layers = vec![Layer::Glass, Layer::Front, Layer::Top, Layer::Shroud, Layer::Cooler, Layer::Push, Layer::Rad, Layer::Pull, Layer::Gpu, Layer::Psu, Layer::FanFront, Layer::FanRear, Layer::Cpu];
        layers.extend((0..cfg.ram).map(Layer::Ram));
        layers.extend((0..cfg.ssd).map(Layer::Ssd));
        layers.extend((0..cfg.hdd).map(Layer::Hdd));
        for (i, a) in layers.iter().enumerate() {
            let Some(x) = layer_bounds(&m, &cfg, *a, 1.0) else { continue };
            for b in &layers[i + 1..] {
                let Some(y) = layer_bounds(&m, &cfg, *b, 1.0) else { continue };
                let gap = (x.0 - y.1).max(y.0 - x.1).max_element();
                if gap < -1.0 {
                    bad.insert(format!("{a:?} og {b:?} ({:?}, luft {}, topp {}, {} mm)", cfg.form, !cfg.aio, cfg.mount == Mount::Top, cfg.radiator), -gap);
                }
            }
        }
    }
    assert!(bad.is_empty(), "går inn i hverandre ved 100 %: {bad:#?}");
}

#[test]
fn push_radiator_og_pull_skilles_i_rekkefolge() {
    for top in ["top", "front", "rear"] {
        let cfg = Config::resolve(&Setup { placement: top.into(), ..Default::default() }, &Found::default());
        let m = model::build(&cfg);
        let axis = if cfg.mount == Mount::Top { 1 } else { 0 };
        let mid = |l: Layer, e: f64| {
            let (a, b) = layer_bounds(&m, &cfg, l, e).unwrap();
            ((a + b) / 2.0)[axis]
        };
        for e in [0.0, 0.25, 0.5, 0.75, 1.0] {
            // Begge stående radiatorer blåser mot bakveggen.
            let (p, r, q) = (mid(Layer::Push, e), mid(Layer::Rad, e), mid(Layer::Pull, e));
            assert!(if cfg.mount == Mount::Top { p < r && r < q } else { p > r && r > q }, "{top} {e}: {p} {r} {q}");
        }
        let closed = (mid(Layer::Push, 0.0) - mid(Layer::Rad, 0.0)).abs();
        assert!((closed - 26.0).abs() < 6.0, "viftene ligger inntil radiatoren: {closed}");
        assert!((mid(Layer::Push, 1.0) - mid(Layer::Rad, 1.0)).abs() > closed + 35.0);
    }
}

#[test]
fn prosessoren_synes_mellom_sokkelen_og_kjoleren() {
    for cooler in ["aio-push-pull", "air"] {
        let cfg = Config::resolve(&Setup { cooler: cooler.into(), ..Default::default() }, &Found::default());
        let m = model::build(&cfg);
        let z = |l: Layer| layer_bounds(&m, &cfg, l, 1.0).unwrap();
        let cpu = z(Layer::Cpu);
        assert!(z(Layer::Cooler).0.z - cpu.1.z > 40.0, "kjøleren er løftet godt over");
        assert!(cpu.0.z > m.case.bz as f32 + 26.0 + 25.0, "prosessoren er løftet av sokkelen");
    }
}

#[test]
fn slangene_og_kablene_folger_delene() {
    let cfg = Config::default();
    let c = layout::case(cfg.form);
    for e in [0.0, 0.3, 0.6, 1.0] {
        let list = model::ropes(&c, &cfg, e);
        assert_eq!(list.iter().map(|r| r.0).collect::<Vec<_>>(), [Comp::Hoses, Comp::Cables]);
        for (_, d) in &list {
            assert!(d.pos.iter().chain(&d.nrm).all(|v| v.is_finite()));
        }
        // Slangen når radiatoren.
        let r = layout::layer_matrix(Layer::Rad, &cfg, &c, e).transform_point3(Vec3::ZERO).y;
        assert!(list[0].1.max[1] > c.h as f32 / 2.0 - 75.0 + r, "{e}: {:?}", list[0].1.max);
    }
    let samlet = &model::ropes(&c, &cfg, 0.0)[0].1;
    assert!(samlet.max[2] < c.w as f32 / 2.0 - 6.0, "slangene går klar av sideglasset: {}", samlet.max[2]);
}

#[test]
fn lagene_og_vinklene_kjennes_igjen() {
    for (id, _, e, hide) in LAYERS {
        assert_eq!(current_layer(e, hide), Some(id));
    }
    assert_eq!(current_layer(0.5, Hide::None), None);
    let mut v = View::new();
    for (id, ..) in VIEWS {
        v.set_view(id);
        assert_eq!(v.current_view(), Some(id));
    }
    v.rotate_by(7.0, 0.0);
    assert_eq!(v.current_view(), None);
    assert!(Hide::Rest.hides(Comp::Gpu) && !Hide::Rest.hides(Comp::Battery) && !Hide::Rest.hides(Comp::Ram));
    assert!(Hide::Glass.hides(Comp::Glass) && !Hide::Glass.hides(Comp::Case));
}

#[test]
fn kameraet_faar_med_alt() {
    // Alle formatene og begge plasseringene, også små kabinetter.
    let itx = Config::resolve(&Setup { form: "itx".into(), radiator: 240, cooler: "aio-single".into(), ..Default::default() }, &Found::default());
    let air = Config::resolve(&Setup { form: "matx".into(), cooler: "air".into(), ..Default::default() }, &Found::default());
    let front = Config::resolve(&Setup { placement: "front".into(), ..Default::default() }, &Found::default());
    for cfg in [Config::default(), itx, air, front] {
        let m = model::build(&cfg);
        let s = Scene::new(&cfg, &m);
        for aspect in [0.8, 1.3, 2.4] {
            for (id, ..) in VIEWS {
                for (_, _, e, hide) in LAYERS {
                    let mut v = View::new();
                    v.aspect = aspect;
                    v.motion = Level::Off;
                    v.set_view(id);
                    v.set_hide(hide);
                    v.set_explode(e, true);
                    v.fit(whole(&s));
                    let (f, targets) = v.frame(whole(&s), &[], (1000.0 * aspect) as i32, 1000, 1.0);
                    for p in s.corners(e, |t| !hide.hides(t.comp)) {
                        let q = f.view_proj.project_point3(p);
                        assert!(q.x.abs() < 1.0 && q.y.abs() < 1.0 && q.z.abs() <= 1.0, "{id} {hide:?} {e} {aspect}: {q}");
                    }
                    assert!(f.draws.iter().all(|d| d.pick as usize <= targets.len()));
                }
            }
        }
    }
}

#[test]
fn fokus_zoomer_til_delen_og_snur_kameraet_til_forsiden() {
    let cfg = Config::default();
    let m = model::build(&cfg);
    let s = Scene::new(&cfg, &m);
    let mut v = View::new();
    v.motion = Level::Off;
    v.fit(whole(&s));
    let far = v.cam.dist;
    v.set_view("bakfra");
    v.goal.yaw = -150.0;
    v.focus_on(Some(Comp::Battery.into()));
    v.fit(whole(&s));
    assert!(v.cam.dist < far / 3.0);
    assert!(v.goal.yaw.to_radians().cos() > 0.5);
    let b = layout::case(cfg.form).at(152.0, 222.0, 2.0);
    assert!((v.cam.target - Vec3::new(b[0] as f32, b[1] as f32, b[2] as f32)).length() < 12.0);
    v.set_hide(Hide::Rest);
    assert_eq!(v.focus, Some(Comp::Battery.into()));
    v.focus_on(Some(Comp::Psu.into()));
    v.set_hide(Hide::Rest);
    assert_eq!(v.focus, None, "en skjult del kan ikke ha fokus");
}

#[test]
fn hver_del_kan_treffes_i_2d() {
    for cfg in setups() {
        let c = layout::case(cfg.form);
        for hide in [Hide::None, Hide::Glass, Hide::Rest] {
            for want in cfg.targets().into_iter().filter(|t| !hide.hides(t.comp)) {
                // Delen skal kunne treffes i minst én av stillingene.
                let found = [0.0, 1.0].into_iter().any(|e| {
                    flat::items(&cfg, &c, e, hide).iter().filter(|i| i.target == want).any(|i| {
                        let r = i.r;
                        (0..=8).any(|a| (0..=8).any(|b| flat::hit(&cfg, &c, e, hide, r.x + r.w * (0.02 + 0.12 * f64::from(a)), r.y + r.h * (0.02 + 0.12 * f64::from(b))) == Some(want)))
                    })
                });
                assert!(found, "{want:?} kan ikke treffes ({cfg:?}, {hide:?})");
            }
        }
        assert_eq!(flat::hit(&cfg, &c, 0.0, Hide::None, 5000.0, 0.0), None);
    }
}

#[test]
fn eksplodert_2d_er_uten_overlapp_mellom_de_store_delene() {
    let mut bad = std::collections::BTreeMap::new();
    for cfg in setups() {
        let c = layout::case(cfg.form);
        let list: Vec<_> = flat::items(&cfg, &c, 1.0, Hide::None)
            .into_iter()
            .filter(|i| matches!(i.kind, Kind::Fan(_) | Kind::Radiator(_) | Kind::Psu | Kind::Gpu | Kind::Pump | Kind::Tower | Kind::Ram | Kind::Ssd | Kind::Hdd | Kind::Shroud | Kind::Front | Kind::Top | Kind::Cpu))
            .collect();
        for (i, a) in list.iter().enumerate() {
            for b in &list[i + 1..] {
                // Disker i samme stabel ligger med vilje litt over hverandre.
                if a.target.comp != b.target.comp && a.r.overlaps(&b.r) {
                    bad.insert(format!("{:?} og {:?} ({:?}, aio {}, topp {}, {} mm, {} vifter)", a.kind, b.kind, cfg.form, cfg.aio, cfg.mount == Mount::Top, cfg.radiator, cfg.gpu_fans), (a.r, b.r));
                }
            }
        }
    }
    assert!(bad.is_empty(), "overlapp i 2D: {bad:#?}");
}

#[test]
fn siste_endring_blir_alltid_tegnet_uten_bevegelse() {
    let cfg = Config::default();
    let m = model::build(&cfg);
    let s = Scene::new(&cfg, &m);
    let mut v = View::new();
    v.motion = Level::Off;
    let mut now = 10.0;
    let settle = |v: &mut View, now: &mut f64| {
        let mut drawn = 0;
        for _ in 0..20 {
            *now += 0.004;
            let (busy, draw) = v.advance(*now, whole(&s));
            if draw {
                drawn += 1;
                v.dirty = false;
            }
            if !busy && !v.dirty {
                break;
            }
        }
        drawn
    };
    assert!(settle(&mut v, &mut now) > 0);
    // Rett etter et bilde, med en endring som ikke selv ber om å bli tegnet.
    v.explode_goal = 1.0;
    assert!(settle(&mut v, &mut now) > 0, "glidningen ble aldri vist");
    // Bildet kom før kameraet var stilt inn på det nye oppsettet.
    v.goal.dist = 1.0;
    v.cam.dist = 1.0;
    v.fit_soon = true;
    v.dirty = false;
    assert!(settle(&mut v, &mut now) > 0, "det nye utsnittet ble aldri vist");
}

#[test]
fn diskene_maskinen_oppgir_har_hver_sin_plass_og_sitt_navn() {
    let d = |id: &str, kind: &str, model: &str, size: f64| json!({"id": id, "name": id, "kind": kind, "bus": "SATA", "model": model, "size": size});
    let sys = json!({"disks": {"disks": [d("sda", "HDD", "TESTDISK A1-000", 2e12), d("sdb", "SSD", "Prøve SSD 1TB", 1e12), d("sdc", "HDD", "TESTDISK B2-000", 4e12), d("sdd", "HDD", "", 1e12), d("sde", "SSD", "Prøve SSD 2TB", 2e12)]}});
    let cfg = Config::resolve(&Setup::default(), &Found { disks: count_disks(&sys), ..Default::default() });
    assert_eq!((cfg.nvme, cfg.ssd, cfg.hdd), (0, 2, 3));
    let l = disk_labels(&sys);
    assert_eq!(l[2].iter().map(|x| x.model.as_str()).collect::<Vec<_>>(), ["TESTDISK A1-000", "TESTDISK B2-000", ""]);
    assert!(l[1][0].size.contains("TB"));
    let hdd: Vec<Target> = cfg.targets().into_iter().filter(|t| t.comp == Comp::Hdd).collect();
    assert_eq!(hdd, [0, 1, 2].map(|i| Target::new(Comp::Hdd, i)));
    // Hver av dem har egne biter i modellen.
    let m = model::build(&cfg);
    for t in cfg.targets() {
        assert!(m.pieces.iter().any(|p| Target::new(p.comp, p.unit) == t) || matches!(t.comp, Comp::Hoses | Comp::Cables), "{t:?}");
    }
}

#[test]
fn diskene_staar_ikke_i_hverandre_naar_maskinen_er_samlet() {
    for cfg in setups() {
        let m = model::build(&cfg);
        let mut l: Vec<Layer> = (0..cfg.hdd).map(Layer::Hdd).collect();
        l.extend((0..cfg.ssd).map(Layer::Ssd));
        l.push(Layer::Psu);
        for e in [0.0, 1.0] {
            for (i, a) in l.iter().enumerate() {
                for b in &l[i + 1..] {
                    let (x, y) = (layer_bounds(&m, &cfg, *a, e).unwrap(), layer_bounds(&m, &cfg, *b, e).unwrap());
                    let gap = (x.0 - y.1).max(y.0 - x.1).max_element();
                    assert!(gap > -0.6, "{a:?} og {b:?} ved {e}: {gap} ({:?}, {} HDD, {} SSD)", cfg.form, cfg.hdd, cfg.ssd);
                }
            }
        }
    }
}

fn inner_of(cfg: &Config, t: Target) -> Inner {
    let k = inside::plan(t, cfg, &Labels::default());
    let m = inside::shape::build(&k, cfg);
    Inner::new(cfg, k, &m)
}

#[test]
fn det_aapnede_fyller_bildet_og_bare_smaadelene_kan_velges() {
    let cfg = Config::resolve(&Setup::default(), &Found { gpu: Some(String::new()), gpu_fans: Some(3), disks: Some([1, 1, 2]) });
    let m = model::build(&cfg);
    let s = Scene::new(&cfg, &m);
    for t in cfg.targets().into_iter().filter(|t| t.inside() == Some(*t)) {
        let k = inner_of(&cfg, t);
        for aspect in [0.8, 1.3, 2.4] {
            for e in [0.0, 1.0] {
                let mut v = View::new();
                v.aspect = aspect;
                v.motion = Level::Off;
                v.fit(whole(&s));
                let before = v.goal;
                v.open = Some(t);
                v.inner_goal = e;
                v.enter(&k);
                let w = World { s: &s, inner: Some(&k) };
                v.fit(w);
                let (f, targets) = v.frame(w, &[], (1000.0 * aspect) as i32, 1000, 1.0);
                let (mut lo, mut hi) = (glam::Vec2::INFINITY, glam::Vec2::NEG_INFINITY);
                for p in k.corners(k.pose(&s, 0.0, 1.0), e, |_| true) {
                    let q = f.view_proj.project_point3(p);
                    assert!(q.x.abs() < 1.0 && q.y.abs() < 1.0 && q.z.abs() <= 1.0, "{t:?} {e} {aspect}: {q}");
                    lo = lo.min(q.truncate());
                    hi = hi.max(q.truncate());
                }
                assert!((hi - lo).max_element() > 1.4, "{t:?} er for liten i bildet: {lo} {hi}");
                assert!(!targets.is_empty() && targets.iter().all(|x| x.sub.is_some() && x.outer() == t), "{t:?}: {targets:?}");
                // Lukket igjen er kameraet der det var.
                v.leave();
                assert_eq!((v.open, v.into), (None, 0.0));
                assert!((v.goal.yaw - before.yaw).abs() < 1e-3 && v.goal.pitch == before.pitch);
            }
        }
    }
}

#[test]
fn lokkene_viker_for_smaadelen_i_naerbilde() {
    let cfg = Config::default();
    let k = inner_of(&cfg, Comp::Psu.into());
    let mut v = View::new();
    v.open = Some(Comp::Psu.into());
    let lid = |v: &View, sub: Sub| k.plan.parts.iter().find(|p| p.sub == sub).map(|p| v.lid_goal(&k, p.lift as usize)).unwrap();
    assert_eq!((lid(&v, Sub::PsuCover), lid(&v, Sub::PsuFan)), (1.0, 1.0));
    v.focus = Some(Target::from(Comp::Psu).with(Sub::PsuBulk));
    assert_eq!((lid(&v, Sub::PsuCover), lid(&v, Sub::PsuFan), lid(&v, Sub::PsuBulk)), (0.0, 0.0, 1.0));
    v.focus = Some(Target::from(Comp::Psu).with(Sub::PsuFan));
    assert_eq!((lid(&v, Sub::PsuCover), lid(&v, Sub::PsuFan)), (0.0, 1.0));
}

#[test]
fn glideren_gjelder_det_som_er_aapnet() {
    let cfg = Config::default();
    let k = inner_of(&cfg, Comp::Hdd.into());
    let mut v = View::new();
    v.motion = Level::Off;
    v.set_explode(0.4, true);
    v.open = Some(Comp::Hdd.into());
    v.inner_goal = 1.0;
    v.enter(&k);
    v.set_explode(0.7, true);
    assert_eq!((v.explode, v.inner_e), (0.4, 0.7), "maskinen rundt står stille");
    v.leave();
    v.set_explode(0.2, true);
    assert_eq!(v.explode, 0.2);
}
