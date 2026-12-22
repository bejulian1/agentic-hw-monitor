//! Skjermbildene av PC-visning (`RIGG_PLAN=pc-ui`): modellen i 3D og 2D,
//! valgte deler, begge kretskortfargene, Tilpass, temaer og bredder, alle
//! diskene, og innsiden av hver komponent. `pc-inne` tar bare det siste.
//! `RIGG_PC_DEL=termisk` tar bare termisk visning og luftstrøm av dem.
//! Kjøres i en privat økt med den simulerte kilden.

use super::Step::{self, Eval, Go, Set, Shot, Size, Wait};
use super::base;
use crate::pages::pcvisning::{debug_custom, debug_open, debug_scene, debug_sub};
use crate::pc3d::Hide;
use serde_json::{Value, json};

/// Hvor lenge modellen får til å bygges på nytt (ms).
const BUILD: u64 = 5000;
const SETTLE: u64 = 900;
/// Til innsiden er bygget og kameraet er framme (ms).
const OPEN: u64 = 2600;

/// Et rent oppsett med faste deler, uavhengig av maskinen bildet tas på.
pub(super) fn pc(patch: Value) -> Step {
    let mut v = json!({
        "form": "atx", "ram": 4, "cooler": "aio-push-pull", "radiator": 360, "placement": "top", "gpu": "3",
        "psuName": "Corsair CS650M", "psuW": 650, "shroud": true, "disks": "manual", "nvme": 1, "ssd": 1, "hdd": 1,
        "color": "graphite", "light": "white", "pcb": "black", "view": "auto", "thermal": false, "airflow": false
    });
    if let (Some(a), Some(b)) = (v.as_object_mut(), patch.as_object()) {
        a.extend(b.clone());
    }
    Set(json!({ "pcView": v }))
}

/// Den lange detaljlista for GPU-en skal ikke skyve verktøylinja ut av bildet.
pub(super) fn height() -> Vec<Step> {
    use gtk::prelude::*;
    let mut v = vec![
        Eval(|_| crate::pc3d::debug_keep_3d()), Set(base()), Size(1440, 900),
        pc(json!({})), Go("pcvisning"), Wait(BUILD),
        Eval(|_| debug_scene("skraatt", 1.0, Hide::None, Some("gpu"), false)),
    ];
    for (width, height, font) in [(1440, 900, 100), (1280, 780, 100), (1440, 900, 116), (1440, 1000, 100)] {
        v.extend([
            Set(json!({"fontScale": font})), Size(width, height), Wait(SETTLE),
            Eval(|_| crate::pages::pcvisning::debug_tip()),
            Eval(|app| {
                let window = app.window().unwrap();
                let page = super::find_class(window.upcast_ref(), "pcvisning").unwrap();
                for name in ["pc-bar", "pc-actions"] {
                    let widget = super::find_class(&page, name).unwrap();
                    let rect = widget.compute_bounds(&page).unwrap();
                    let bottom = rect.y() + rect.height();
                    assert!(widget.is_mapped() && rect.y() >= 0.0 && bottom <= page.height() as f32,
                        "{name} utenfor PC-visningen: {bottom} / {}", page.height());
                }
            }),
            Shot(super::name(format!("pc-gpu-{width}-{height}-{font}"))),
        ]);
    }
    // Smal visning stabler detaljene under modellen og ruller hele siden.
    v.extend([
        Size(640, 900), Wait(SETTLE), Size(640, 900), Wait(SETTLE),
        Shot("pc-gpu-smal"), Step::Scroll(1.0), Wait(SETTLE), Shot("pc-gpu-smal-bunn"),
    ]);
    v
}

pub(super) fn plan() -> Vec<Step> {
    let theme = |t: &str| Set(json!({"theme": t, "palette": "grafitt"}));
    let mut v = vec![Eval(|_| crate::pc3d::debug_keep_3d()), Set(base()), theme("dark"), Size(1360, 860), pc(json!({})), Go("pcvisning"), Wait(BUILD)];
    let mut shot = |name: &'static str, f: fn(&std::rc::Rc<crate::state::App>)| {
        v.extend([Eval(f), Wait(SETTLE), Shot(name)]);
    };
    shot("pc-01-samlet", |_| debug_scene("skraatt", 0.0, Hide::None, None, false));
    shot("pc-02-apent-cpu", |_| debug_scene("skraatt", 0.0, Hide::Glass, Some("gpu"), false));
    shot("pc-03-halvveis", |_| debug_scene("skraatt", 0.5, Hide::None, None, false));
    shot("pc-04-eksplodert", |_| debug_scene("skraatt", 1.0, Hide::None, None, false));
    shot("pc-05-eksplodert-psu", |_| debug_scene("side", 1.0, Hide::None, Some("psu"), false));
    shot("pc-06-eksplodert-bakfra", |_| debug_scene("bakfra", 1.0, Hide::None, Some("radiator"), false));
    shot("pc-07-ovenfra", |_| debug_scene("ovenfra", 1.0, Hide::None, Some("ram"), false));
    shot("pc-08-forfra", |_| debug_scene("forfra", 0.0, Hide::None, Some("front"), false));
    shot("pc-09-ram-naer", |_| debug_scene("skraatt", 1.0, Hide::None, Some("ram"), true));
    shot("pc-10-cpu-naer", |_| debug_scene("skraatt", 1.0, Hide::None, Some("cpu"), true));
    shot("pc-11-gpu-naer", |_| debug_scene("skraatt", 1.0, Hide::None, Some("gpu"), true));
    shot("pc-12-psu-naer", |_| debug_scene("skraatt", 1.0, Hide::None, Some("psu"), true));
    shot("pc-13-hovedkort-svart", |_| debug_scene("side", 0.0, Hide::Rest, None, false));
    shot("pc-14-hovedkort-eksplodert", |_| debug_scene("skraatt", 1.0, Hide::Rest, None, false));
    shot("pc-15-batteri-naer", |_| debug_scene("side", 1.0, Hide::Rest, Some("battery"), true));
    v.extend([pc(json!({"pcb": "green"})), Wait(BUILD)]);
    let mut shot = |name: &'static str, f: fn(&std::rc::Rc<crate::state::App>)| {
        v.extend([Eval(f), Wait(SETTLE), Shot(name)]);
    };
    shot("pc-20-hovedkort-gronn", |_| debug_scene("side", 0.0, Hide::Rest, None, false));
    shot("pc-21-gronn-kobber-naer", |_| debug_scene("skraatt", 1.0, Hide::Rest, Some("power"), true));
    shot("pc-22-gronn-eksplodert", |_| debug_scene("skraatt", 1.0, Hide::None, None, false));
    v.extend([
        Eval(|_| debug_custom(true)),
        Wait(SETTLE),
        Shot("pc-23-tilpass"),
        pc(json!({"cooler": "air", "color": "white", "light": "accent", "radiator": 240, "gpu": "2"})),
        Eval(|_| {
            debug_custom(false);
            debug_scene("skraatt", 0.0, Hide::Glass, None, false);
        }),
        Wait(BUILD),
        Shot("pc-24-luft-hvit"),
        Eval(|_| debug_scene("skraatt", 1.0, Hide::None, Some("air"), false)),
        Wait(SETTLE),
        Shot("pc-25-luft-eksplodert"),
        pc(json!({"placement": "front", "color": "black"})),
        Wait(BUILD),
        Shot("pc-26-front-radiator"),
        pc(json!({"form": "itx", "ram": 2, "radiator": 240, "cooler": "aio-single"})),
        Wait(BUILD),
        Shot("pc-27-itx-eksplodert"),
        Eval(|_| debug_scene("skraatt", 0.0, Hide::Glass, None, false)),
        Wait(SETTLE),
        Shot("pc-28-itx"),
        pc(json!({"view": "2d"})),
        Eval(|_| debug_scene("skraatt", 0.0, Hide::None, None, false)),
        Wait(SETTLE),
        Shot("pc-30-2d"),
        Eval(|_| debug_scene("skraatt", 1.0, Hide::None, Some("psu"), false)),
        Wait(SETTLE),
        Shot("pc-31-2d-eksplodert"),
        Eval(|_| debug_scene("skraatt", 0.0, Hide::Rest, Some("chipset"), false)),
        pc(json!({"view": "2d", "pcb": "green"})),
        Wait(SETTLE),
        Shot("pc-32-2d-hovedkort"),
        // Lyst tema, brede og smale vinduer.
        theme("light"),
        pc(json!({})),
        Eval(|_| debug_scene("skraatt", 1.0, Hide::None, Some("push"), false)),
        Size(1920, 1080),
        Wait(BUILD),
        Shot("pc-40-lys-1920"),
        Size(1000, 760),
        Wait(SETTLE),
        Shot("pc-41-lys-1000"),
        Size(640, 900),
        Wait(SETTLE),
        Shot("pc-42-lys-640"),
        Step::Scroll(1.0),
        Wait(400),
        Shot("pc-43-lys-640-bunn"),
        Eval(|_| debug_custom(true)),
        Wait(SETTLE),
        Shot("pc-44-lys-640-tilpass"),
        Eval(|_| debug_custom(false)),
        Set(json!({"theme": "dark", "pcView": {"view": "2d"}})),
        Wait(SETTLE),
        Shot("pc-45-mork-640-2d"),
    ]);
    v.extend(inside());
    v
}

/// Prosessortiden til appen og bildene den har tegnet, siden forrige gang.
fn cpu(what: &'static str) {
    thread_local!(static LAST: std::cell::Cell<(f64, u64, Option<std::time::Instant>)> = const { std::cell::Cell::new((0.0, 0, None)) });
    // Felt 14 og 15 (utime og stime) i /proc/self/stat, i hundredeler.
    let ticks: f64 = std::fs::read_to_string("/proc/self/stat").ok().and_then(|s| Some(s.rsplit_once(')')?.1.split_whitespace().skip(11).take(2).filter_map(|v| v.parse::<f64>().ok()).sum())).unwrap_or(0.0);
    let (now, frames) = (std::time::Instant::now(), crate::pc3d::debug_drawn());
    let (t0, f0, at) = LAST.with(|l| l.replace((ticks, frames, Some(now))));
    if let Some(at) = at.filter(|_| !what.is_empty()) {
        let s = now.duration_since(at).as_secs_f64();
        let (ms, n) = ((ticks - t0) * 10.0, frames - f0);
        let per = if n > 0 { format!("{:.2} ms per bilde", ms / n as f64) } else { "ingen bilder".into() };
        eprintln!("MAAL {what:<34} {:>6.2} % CPU  {:>5.1} bilder/s  {per}", ms / 10.0 / s, n as f64 / s);
    }
}

/// `RIGG_PC_DEL=maal`: prosessorbruken på siden i ro og i bevegelse.
fn measure() -> Vec<Step> {
    let motion = |m: &str| Set(json!({"motion": m}));
    let mut v = vec![Eval(|_| crate::pc3d::debug_keep_3d()), Set(base()), Set(json!({"theme": "dark", "motion": "off"})), Size(1360, 860), pc(json!({"disks": "auto"})), Go("pcvisning"), Wait(BUILD)];
    type Do = fn(&std::rc::Rc<crate::state::App>);
    let run = |v: &mut Vec<Step>, end: Do| v.extend([Wait(3500), Eval(|_| cpu("")), Wait(15_000), Eval(end)]);
    v.push(Eval(|_| debug_scene("skraatt", 0.0, Hide::None, None, false)));
    run(&mut v, |_| cpu("3D, animasjon av"));
    v.push(motion("full"));
    run(&mut v, |_| cpu("3D, animasjon på"));
    v.push(Eval(|_| crate::pc3d::spin::debug_all()));
    run(&mut v, |_| cpu("3D, alle viftene går"));
    v.push(Set(json!({"pcView": {"thermal": true, "airflow": true}})));
    run(&mut v, |_| cpu("3D, termisk og luftstrøm"));
    v.push(Set(json!({"pcView": {"thermal": false, "airflow": false}})));
    // Kameraet går fram og tilbake hele tiden.
    v.push(Eval(|_| cpu("")));
    for _ in 0..8 {
        v.extend([Eval(|_| debug_scene("bakfra", 1.0, Hide::None, None, false)), Wait(900), Eval(|_| debug_scene("forfra", 0.0, Hide::None, None, false)), Wait(900)]);
    }
    v.extend([Eval(|_| cpu("3D, kamera og glider i bevegelse")), Eval(|_| debug_open("psu", 1.0)), Wait(OPEN)]);
    run(&mut v, |_| cpu("3D, åpnet PSU, animasjon på"));
    v.push(motion("off"));
    run(&mut v, |_| cpu("3D, åpnet PSU, animasjon av"));
    v.push(Eval(|_| debug_scene("skraatt", 0.0, Hide::None, None, false)));
    v.push(Set(json!({"motion": "full", "pcView": {"view": "2d"}})));
    run(&mut v, |_| cpu("2D, animasjon på"));
    v.push(Set(json!({"pcView": {"thermal": true, "airflow": true}})));
    run(&mut v, |_| cpu("2D, termisk og luftstrøm"));
    v.push(Set(json!({"pcView": {"thermal": false, "airflow": false}})));
    v.push(Eval(|_| cpu("")));
    for _ in 0..8 {
        v.extend([Eval(|_| debug_scene("skraatt", 1.0, Hide::None, None, false)), Wait(900), Eval(|_| debug_scene("skraatt", 0.0, Hide::None, None, false)), Wait(900)]);
    }
    v.push(Eval(|_| cpu("2D, glideren i bevegelse")));
    v.push(motion("off"));
    run(&mut v, |_| cpu("2D, animasjon av"));
    v.push(Go("system"));
    run(&mut v, |_| cpu("En annen side (til sammenligning)"));
    v
}

/// Termisk visning og luftstrøm, i 3D og 2D. Pilene står stille, så bildene
/// kan sammenlignes.
fn thermal() -> Vec<Step> {
    let on = |p: Value| {
        let mut v = json!({"disks": "auto", "thermal": true, "airflow": true});
        if let (Some(a), Some(b)) = (v.as_object_mut(), p.as_object()) {
            a.extend(b.clone());
        }
        pc(v)
    };
    let mut v = vec![Set(json!({"theme": "dark", "palette": "grafitt"})), Size(1360, 860), on(json!({})), Eval(|_| debug_scene("skraatt", 0.0, Hide::None, None, false)), Wait(BUILD), Shot("pc-a0-termisk-3d")];
    v.extend([Eval(|_| debug_scene("skraatt", 1.0, Hide::None, Some("gpu"), false)), Wait(OPEN), Shot("pc-a1-termisk-3d-eksplodert")]);
    v.extend([Eval(|_| debug_scene("skraatt", 0.0, Hide::None, None, false)), on(json!({"view": "2d"})), Wait(SETTLE), Shot("pc-a2-termisk-2d")]);
    v.extend([on(json!({"view": "2d", "cooler": "air"})), Eval(|_| debug_scene("skraatt", 1.0, Hide::None, None, false)), Wait(SETTLE), Shot("pc-a3-termisk-2d-luft")]);
    v.extend([on(json!({"placement": "front", "thermal": false})), Eval(|_| debug_scene("skraatt", 0.0, Hide::Glass, None, false)), Wait(BUILD), Shot("pc-a4-luftstrom-front")]);
    // Bakfestet erstatter bakviften. Det skal velge 120 mm selv om
    // profilen fortsatt husker 360 mm fra toppfestet.
    v.extend([
        on(json!({"placement": "rear"})), Wait(BUILD),
        Eval(|_| debug_custom(true)), Wait(SETTLE), Shot("pc-b2-tilpass-bak"),
        Eval(|_| debug_custom(false)), on(json!({"placement": "rear", "view": "2d"})),
        Wait(SETTLE), Shot("pc-b3-utblaas-bak-2d"),
        Eval(|_| debug_scene("side", 1.0, Hide::None, Some("radiator"), false)),
        Wait(SETTLE), Shot("pc-b4-utblaas-bak-2d-eksplodert"),
        Eval(|_| crate::pages::pcvisning::debug_legend()),
        Eval(|_| crate::pages::pcvisning::debug_tip()),
        Eval(|_| debug_scene("skraatt", 0.0, Hide::Glass, None, false)),
    ]);
    v.extend([on(json!({})), Eval(|_| debug_open("board", 1.0)), Wait(BUILD), Shot("pc-a5-termisk-hovedkort")]);
    v.extend([on(json!({"view": "2d"})), Eval(|_| debug_open("board", 1.0)), Wait(SETTLE), Shot("pc-a7-termisk-2d-hovedkort")]);
    // Skjermkortet har målt turtall. I 3D får resten anslått fart.
    v.extend([Set(json!({"motion": "full"})), pc(json!({"disks": "auto"})), Eval(|_| debug_scene("skraatt", 1.0, Hide::None, Some("gpu"), true)), Wait(BUILD), Shot("pc-a8-vifter-3d"), Wait(150), Shot("pc-a9-vifter-3d-litt-senere")]);
    v.extend([Eval(|_| debug_scene("skraatt", 0.0, Hide::None, Some("fans"), false)), Wait(OPEN), Shot("pc-b0-vifter-anslag")]);
    v.extend([
        pc(json!({"placement": "rear", "radiator": 120})), Wait(BUILD),
        Eval(|_| debug_scene("skraatt", 1.0, Hide::None, Some("radiator"), true)),
        Wait(OPEN), Shot("pc-b5-bakvifter"), Wait(240), Shot("pc-b6-bakvifter-litt-senere"),
    ]);
    v.extend([pc(json!({"disks": "auto", "view": "2d"})), Eval(|_| debug_open("gpu", 1.0)), Wait(OPEN), Eval(|_| debug_sub("gpu-fans", false)), Wait(SETTLE), Shot("pc-b1-vifter-2d-gpu")]);
    v.extend([Set(json!({"motion": "off"})), on(json!({}))]);
    v.extend([Eval(|_| debug_scene("skraatt", 0.0, Hide::None, None, false)), Set(json!({"theme": "light"})), Size(640, 900), Wait(BUILD), Shot("pc-a6-termisk-lys-640")]);
    v
}

/// Diskene og innsiden av komponentene, i 3D og 2D.
pub(super) fn inside() -> Vec<Step> {
    match std::env::var("RIGG_PC_DEL").as_deref() {
        Ok("maal") => return measure(),
        Ok("termisk") => {
            let mut v = vec![Eval(|_| crate::pc3d::debug_keep_3d()), Set(base()), Go("pcvisning")];
            v.extend(thermal());
            return v;
        }
        _ => {}
    }
    let theme = |t: &str| Set(json!({"theme": t, "palette": "grafitt"}));
    let mut v = vec![Eval(|_| crate::pc3d::debug_keep_3d()), Set(base()), theme("dark"), Size(1360, 860), pc(json!({"disks": "auto"})), Go("pcvisning"), Wait(BUILD)];
    type Do = fn(&std::rc::Rc<crate::state::App>);
    // Komponenten åpnes, smådelen velges, og bildet tas når kameraet er framme.
    let shot = |v: &mut Vec<Step>, name: &'static str, open: Do, then: Do| v.extend([Eval(open), Wait(OPEN), Eval(then), Wait(SETTLE), Shot(name)]);
    let none: Do = |_| {};

    shot(&mut v, "pc-50-alle-disker", |_| debug_scene("skraatt", 0.0, Hide::Glass, Some("hdd:1"), false), none);
    shot(&mut v, "pc-51-alle-disker-eksplodert", |_| debug_scene("skraatt", 1.0, Hide::None, Some("ssd"), false), none);
    shot(&mut v, "pc-52-disk-naer", |_| debug_scene("skraatt", 1.0, Hide::None, Some("hdd:1"), true), none);
    shot(&mut v, "pc-60-psu-innmat", |_| debug_open("psu", 1.0), none);
    shot(&mut v, "pc-61-psu-bulk", |_| debug_open("psu", 1.0), |_| debug_sub("psu-bulk", true));
    shot(&mut v, "pc-62-psu-halvveis", |_| debug_open("psu", 0.5), |_| debug_sub("psu-pfc", false));
    shot(&mut v, "pc-63-hovedkort-vrm", |_| debug_open("board", 1.0), |_| debug_sub("vrm-caps", false));
    shot(&mut v, "pc-64-hovedkort-vrm-naer", |_| debug_open("board", 1.0), |_| debug_sub("vrm-caps", true));
    shot(&mut v, "pc-65-hovedkort-brikkesett", |_| debug_open("board", 1.0), |_| debug_sub("pch-die", true));
    shot(&mut v, "pc-66-cpu", |_| debug_open("cpu", 1.0), |_| debug_sub("cpu-die", false));
    shot(&mut v, "pc-67-ram", |_| debug_open("ram", 1.0), |_| debug_sub("ram-dram", false));
    shot(&mut v, "pc-68-gpu", |_| debug_open("gpu", 1.0), |_| debug_sub("gpu-die", false));
    shot(&mut v, "pc-69-hdd", |_| debug_open("hdd", 1.0), |_| debug_sub("hdd-arm", false));
    shot(&mut v, "pc-70-hdd-hode", |_| debug_open("hdd:1", 1.0), |_| debug_sub("hdd-head", true));
    shot(&mut v, "pc-71-ssd", |_| debug_open("ssd", 1.0), |_| debug_sub("nand", false));
    shot(&mut v, "pc-72-nvme", |_| debug_open("nvme", 1.0), |_| debug_sub("flash-ctrl", false));
    shot(&mut v, "pc-73-pumpe", |_| debug_open("pump", 1.0), |_| debug_sub("pump-wheel", false));
    shot(&mut v, "pc-74-radiator", |_| debug_open("radiator", 1.0), |_| debug_sub("rad-fins", false));
    shot(&mut v, "pc-75-tilbake", |_| debug_scene("skraatt", 0.0, Hide::None, Some("psu"), false), none);
    // Luftkjøler og så mange disker som modellen har plass til.
    v.extend([pc(json!({"cooler": "air", "pcb": "green", "nvme": 4, "ssd": 6, "hdd": 6})), Wait(BUILD)]);
    shot(&mut v, "pc-76-luftkjoler", |_| debug_open("air", 1.0), |_| debug_sub("pipes", false));
    shot(&mut v, "pc-77-fullt-av-disker", |_| debug_scene("skraatt", 0.0, Hide::Glass, None, false), none);
    shot(&mut v, "pc-78-fullt-eksplodert", |_| debug_scene("skraatt", 1.0, Hide::None, Some("hdd:4"), false), none);
    shot(&mut v, "pc-79-hovedkort-gronn", |_| debug_open("board", 1.0), |_| debug_sub("m2-shield", false));
    // Det samme i 2D.
    v.extend([pc(json!({"disks": "auto", "view": "2d"})), Wait(SETTLE)]);
    shot(&mut v, "pc-80-2d-disker", |_| debug_scene("skraatt", 0.0, Hide::None, Some("hdd"), false), none);
    shot(&mut v, "pc-81-2d-disker-eksplodert", |_| debug_scene("skraatt", 1.0, Hide::None, Some("hdd:1"), false), none);
    shot(&mut v, "pc-82-2d-psu", |_| debug_open("psu", 1.0), |_| debug_sub("psu-trafo", false));
    shot(&mut v, "pc-83-2d-psu-lukket", |_| debug_open("psu", 0.0), none);
    shot(&mut v, "pc-84-2d-hovedkort", |_| debug_open("board", 1.0), |_| debug_sub("vrm-caps", false));
    shot(&mut v, "pc-85-2d-hdd", |_| debug_open("hdd", 1.0), |_| debug_sub("hdd-arm", false));
    shot(&mut v, "pc-86-2d-gpu", |_| debug_open("gpu", 1.0), |_| debug_sub("gpu-mem", false));
    shot(&mut v, "pc-87-2d-cpu", |_| debug_open("cpu", 1.0), |_| debug_sub("cpu-die", false));
    shot(&mut v, "pc-88-2d-ram", |_| debug_open("ram", 1.0), none);
    shot(&mut v, "pc-89-2d-ssd", |_| debug_open("ssd", 1.0), none);
    shot(&mut v, "pc-90-2d-nvme", |_| debug_open("nvme", 1.0), none);
    shot(&mut v, "pc-91-2d-pumpe", |_| debug_open("pump", 1.0), none);
    shot(&mut v, "pc-92-2d-radiator", |_| debug_open("radiator", 1.0), none);
    v.extend([pc(json!({"cooler": "air", "view": "2d", "nvme": 4, "ssd": 6, "hdd": 6})), Wait(SETTLE)]);
    shot(&mut v, "pc-93-2d-luftkjoler", |_| debug_open("air", 1.0), none);
    shot(&mut v, "pc-94-2d-fullt", |_| debug_scene("skraatt", 1.0, Hide::None, None, false), none);
    // Smalt vindu og lyst tema.
    v.extend([theme("light"), pc(json!({"disks": "auto"})), Size(640, 900), Wait(BUILD)]);
    shot(&mut v, "pc-95-lys-640-psu", |_| debug_open("psu", 1.0), |_| debug_sub("psu-dcdc", false));
    v.extend([Size(1000, 760), Wait(SETTLE), Shot("pc-96-lys-1000-psu")]);
    v.extend(thermal());
    v
}
