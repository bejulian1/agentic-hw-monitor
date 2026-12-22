//! Skjermbilder av Kretskort (`RIGG_PLAN=kretskort`): 2D og 3D, sort og
//! grønn loddemaske, nærbilder, turene, viftemotoren og skjemaet. Viftefart
//! og lysfarge er merkede testdata; ingenting leses fra eller skrives til et
//! ekte kort.

use super::{Step, base};
use serde_json::json;

fn at(cmd: &'static str) -> Step {
    // `Eval` tar en vanlig funksjon, så kommandoen går gjennom en kø.
    COMMANDS.with(|c| c.borrow_mut().push_back(cmd));
    Step::Eval(|_| {
        if let Some(cmd) = COMMANDS.with(|c| c.borrow_mut().pop_front()) {
            crate::pages::kretskort::debug(cmd);
        }
    })
}

thread_local! {
    static COMMANDS: std::cell::RefCell<std::collections::VecDeque<&'static str>> = const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
}

pub fn plan() -> Vec<Step> {
    use Step::*;
    let mut v = vec![Set(base()), Size(1440, 900), Wait(500), Size(1440, 900), Go("kretskort"), Wait(2500), Shot("kk-2d-oversikt-lys")];
    v.extend([at("velg=Q4"), Wait(1200), Shot("kk-2d-mosfet-lys")]);
    v.extend([at("velg=C120"), Wait(1200), Shot("kk-2d-liten-kondensator")]);
    v.extend([at("tur=kjerne/7"), Wait(1200), Shot("kk-2d-tur-kjerne")]);
    v.extend([at("nett=VDDQ"), Wait(900), Shot("kk-2d-nett-vddq")]);
    v.extend([at("velg="), at("sok=spole"), Wait(700), Shot("kk-2d-sok"), at("sok=")]);
    v.extend([Set(json!({"theme": "dark"})), at("maske=gronn"), Wait(900), at("velg=U1"), Wait(1200), Shot("kk-2d-gronn-gpu-mork")]);
    v.extend([at("velg="), at("side=bak"), Wait(1200), Shot("kk-2d-bakside"), at("side=foran")]);
    v.extend([at("del=skjema"), Wait(600), Shot("kk-skjema-mork"), at("velg=L2"), Wait(700), Shot("kk-skjema-naer-mork")]);
    v.extend([Set(json!({"theme": "light"})), at("velg="), Wait(500), Shot("kk-skjema-lys"), at("tur=data/3"), Wait(700), Shot("kk-skjema-tur-lys"), at("velg=")]);
    v.extend([at("del=delt"), at("kort=motor"), Wait(1500), Shot("kk-2d-motor-rotor"), at("velg=LU1"), Wait(900), Shot("kk-2d-motor-vikling"), at("velg="), at("kort=kort")]);
    // 3D.
    v.extend([at("3d=ja"), Wait(4000), Shot("kk-3d-gronn-oversikt"), at("maske=svart"), Wait(700), Shot("kk-3d-sort-oversikt")]);
    v.extend([at("velg=Q4"), Wait(1200), Shot("kk-3d-mosfet"), at("velg=C9"), Wait(900), Shot("kk-3d-kondensator")]);
    v.extend([at("tur=kjerne/8"), Wait(1200), Shot("kk-3d-tur-kjerne"), at("tur=minne/6"), Wait(900), Shot("kk-3d-tur-minne")]);
    v.extend([at("velg="), at("del=kort"), at("maske=gronn"), Wait(700), at("velg=U3"), Wait(900), Shot("kk-3d-gronn-naer"), at("velg=M3"), Wait(700), Shot("kk-3d-gronn-minne")]);
    v.extend([at("velg="), at("side=bak"), Wait(900), Shot("kk-3d-bakside"), at("side=foran")]);
    v.extend([at("kort=motor"), Wait(3000), Shot("kk-3d-motor-skilt"), at("rotor=av"), Wait(900), at("velg=LV1"), Wait(900), Shot("kk-3d-motor-stator")]);
    v.extend([at("velg="), at("tur=vifte/4"), Wait(1200), Shot("kk-3d-tur-vifte"), at("velg="), at("kort=kort"), Wait(2500)]);
    // Størrelser og skrift.
    v.extend([at("3d=nei"), at("del=delt"), at("velg=L3"), Size(1920, 1080), Wait(900), Shot("kk-1920-lys")]);
    v.extend([Size(1280, 760), Wait(900), Shot("kk-1280-lys"), Size(1024, 700), Wait(900), Shot("kk-1024-lys")]);
    v.extend([Size(640, 900), Wait(600), Size(640, 900), Wait(900), Shot("kk-640-lys"), Set(json!({"theme": "dark", "fontScale": 116})), Wait(700), Shot("kk-640-mork-116")]);
    v.extend([Set(json!({"theme": "dark", "fontScale": 116, "highContrast": true})), Size(1440, 900), Wait(900), Shot("kk-1440-hoykontrast-116")]);
    v
}

/// Viftefarten på RGB-lys (`RIGG_PLAN=vifter`) med merkede testdata: ulik
/// fart, stillstand med prosent, bare prosent og ingen data, i 2D og 3D.
/// `tell` skriver vinklene, så farten kan regnes ut. Til slutt telles
/// tegningene i ro på Kretskort.
pub fn fans_plan() -> Vec<Step> {
    use Step::*;
    let mut v = vec![Set(base()), Set(json!({"motion": "full"})), Size(1440, 960), Wait(500), Size(1440, 960), Go("kretskort"), Wait(2500), Go("lys"), Wait(1500)];
    for three in [false, true] {
        let mode: fn(&std::rc::Rc<crate::state::App>) = if three { |_| crate::pages::lys::debug_mode("3d") } else { |_| crate::pages::lys::debug_mode("2d") };
        v.extend([Eval(mode), at("vifter=1800,900"), Wait(if three { 5000 } else { 3500 })]);
        let shot = |a: &'static str, b: &'static str| Shot(if three { b } else { a });
        v.extend([at("tell=1800/900 før"), Wait(1000), at("tell=1800/900 etter"), shot("vifter-2d-1800-900", "vifter-3d-1800-900")]);
        v.extend([at("vifter=0,0"), Wait(5000), at("tell=0/0 før"), Wait(1000), at("tell=0/0 etter"), shot("vifter-2d-0", "vifter-3d-0")]);
        v.extend([at("vifter=p40,p40"), Wait(3500), at("tell=40 %/40 % før"), Wait(1000), at("tell=40 %/40 % etter"), shot("vifter-2d-prosent", "vifter-3d-prosent")]);
        v.extend([at("vifter=ingen"), Wait(5000), at("tell=ingen data før"), Wait(1000), at("tell=ingen data etter"), shot("vifter-2d-ingen-data", "vifter-3d-ingen-data")]);
    }
    v.extend([at("vifter=1800,900"), Set(json!({"motion": "reduced"})), Wait(1000), at("tell=redusert før"), Wait(1000), at("tell=redusert etter"), Set(json!({"motion": "full"})), Wait(500)]);
    v.extend([Go("kretskort"), at("velg=Q4"), Wait(3000), at("tell=ro 2D før"), Wait(3000), at("tell=ro 2D etter")]);
    v.extend([at("3d=ja"), Wait(5000), at("velg=L4"), Wait(3000), at("tell=ro 3D før"), Wait(3000), at("tell=ro 3D etter")]);
    v.extend([at("tur=kjerne/6"), Wait(4000), at("tell=tur i ro før"), Wait(3000), at("tell=tur i ro etter")]);
    v.extend([at("velg="), at("kort=motor"), Wait(4000), at("tell=motor før"), Wait(3000), at("tell=motor etter"), at("vifter=av")]);
    v
}
