//! Bildene til README (`RIGG_PLAN=readme`). Kjøres med engelsk brukerflate
//! (`RIGG_BILDER_SPRAK=en scripts/bilder.sh --plan readme`) mot `sim:spill`,
//! så GPU, disker og nett er simulerte. `RIGG_README_DEL=oppgaver` tar
//! Oppgaver, og `RIGG_README_DEL=pc` tar PC-visning og Skjema. Alle delene
//! leser en falsk `--root` med simulert prosessor, hovedkort, prosesser og
//! brukere (`scripts/readme-prosesser.py`), aldri maskinens egne data.
//! `RIGG_README_DEL=kretskort` tar grafikkortet, skjemaet og viftemotoren.
//! Hovedplanen tar Oversikt i begge temaer, Wattmåler, Vifter, Klokker og
//! effekt, hurtigsøket, RGB-lys, Nettverk, Grafikkort og Sensorer.
use super::Step;
use crate::state::App;
use crate::widgets::locked;
use gtk::prelude::*;
use std::rc::Rc;

const W: i32 = 1440;
const H: i32 = 1000;
/// Oversikt, hurtigsøket og Klokker og effekt slutter rett under et panel her.
const LOW: i32 = 868;

fn no_draft(app: &Rc<App>) {
    locked::update(app, "utkast", |s| s.utkast = None);
}

/// Et utkast med tre endringer, slik gliderne lager det.
fn draft_clocks(app: &Rc<App>) {
    let b = crate::pages::kontroller::read(app).values();
    locked::edit_draft(app, b, |d| {
        d.power_limit_w = 260.0;
        d.core_offset_mhz = 75.0;
        d.mem_offset_mhz = 500.0;
    });
}

/// Viftekurve-utkast med den balanserte forhåndsinnstillingen.
fn draft_fans(app: &Rc<App>) {
    locked::set_fan_advanced(app, true);
    locked::edit_draft(app, crate::pages::viftekurve::card_values(app), |d| {
        d.fan_mode = rigg_core::txn::FanMode::Curve;
        crate::pages::viftekurve::PRESETS[1].apply(d);
    });
}

fn widget(app: &App, class: &str) -> Option<gtk::Widget> {
    super::find_class(app.window()?.upcast_ref(), class)
}

fn rows(app: &App) -> Vec<gtk::ListBoxRow> {
    let mut out = Vec::new();
    let Some(list) = widget(app, "task-rows") else { return out };
    let mut child = list.first_child();
    while let Some(c) = child {
        if let Some(r) = c.downcast_ref::<gtk::ListBoxRow>().filter(|r| r.is_visible()) {
            out.push(r.clone());
        }
        child = c.next_sibling();
    }
    out
}

/// Gruppen med navnet `name` (radnavnet inneholder ikke prosessnavnet, så
/// gruppen finnes på teksten i raden).
fn group_named(app: &App, name: &str) -> Option<gtk::ListBoxRow> {
    rows(app).into_iter().find(|r| r.has_css_class("task-group") && label_texts(r.upcast_ref()).iter().any(|t| t == name || t.starts_with(&format!("{name} ("))))
}

fn label_texts(w: &gtk::Widget) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(l) = w.downcast_ref::<gtk::Label>() {
        out.push(l.text().to_string());
    }
    let mut c = w.first_child();
    while let Some(x) = c {
        out.extend(label_texts(&x));
        c = x.next_sibling();
    }
    out
}

thread_local! {
    static GROUP: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

fn open_group(app: &Rc<App>) {
    let Some(group) = group_named(app, "rustc") else {
        eprintln!("RIGG_SKJERMBILDE fant ikke gruppen rustc");
        return;
    };
    GROUP.with(|g| *g.borrow_mut() = group.widget_name().to_string());
    if let Some(b) = group.child().and_then(|c| c.first_child()).and_then(|c| c.downcast::<gtk::Button>().ok()) {
        b.emit_clicked();
    }
}

/// Velger den andre prosessen i den utfoldede gruppen, så detaljfeltet viser én prosess.
fn select_member(app: &Rc<App>) {
    let name = GROUP.with(|g| g.borrow().clone());
    let all = rows(app);
    let Some(index) = all.iter().find(|r| r.widget_name() == name).map(|r| r.index()) else { return };
    let Some(member) = all.iter().find(|r| r.index() == index + 2) else { return };
    if let Some(list) = widget(app, "task-rows").and_then(|w| w.downcast::<gtk::ListBox>().ok()) {
        list.select_row(Some(member));
    }
}

/// Millisekunder til sim:spill er `at` sekunder inne i en spillperiode. Lasten
/// følger veggklokka (150 s: 90 s spill, 60 s meny), så ventetiden regnes ut
/// når planen starter. Oversikt tas mot slutten av perioden, så minuttgrafene
/// viser spill hele veien.
fn wait_for_game_ms(at: f64) -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let k = now.rem_euclid(150.0);
    ((at - k).rem_euclid(150.0) * 1000.0) as u64
}

/// Åpner hurtigsøket og skriver et søk som treffer både sensorer og sider.
fn search(app: &Rc<App>) {
    app.shell().toggle_palette();
    if let Some(entry) = widget(app, "palette-find").and_then(|b| b.last_child()).and_downcast::<gtk::Entry>() {
        entry.set_text("temp");
    }
}

pub(super) fn plan() -> Vec<Step> {
    use Step::*;
    if std::env::var("RIGG_README_DEL").as_deref() == Ok("kretskort") {
        use crate::pages::kretskort::debug;
        let mut v = vec![Set(super::base()), Size(W, H), Wait(700), Size(W, H), Go("kretskort"), Wait(2500)];
        for (theme, tag) in [("light", ""), ("dark", "-dark")] {
            v.extend([
                Set(serde_json::json!({"theme": theme})),
                Eval(|_| { debug("3d=nei"); debug("velg=C120"); }),
                Wait(1300), Shot(super::name(format!("capacitor{tag}"))),
                Eval(|_| { debug("maske=gronn"); debug("3d=ja"); }),
                Wait(4500), Eval(|_| debug("velg=Q4")),
                Wait(1500), Shot(super::name(format!("circuit-board{tag}"))),
                Eval(|_| debug("tur=kjerne/8")),
                Wait(1500), Shot(super::name(format!("power-path{tag}"))),
                Eval(|_| { debug("velg="); debug("del=kort"); debug("velg=M3"); }),
                Wait(1500), Shot(super::name(format!("gpu-memory{tag}"))),
                Eval(|_| { debug("velg="); debug("kort=motor"); }),
                Wait(3500), Eval(|_| { debug("rotor=av"); debug("velg=LV1"); }),
                Wait(1500), Shot(super::name(format!("fan-motor{tag}"))),
                Eval(|_| { debug("velg="); debug("kort=kort"); debug("del=delt"); debug("maske=svart"); }),
                Wait(1200),
            ]);
        }
        return v;
    }
    if std::env::var("RIGG_README_DEL").as_deref() == Ok("pc") {
        return pc_and_schematic();
    }
    if std::env::var("RIGG_README_DEL").as_deref() == Ok("oppgaver") {
        return vec![
            Size(W, H),
            Set(super::base()),
            Wait(600),
            Size(W, H),
            Go("oppgaver"),
            Wait(9000),
            Eval(open_group),
            Wait(1500),
            Eval(select_member),
            Wait(3000),
            Shot("tasks"),
            Set(serde_json::json!({"theme": "dark"})),
            Wait(1200),
            Shot("tasks-dark"),
        ];
    }
    let mut v = vec![Size(W, H), Set(super::base()), Eval(no_draft), Wait(600), Size(W, H)];
    // `RIGG_README_DEL=lys-nett`: bare RGB lys og Nettverk (trenger ikke spill-last).
    if std::env::var("RIGG_README_DEL").as_deref() != Ok("lys-nett") {
        v.extend(game());
    }
    v.extend(light_and_network());
    v
}

fn game() -> Vec<Step> {
    use Step::*;
    vec![
        Size(W, LOW),
        Go("oversikt"),
        Wait(3000 + wait_for_game_ms(74.0)),
        Shot("overview"),
        Set(serde_json::json!({"theme": "dark"})),
        Wait(1200),
        Shot("overview-dark"),
        Set(serde_json::json!({"theme": "light"})),
        Wait(600),
        Size(W, H),
        // Wattmåler med fem minutter spill/meny-veksling i grafen (målt
        // effekt og det stiplede vegganslaget), så siden med komponenttabellen.
        Set(serde_json::json!({"windows": {"wattmaler": 300}})),
        Go("wattmaler"),
        Wait(3000),
        Shot("power-meter"),
        Scroll(1.0),
        Wait(600),
        Shot("power-meter-table"),
        Scroll(0.0),
        Go("viftekurve"),
        Wait(1500),
        Eval(draft_fans),
        Wait(2000),
        Shot("fans"),
        Scroll(0.4),
        Wait(600),
        Shot("fans-curve"),
        Eval(no_draft),
        Size(W, LOW),
        Go("kontroller"),
        Wait(1500),
        Eval(draft_clocks),
        Wait(1500),
        Shot("clocks-power"),
        Eval(no_draft),
        Go("oversikt"),
        Wait(1200),
        Eval(search),
        Wait(1200),
        Shot("quick-search"),
        Eval(|a| a.shell().toggle_palette()),
        Size(W, H),
    ]
}

fn light_and_network() -> Vec<Step> {
    use Step::*;
    vec![
        Go("lys"),
        Wait(1500),
        Eval(|_| crate::pages::lys::debug_mode("2d")),
        Eval(|_| crate::pages::lys_kort::debug_fixture("pending_effects")),
        Wait(800),
        Shot("rgb-lighting"),
        Eval(|_| crate::pages::lys::debug_mode("3d")),
        Wait(4000),
        Shot("rgb-lighting-3d"),
        Eval(|_| crate::pages::lys::debug_mode("2d")),
        Eval(|_| crate::pages::lys_kort::debug_fixture("stored")),
        Wait(800),
        Shot("rgb-lighting-stored"),
        Go("nettverk"),
        Wait(4000),
        Scroll(0.0),
        Wait(400),
        Shot("network"),
        Go("grafikkort"),
        Wait(1500),
        Shot("graphics-card"),
        Go("sensorer"),
        Wait(1500),
        Shot("sensors"),
    ]
}

/// PC-visning (hele maskinen, innsiden, byggetrinn og en del alene) og
/// Skjema (nå, og historikken ved en topp), i begge temaer. Kjøres med
/// syntetisk 48-timers historikk og den simulerte maskinen.
fn pc_and_schematic() -> Vec<Step> {
    use super::skjema::{canvas, peak, press, select};
    use crate::pages::pcvisning::guide::{debug_guide, debug_solo};
    use crate::pages::pcvisning::{debug_open, debug_scene, debug_sub};
    use crate::pc3d::Hide;
    use crate::schematic::topology::{BlockId, Hit};
    use Step::*;
    /// Til modellen er bygget, og til kameraet er framme inne i en del (ms).
    const BUILD: u64 = 5000;
    const OPEN: u64 = 2600;
    let setup = serde_json::json!({
        "form": "atx", "ram": 4, "cooler": "aio-push-pull", "radiator": 360, "placement": "top", "gpu": "3",
        "psuName": "Modular ATX", "psuW": 650, "shroud": true, "disks": "auto",
        "color": "graphite", "light": "white", "pcb": "black", "view": "auto"
    });
    let mut v = vec![Eval(|_| crate::pc3d::debug_keep_3d()), Set(super::base()), Set(serde_json::json!({"pcView": setup, "motion": "full"})), Size(W, H), Wait(600 + wait_for_game_ms(4.0)), Size(W, H)];
    for (theme, tag) in [("dark", "-dark"), ("light", "")] {
        v.extend([
            Set(serde_json::json!({"theme": theme})),
            Go("pcvisning"),
            Wait(BUILD),
            Eval(|_| debug_scene("skraatt", 0.0, Hide::Glass, None, false)),
            Wait(900),
            Shot(super::name(format!("pc-view-assembled{tag}"))),
            Eval(|_| debug_scene("skraatt", 1.0, Hide::None, Some("gpu"), false)),
            Wait(900),
            Shot(super::name(format!("pc-view{tag}"))),
            Eval(|_| debug_open("gpu", 1.0)),
            Wait(OPEN),
            Eval(|_| debug_sub("gpu-die", false)),
            Wait(900),
            Shot(super::name(format!("gpu-inside{tag}"))),
            Eval(|_| debug_scene("skraatt", 0.0, Hide::None, None, false)),
            Wait(OPEN),
            Eval(|_| debug_guide(Some("gpu"), false, Some(0.0))),
            Wait(1600),
            Shot(super::name(format!("pc-build{tag}"))),
            Eval(|_| debug_solo(true, Some("under"), (25.0, 20.0))),
            Wait(1600),
            Shot(super::name(format!("gpu-solo{tag}"))),
            Eval(|_| debug_solo(false, None, (0.0, 0.0))),
            Eval(|_| debug_guide(None, false, None)),
            Set(serde_json::json!({"pcView": {"radiator": 120, "placement": "rear", "thermal": true, "airflow": true}})),
            Wait(BUILD),
            Eval(|_| debug_scene("skraatt", 0.0, Hide::Glass, None, false)),
            Wait(1600),
            Shot(super::name(format!("pc-thermal{tag}"))),
            Set(serde_json::json!({"pcView": {"thermal": false, "airflow": false}})),
            Eval(|_| debug_guide(Some("radiator"), false, Some(0.0))),
            Wait(1600),
            Shot(super::name(format!("pc-rear{tag}"))),
            Eval(|_| debug_guide(None, false, None)),
            Set(serde_json::json!({"pcView": {"radiator": 360, "placement": "top"}})),
            Go("skjema"),
            Wait(4000),
            Shot(super::name(format!("schematic-live{tag}"))),
            Eval(|a| press(a, "History")),
            Wait(2500),
            Eval(|a| peak(a, 1)),
            Wait(700),
            Shot(super::name(format!("schematic{tag}"))),
            Eval(|a| select(a, Hit::Block(BlockId::Gpu))),
            Wait(700),
            Shot(super::name(format!("schematic-detail{tag}"))),
            Eval(|a| canvas(a).expect("skjemaet").select(None)),
            Eval(|a| press(a, "Live")),
            Wait(500),
        ]);
    }
    v
}
