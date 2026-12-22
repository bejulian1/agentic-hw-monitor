//! Målingen av sidene med tung grafikk (`RIGG_PLAN=ytelse`,
//! `scripts/maal-3d.sh`): Kretskort, Skjema, PC-visning og RGB-lys synlige,
//! skjulte bak en annen side, bak Innstillinger og i et minimert vindu, og
//! turen fram og tilbake. Viftefart og lys er merkede testdata.
//!
//! Planen kontrollerer seg selv: en skjult flate skal ikke tegne eller gå i
//! løkke, grafikkminnet skal være sluppet, og kameraet, lagene og valgene skal
//! være de samme etterpå. Avvik skrives som `YTELSE-FEIL`.

use super::Step::{self, *};
use super::base;
use crate::pages::{kretskort, lys, lys_kort, pcvisning};
use serde_json::json;
use std::cell::RefCell;
use std::collections::VecDeque;

thread_local! {
    static QUEUE: RefCell<VecDeque<(bool, String)>> = const { RefCell::new(VecDeque::new()) };
    /// Slik 3D-visningen sto før den ble skjult, og tellerne da målingen begynte.
    static BEFORE: RefCell<[String; 3]> = const { RefCell::new([const { String::new() }; 3]) };
    static DRAWN: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

/// `Eval` tar en vanlig funksjon, så teksten går gjennom en kø.
fn queued(mark: bool, text: String) -> Step {
    QUEUE.with_borrow_mut(|q| q.push_back((mark, text)));
    Eval(|_| {
        if let Some((mark, text)) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
            if mark { crate::maal::mark(&text) } else { kretskort::debug(&text) }
        }
    })
}

fn mark(name: impl Into<String>) -> Step {
    queued(true, name.into())
}

fn at(cmd: &str) -> Step {
    queued(false, cmd.into())
}

fn views() -> [Option<(String, bool)>; 3] {
    [pcvisning::debug_view(), lys::debug_view(), kretskort::debug_view()]
}

fn fail(what: String) {
    eprintln!("YTELSE-FEIL {what}");
}

/// Husker kameraet og valgene i alle 3D-visningene.
fn remember() -> Step {
    Eval(|_| BEFORE.set(views().map(|v| v.unwrap_or_default().0)))
}

/// De er de samme etterpå, og visningen `N` er framme igjen.
fn same<const N: usize>() -> Step {
    Eval(|_| {
        let now = views()[N].clone().unwrap_or_default();
        let before = BEFORE.with_borrow(|b| b[N].clone());
        if now.0 != before || before.is_empty() {
            fail(format!("visningen er endret etter retur: {before} → {}", now.0));
        }
        if now.1 {
            fail("3D-visningen kom ikke tilbake".into());
        }
    })
}

const COUNTERS: [&str; 7] = ["3d-pc", "3d-kort", "2d-kretskort", "2d-skjema", "lokke-pc", "lokke-lys", "lokke-kretskort"];

fn totals() -> Vec<u64> {
    COUNTERS.map(crate::maal::total).to_vec()
}

/// Ingenting har tegnet siden målingen begynte, og ingen 3D-visning har noe på
/// grafikkortet.
fn hidden() -> Step {
    Eval(|_| {
        let before = DRAWN.take();
        for (name, (a, b)) in COUNTERS.iter().zip(before.iter().zip(totals())) {
            if *a != b {
                fail(format!("{name} gikk {} ganger mens siden var skjult", b - a));
            }
        }
        for (name, v) in ["PC-visning", "RGB-lys", "Kretskort"].iter().zip(views()) {
            if v.is_some_and(|v| !v.1) {
                fail(format!("{name} har fortsatt noe på grafikkortet"));
            }
        }
    })
}

fn minimize() -> Step {
    use gtk::prelude::*;
    Eval(|app| app.window().unwrap().minimize())
}

/// Et program kan ikke hente fram sitt eget minimerte vindu på Wayland. I den
/// private økta trykkes Alt+Tab gjennom Mutters fjernstyring i stedet.
fn restore() -> Step {
    Eval(|_| {
        use gtk::gio;
        use gtk::glib::{self, Variant};
        // Utviklingsprofilen alene er ikke nok. Alt+Tab hører bare hjemme
        // i den private Wayland-økta fra scripts/okt.sh.
        let private = std::env::var_os("OKT_BASE").is_some_and(|base| {
            let run = std::path::PathBuf::from(base).join("run");
            std::env::var_os("XDG_RUNTIME_DIR").as_deref() == Some(run.as_os_str())
                && std::env::var("WAYLAND_DISPLAY").is_ok_and(|s| s.starts_with("rigg-okt-"))
        });
        if !private {
            return fail("Alt+Tab krever scripts/okt.sh".into());
        }
        const NAME: &str = "org.gnome.Mutter.RemoteDesktop";
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).unwrap();
        let call = move |path: &str, iface: &str, method: &str, args: Option<Variant>| bus.call_sync(Some(NAME), path, iface, method, args.as_ref(), None, gio::DBusCallFlags::NONE, 5000, gio::Cancellable::NONE);
        let session = match call("/org/gnome/Mutter/RemoteDesktop", NAME, "CreateSession", None) {
            Ok(v) => v.child_value(0).str().unwrap_or_default().to_string(),
            Err(e) => return eprintln!("YTELSE-FEIL vinduet ble ikke hentet fram: {e}"),
        };
        glib::spawn_future_local(async move {
            let iface = format!("{NAME}.Session");
            let step = |method: &str, args: Option<Variant>| {
                if let Err(e) = call(&session, &iface, method, args) {
                    eprintln!("YTELSE-FEIL {method}: {e}");
                }
            };
            step("Start", None);
            // Evdev: 56 er Alt, 15 er Tab.
            for (key, down) in [(56u32, true), (15, true), (15, false), (56, false)] {
                glib::timeout_future(std::time::Duration::from_millis(60)).await;
                step("NotifyKeyboardKeycode", Some((key, down).into()));
            }
            glib::timeout_future(std::time::Duration::from_millis(60)).await;
            step("Stop", None);
        });
    })
}

/// Ett bilde i ro, og så `S` sekunder som måles.
fn phase(v: &mut Vec<Step>, name: &str, settle: u64) {
    v.extend([Wait(settle), mark(format!("{name}/start")), Wait(MEASURE), mark(format!("{name}/slutt"))]);
}

/// Som [`phase`], for noe ingen kan se: da skal alt stå stille.
fn unseen(v: &mut Vec<Step>, name: &str, settle: u64) {
    v.push(Wait(settle));
    v.extend([mark(format!("{name}/start")), Eval(|_| DRAWN.set(totals())), Wait(MEASURE), hidden(), mark(format!("{name}/slutt"))]);
}

const MEASURE: u64 = 8000;
/// Første bygg av en modell (ms).
const BUILD: u64 = 5000;
/// Etter at en side er skjult: lenge nok til at alt er sluppet.
const HIDDEN: u64 = 6000;
/// Det samme for vinduet (`widgets::lease::WINDOW`).
const AWAY: u64 = 13_000;

/// `RIGG_YTELSE_RUNDER=N`: bare N runder innom de tre 3D-flatene, med hvile
/// imellom. Minnet etter hver runde viser om noe blir liggende.
fn rounds(v: &mut Vec<Step>, n: usize) {
    for i in 1..=n {
        for page in ["pcvisning", "lys", "kretskort"] {
            v.extend([Go(page), Wait(2500)]);
        }
        v.push(Go("oversikt"));
        v.extend([Wait(HIDDEN), mark(format!("etter runde {i}/start")), Eval(|_| DRAWN.set(totals())), Wait(2000), hidden(), mark(format!("etter runde {i}/slutt"))]);
    }
}

pub(super) fn plan() -> Vec<Step> {
    let size = std::env::var("RIGG_YTELSE_STR").ok().and_then(|s| s.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))).unwrap_or((1440, 900));
    let mut v = vec![
        Eval(|_| crate::pc3d::debug_keep_3d()), Set(base()), Set(json!({"theme": "dark", "motion": "full"})),
        super::pc::pc(json!({"disks": "auto"})), Size(size.0, size.1), Go("oversikt"),
    ];
    phase(&mut v, "oversikt før 3D", 3000);
    if let Some(n) = std::env::var("RIGG_YTELSE_RUNDER").ok().and_then(|n| n.parse().ok()) {
        v.extend([Go("lys"), Wait(800), Eval(|_| lys::debug_mode("3d")), Go("kretskort"), Wait(800), at("3d=ja")]);
        rounds(&mut v, n);
        return v;
    }

    // PC-visning
    v.extend([Eval(|_| crate::pc3d::spin::debug_all()), mark("-"), Go("pcvisning")]);
    phase(&mut v, "PC-visning 3D", BUILD);
    v.extend([remember(), Go("oversikt")]);
    unseen(&mut v, "PC-visning skjult", HIDDEN);
    v.extend([mark("-"), Go("pcvisning"), Wait(BUILD), mark("retur/PC-visning"), same::<0>()]);
    // Med en komponent åpnet: det er den som skal stå der etterpå.
    v.extend([Eval(|_| pcvisning::debug_open("gpu", 0.4)), Wait(3000), remember(), minimize()]);
    unseen(&mut v, "PC-visning minimert", AWAY);
    v.extend([mark("-"), restore(), Wait(BUILD), mark("retur/PC-visning minimert"), same::<0>(), Shot("pc-aapnet-etter-retur"), Settings("om")]);
    unseen(&mut v, "PC-visning bak Innstillinger", HIDDEN);
    v.extend([CloseSettings, Wait(1000), Go("oversikt")]);

    // RGB-lys, med merket visningsfixtur for effekten
    v.extend([Go("lys"), Wait(800), Eval(|_| lys::debug_mode("3d")), at("vifter=1800,1500"), Eval(|_| lys_kort::debug_fixture("stored"))]);
    phase(&mut v, "RGB-lys 3D, vifter", BUILD);
    v.push(Eval(|_| lys_kort::debug_fixture("effekt")));
    phase(&mut v, "RGB-lys 3D, effekt", 2000);
    v.extend([remember(), minimize()]);
    unseen(&mut v, "RGB-lys minimert", AWAY);
    v.extend([mark("-"), restore(), Wait(BUILD), mark("retur/RGB-lys minimert"), same::<1>(), Wait(MEASURE), mark("etter/RGB-lys minimert"), Shot("rgb-etter-retur"), Go("oversikt")]);
    unseen(&mut v, "RGB-lys skjult", HIDDEN);

    // Kretskort
    v.extend([Go("kretskort"), Wait(800), at("3d=ja"), Wait(BUILD), at("kort=motor")]);
    phase(&mut v, "Kretskort 3D, motor", BUILD);
    v.extend([at("zoom=1.6"), Wait(1000), remember(), minimize()]);
    unseen(&mut v, "Kretskort minimert", AWAY);
    v.extend([mark("-"), restore(), Wait(BUILD), mark("retur/Kretskort minimert"), same::<2>(), Wait(MEASURE), mark("etter/Kretskort minimert")]);
    // Et steg i en tur, med bane og merking på kortet
    v.extend([at("tur=kjerne/4"), Wait(3000), Shot("kretskort-foer"), remember(), Go("oversikt")]);
    unseen(&mut v, "Kretskort skjult", HIDDEN);
    v.extend([mark("-"), Go("kretskort"), Wait(BUILD), mark("retur/Kretskort"), same::<2>(), Shot("kretskort-etter-retur"), at("del=skjema"), Wait(500)]);
    unseen(&mut v, "Kretskort, bare prinsippskjema", HIDDEN);
    v.extend([at("del=delt"), Wait(BUILD), same::<2>()]);

    // Skjema (2D)
    v.push(Go("skjema"));
    phase(&mut v, "Skjema", 6000);
    v.push(Go("oversikt"));
    unseen(&mut v, "Skjema skjult", 2000);
    v.push(Go("skjema"));
    v.push(minimize());
    unseen(&mut v, "Skjema minimert", HIDDEN);
    v.extend([restore(), Wait(1000)]);

    // Rask runde innom alle tre 3D-flatene
    v.push(Go("oversikt"));
    v.extend([Wait(3000), mark("runde/start")]);
    for page in ["pcvisning", "lys", "kretskort"] {
        v.extend([Go(page), Wait(4000)]);
    }
    v.extend([mark("runde/slutt"), Go("oversikt")]);
    unseen(&mut v, "alle skjult", HIDDEN);
    // Fram og tilbake raskere enn modellen bygges
    for page in ["pcvisning", "oversikt", "kretskort", "lys", "oversikt", "pcvisning", "kretskort", "oversikt"] {
        v.extend([Go(page), Wait(150)]);
    }
    unseen(&mut v, "alle skjult, rask veksling", HIDDEN);
    v.extend([Go("pcvisning"), Wait(BUILD), same::<0>(), Go("oversikt")]);
    v
}
