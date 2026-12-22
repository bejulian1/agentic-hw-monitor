//! Skjermbildene av PC-visning (`RIGG_PLAN=pc-ui`): modellen i 3D og 2D,
//! valgte deler, begge kretskortfargene, Tilpass, temaer og bredder.
//! Kjøres i en privat økt med den simulerte kilden.

use super::Step::{self, Eval, Go, Set, Shot, Size, Wait};
use super::base;
use crate::pages::pcvisning::{debug_custom, debug_scene};
use crate::pc3d::Hide;
use serde_json::{Value, json};

/// Hvor lenge modellen får til å bygges på nytt (ms).
const BUILD: u64 = 5000;
const SETTLE: u64 = 900;

/// Et rent oppsett med faste deler, uavhengig av maskinen bildet tas på.
fn pc(patch: Value) -> Step {
    let mut v = json!({
        "form": "atx", "ram": 4, "cooler": "aio-push-pull", "radiator": 360, "placement": "top", "gpu": "3",
        "psuName": "Corsair CS650M", "psuW": 650, "shroud": true, "disks": "manual", "nvme": 1, "ssd": 1, "hdd": 1,
        "color": "graphite", "light": "white", "pcb": "black", "view": "auto"
    });
    if let (Some(a), Some(b)) = (v.as_object_mut(), patch.as_object()) {
        a.extend(b.clone());
    }
    Set(json!({ "pcView": v }))
}

pub(super) fn plan() -> Vec<Step> {
    let theme = |t: &str| Set(json!({"theme": t, "palette": "grafitt"}));
    let mut v = vec![Set(base()), theme("dark"), Size(1360, 860), pc(json!({})), Go("pcvisning"), Wait(BUILD)];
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
    v
}
