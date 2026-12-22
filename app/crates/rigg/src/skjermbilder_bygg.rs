//! Skjermbildene av byggeveiledningen i PC-visning (`RIGG_PLAN=pc-bygg`):
//! trinnene med ulike oppsett, demontering, og én del alene fra alle sider.
//! Kjøres i en privat økt med den simulerte kilden.

use super::Step::{self, Click, Eval, Go, Set, Shot, Size, Wait};
use super::base;
use super::pc::pc;
use crate::pages::pcvisning::guide::{debug_guide, debug_solo};
use crate::pages::pcvisning::{debug_open, debug_scene, debug_sub};
use crate::pc3d::Hide;
use serde_json::json;

const BUILD: u64 = 5000;
/// Til kameraet er framme (ms).
const SETTLE: u64 = 1300;
const OPEN: u64 = 2600;

type Do = fn(&std::rc::Rc<crate::state::App>);

/// Tilstandene layoutrevisjonen også går gjennom: et trinn med mange deler, og
/// en del alene midt i veiledningen.
pub(super) const STATES: [(&str, Do); 2] = [
    ("pcvisning-bygg", |_| debug_guide(Some("radiator"), false, Some(0.0))),
    ("pcvisning-alene", |_| {
        debug_guide(Some("gpu"), false, Some(1.0));
        debug_solo(true, Some("bak"), (25.0, 20.0));
    }),
];

pub(super) fn close(_: &std::rc::Rc<crate::state::App>) {
    debug_guide(None, false, None);
}

pub(super) fn plan() -> Vec<Step> {
    let theme = |t: &str| Set(json!({"theme": t, "palette": "grafitt"}));
    let mut v = vec![Eval(|_| crate::pc3d::debug_keep_3d()), Set(base()), theme("dark"), Size(1360, 860), pc(json!({"nvme": 2, "ssd": 2, "hdd": 3})), Go("pcvisning"), Wait(BUILD)];
    let shot = |v: &mut Vec<Step>, name: &'static str, f: Do| v.extend([Eval(f), Wait(SETTLE), Shot(name)]);
    let steps: [(&'static str, Do); 20] = [
        ("bygg-01-hovedkort", |_| debug_guide(Some("board"), false, None)),
        ("bygg-02-cpu", |_| debug_guide(Some("cpu"), false, Some(0.0))),
        ("bygg-03-nvme", |_| debug_guide(Some("nvme"), false, Some(0.0))),
        ("bygg-04-deksler", |_| debug_guide(Some("covers"), false, Some(0.2))),
        ("bygg-05-ram-halvveis", |_| debug_guide(Some("ram"), false, Some(0.45))),
        ("bygg-06-kabinett", |_| debug_guide(Some("case"), false, Some(1.0))),
        ("bygg-07-hovedkort-inn", |_| debug_guide(Some("mount"), false, Some(0.2))),
        ("bygg-08-psu", |_| debug_guide(Some("psu"), false, Some(0.0))),
        ("bygg-09-hdd", |_| debug_guide(Some("hdd"), false, Some(0.4))),
        ("bygg-10-ssd", |_| debug_guide(Some("ssd"), false, Some(0.0))),
        ("bygg-11-vifter", |_| debug_guide(Some("fans"), false, Some(0.1))),
        ("bygg-12-radiator", |_| debug_guide(Some("radiator"), false, Some(0.0))),
        ("bygg-13-pumpe", |_| debug_guide(Some("pump"), false, Some(0.1))),
        ("bygg-14-gpu", |_| debug_guide(Some("gpu"), false, Some(0.0))),
        ("bygg-15-gpu-montert", |_| debug_guide(Some("gpu"), false, Some(1.0))),
        ("bygg-16-kabler", |_| debug_guide(Some("cables"), false, Some(0.0))),
        ("bygg-17-deksel", |_| debug_guide(Some("shroud"), false, Some(0.0))),
        ("bygg-18-bakplate", |_| debug_guide(Some("back"), false, Some(0.0))),
        ("bygg-19-paneler", |_| debug_guide(Some("panels"), false, Some(0.0))),
        ("bygg-20-glass", |_| debug_guide(Some("glass"), false, Some(0.0))),
    ];
    for (name, f) in steps {
        shot(&mut v, name, f);
    }
    shot(&mut v, "bygg-21-demonter-glass", |_| debug_guide(Some("glass"), true, Some(0.0)));
    shot(&mut v, "bygg-22-demonter-pumpe", |_| debug_guide(Some("pump"), true, Some(0.0)));
    // Skjermkortet alene fra trinnet sitt, fra alle sider.
    shot(&mut v, "alene-01-gpu", |_| {
        debug_guide(Some("gpu"), false, Some(1.0));
        debug_solo(true, None, (0.0, 0.0));
    });
    shot(&mut v, "alene-02-gpu-bak", |_| debug_solo(true, Some("bak"), (20.0, 10.0)));
    shot(&mut v, "alene-03-gpu-under", |_| debug_solo(true, Some("under"), (25.0, 20.0)));
    shot(&mut v, "alene-04-gpu-over", |_| debug_solo(true, Some("over"), (0.0, 0.0)));
    shot(&mut v, "alene-05-gpu-venstre", |_| debug_solo(true, Some("venstre"), (-20.0, 15.0)));
    shot(&mut v, "alene-06-tilbake", |_| debug_solo(false, None, (0.0, 0.0)));
    shot(&mut v, "alene-07-hovedkort-bak", |_| {
        debug_guide(Some("board"), false, None);
        debug_solo(true, Some("bak"), (20.0, 10.0));
    });
    shot(&mut v, "alene-08-hovedkort", |_| debug_solo(true, Some("foran"), (30.0, 25.0)));
    v.push(Eval(|_| debug_guide(None, false, None)));
    // Smådeler inni en komponent.
    for (name, open, sub, turn) in [
        ("alene-10-hdd-arm", (|_| debug_open("hdd", 1.0)) as Do, (|_| debug_sub("hdd-arm", false)) as Do, (|_| debug_solo(true, None, (0.0, 0.0))) as Do),
        ("alene-11-hdd-arm-under", |_| {}, |_| {}, |_| debug_solo(true, Some("under"), (30.0, 25.0))),
        ("alene-12-psu-trafo", |_| debug_open("psu", 1.0), |_| debug_sub("psu-trafo", false), |_| debug_solo(true, None, (0.0, 0.0))),
        ("alene-13-psu-trafo-under", |_| {}, |_| {}, |_| debug_solo(true, Some("under"), (30.0, 25.0))),
        ("alene-14-vrm-kondensator", |_| debug_open("board", 1.0), |_| debug_sub("vrm-caps", false), |_| debug_solo(true, None, (0.0, 0.0))),
        ("alene-15-gpu-brikke-under", |_| debug_open("gpu", 1.0), |_| debug_sub("gpu-die", false), |_| debug_solo(true, Some("under"), (30.0, 30.0))),
        ("alene-16-cpu-lokk-under", |_| debug_open("cpu", 1.0), |_| debug_sub("cpu-ihs", false), |_| debug_solo(true, Some("under"), (30.0, 30.0))),
    ] {
        v.extend([Eval(open), Wait(OPEN), Eval(sub), Wait(300), Eval(turn), Wait(SETTLE), Shot(name)]);
    }
    shot(&mut v, "alene-17-innsiden-igjen", |_| debug_solo(false, None, (0.0, 0.0)));
    shot(&mut v, "alene-20-slanger", |_| {
        debug_scene("skraatt", 0.0, Hide::Glass, Some("hoses"), false);
        debug_solo(true, None, (0.0, 0.0));
    });
    shot(&mut v, "alene-21-vifter", |_| {
        debug_solo(false, None, (0.0, 0.0));
        debug_scene("skraatt", 0.0, Hide::Glass, Some("fans"), false);
        debug_solo(true, None, (40.0, 0.0));
    });
    v.push(Eval(|_| debug_solo(false, None, (0.0, 0.0))));
    // Luftkjøler, Mini-ITX uten skjermkort og disker, og radiatoren foran.
    v.extend([pc(json!({"cooler": "air", "gpu": "2", "nvme": 4, "ssd": 6, "hdd": 6, "color": "white"})), Wait(BUILD)]);
    shot(&mut v, "bygg-30-luft", |_| debug_guide(Some("air"), false, Some(0.0)));
    shot(&mut v, "bygg-31-mange-hdd", |_| debug_guide(Some("hdd"), false, Some(0.5)));
    v.extend([pc(json!({"form": "itx", "ram": 2, "radiator": 240, "placement": "front", "gpu": "none", "nvme": 0, "ssd": 0, "hdd": 0, "shroud": false})), Wait(BUILD)]);
    shot(&mut v, "bygg-32-itx-front", |_| debug_guide(Some("radiator"), false, Some(0.0)));
    shot(&mut v, "bygg-33-itx-ram", |_| debug_guide(Some("ram"), false, Some(0.0)));
    // Det samme i 2D.
    v.extend([Eval(|_| debug_guide(None, false, None)), pc(json!({"view": "2d", "nvme": 2, "ssd": 2, "hdd": 3})), Wait(SETTLE)]);
    for (name, f) in [
        ("bygg-40-2d-cpu", (|_| debug_guide(Some("cpu"), false, Some(0.0))) as Do),
        ("bygg-41-2d-ram", |_| debug_guide(Some("ram"), false, Some(0.5))),
        ("bygg-42-2d-hovedkort-inn", |_| debug_guide(Some("mount"), false, Some(0.0))),
        ("bygg-43-2d-psu", |_| debug_guide(Some("psu"), false, Some(0.0))),
        ("bygg-44-2d-radiator", |_| debug_guide(Some("radiator"), false, Some(0.0))),
        ("bygg-45-2d-pumpe", |_| debug_guide(Some("pump"), false, Some(0.0))),
        ("bygg-46-2d-gpu", |_| debug_guide(Some("gpu"), false, Some(1.0))),
        ("bygg-47-2d-bakplate", |_| debug_guide(Some("back"), false, Some(0.0))),
        ("bygg-48-2d-glass", |_| debug_guide(Some("glass"), false, Some(1.0))),
        ("bygg-49-2d-gpu-alene", |_| {
            debug_guide(Some("gpu"), false, Some(1.0));
            debug_solo(true, None, (0.0, 0.0));
        }),
    ] {
        shot(&mut v, name, f);
    }
    v.extend([Eval(|_| debug_guide(None, false, None)), Eval(|_| debug_open("psu", 1.0)), Wait(SETTLE), Eval(|_| debug_sub("psu-trafo", false)), Eval(|_| debug_solo(true, None, (0.0, 0.0))), Wait(SETTLE), Shot("alene-50-2d-trafo")]);
    // Lyst tema og smale vinduer, og uten bevegelse.
    v.extend([theme("light"), pc(json!({"nvme": 2, "ssd": 2, "hdd": 3})), Size(1000, 760), Wait(BUILD)]);
    shot(&mut v, "bygg-60-lys-1000", |_| debug_guide(Some("ram"), false, Some(0.0)));
    v.extend([Size(640, 900), Wait(SETTLE), Shot("bygg-61-lys-640"), Step::Scroll(1.0), Wait(400), Shot("bygg-62-lys-640-bunn"), Step::Scroll(0.0)]);
    shot(&mut v, "alene-63-lys-640", |_| debug_solo(true, Some("bak"), (30.0, 20.0)));
    v.extend([Eval(|_| debug_solo(false, None, (0.0, 0.0))), Size(1920, 1080), Set(json!({"theme": "dark", "motion": "off"})), Wait(SETTLE)]);
    shot(&mut v, "bygg-64-uten-bevegelse-1920", |_| debug_guide(Some("gpu"), false, None));
    shot(&mut v, "bygg-65-fri-visning-igjen", |_| debug_guide(None, false, None));
    // Med bevegelse: midt i trinnet, og når delen er på plass. Knappene
    // trykkes som av en bruker.
    v.extend([Set(json!({"motion": "full"})), Size(1360, 860), Wait(SETTLE), Click("Bygg PC-en"), Wait(1000), Click("Neste"), Wait(1050), Shot("bygg-70-bevegelse-cpu"), Wait(1800), Shot("bygg-71-cpu-paa-plass")]);
    v.extend([Click("Se delen alene · 360°"), Wait(1500), Shot("bygg-72-cpu-alene"), Click("Under"), Wait(1500), Shot("bygg-73-cpu-under"), Click("Tilbake til trinnet"), Wait(1500), Shot("bygg-74-tilbake-til-trinnet")]);
    v.extend([Click("Ta fra hverandre"), Wait(2600), Shot("bygg-75-cpu-tatt-av"), Click("Bygg PC-en"), Wait(2000), Shot("bygg-76-lukket")]);
    v
}
