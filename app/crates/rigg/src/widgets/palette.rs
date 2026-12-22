//! Hurtigsøket (Ctrl+K): én liste over sidene, delene av Innstillinger,
//! sensorene i siste prøve og noen hurtighandlinger. Uten søk vises sidene,
//! handlingene og innstillingene i grupper; med søk ett ordnet treffutvalg.
//!
//! Søket følger Innstillinger (`settings/search.rs`): alle ordene må passe, og
//! søkeordene står både på bokmål og på språket som vises ([`kw`]). Aksenter
//! og norske bokstaver kan utelates («lofte» finner «løfte»). Gir ingenting
//! treff, prøves bokstavene i rekkefølge i navnene («gtmp» finner «GPU-temp»).
//!
//! Flaten er et lag i vinduet, ikke et eget vindu. Fokus blir i søkefeltet hele
//! tiden; skallets tastekontroller ([`crate::shortcuts`]) gir tastene hit først.
//! Handlingene her er de samme som i sidefeltet og Innstillinger. Ingenting
//! herfra endrer skjermkortet eller lyset.

use crate::pages::{self, PAGES, sensorer};
use crate::settings::{SECTIONS, kw, search};
use crate::sidebar::sensor_route;
use crate::state::App;
use crate::widgets::{Icon, class, hbox, label, set_text, vbox};
use gtk::gdk::Key as K;
use gtk::prelude::*;
use rigg_core::fmt as F;
use rigg_core::model::Telemetry;
use rigg_core::{sensor_key as SK, sensormeta as SM, tr, trn};
use serde_json::json;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

/// Flere treff enn dette hjelper ingen; da er det bedre å skrive et ord til.
const MAX_HITS: usize = 60;
const WIDTH: i32 = 580;
const PAGE_STEP: i32 = 8;

// ================================================================ Oppføringene

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Page,
    Action,
    Settings,
    Sensor,
}

impl Kind {
    /// Overskriften over gruppen når søkefeltet er tomt.
    fn group(self) -> &'static str {
        match self {
            Kind::Page => tr!("Sider"),
            Kind::Action => tr!("Hurtighandlinger"),
            Kind::Settings => tr!("Innstillinger"),
            Kind::Sensor => tr!("Sensorer"),
        }
    }

    /// Merket til høyre i et treff.
    fn tag(self) -> &'static str {
        match self {
            Kind::Page => tr!("Side"),
            Kind::Action => tr!("Handling"),
            Kind::Settings => tr!("Innstilling"),
            Kind::Sensor => tr!("Sensor"),
        }
    }

    /// Rekkefølgen når treffene er like gode.
    fn boost(self) -> u32 {
        match self {
            Kind::Page => 6,
            Kind::Action => 4,
            Kind::Settings => 3,
            Kind::Sensor => 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// En side, eventuelt med en rad: «sensorer?vis=cpu/temp».
    Go(String),
    Settings(&'static str),
    Theme(&'static str),
    Sidebar,
    Log,
    Shortcuts,
    Report,
}

/// Hvordan en sensorverdi skrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Temp,
    Pct,
    Mhz,
    Watt,
    Rpm,
    Mib,
    Gib,
    Volt,
    Amp,
    Gen,
    Rate,
    DiskRate,
}

fn value_text(u: Unit, v: Option<f64>) -> String {
    match u {
        Unit::Temp => F::temp(v, F::dec(0)),
        Unit::Pct => F::pct(v, F::dec(0)),
        Unit::Mhz => F::mhz(v),
        Unit::Watt => F::watt(v, F::dec(1)),
        Unit::Rpm => F::rpm(v),
        Unit::Mib => F::mib(v, Some(1), None),
        Unit::Gib => F::bytes(v.map(|g| g * 1024.0 * 1024.0 * 1024.0), 1),
        Unit::Volt => F::with_unit(F::num(v, 3), "V"),
        Unit::Amp => F::with_unit(F::num(v, 3), "A"),
        Unit::Gen => crate::widgets::chart::math::gen_text(v),
        Unit::Rate => F::rate(v, None),
        Unit::DiskRate => pages::disker::mbps(v),
    }
}

pub struct Item {
    pub kind: Kind,
    pub title: String,
    /// Dempet tekst etter navnet: seksjonen, kortet, disken …
    pub detail: String,
    pub icon: &'static str,
    pub key: Option<String>,
    pub act: Act,
    /// Sensornøkkelen og formatet (verdien leses på nytt ved hver prøve).
    live: Option<(String, Unit)>,
    /// Én av mange like (CPU-trådene): etter de andre treffene.
    minor: bool,
    title_f: String,
    words_f: String,
}

impl Item {
    fn new(kind: Kind, icon: &'static str, title: &str, detail: &str, words: &str, act: Act) -> Item {
        Item {
            kind,
            title: title.into(),
            detail: if detail == title { String::new() } else { detail.into() },
            icon,
            key: None,
            act,
            live: None,
            minor: false,
            title_f: fold(title),
            words_f: fold(&format!("{detail} {words}")),
        }
    }

    fn key(mut self, k: Option<String>) -> Item {
        self.key = k;
        self
    }
}

/// Søkeordene for en side, på bokmål og språket som vises.
fn page_words(id: &str) -> Cow<'static, str> {
    match id {
        "oversikt" => kw("oversikt hjem start sammendrag", tr!("søkeord", "oversikt hjem start sammendrag")),
        "sensorer" => kw("sensorer målinger verdier temperatur min maks", tr!("søkeord", "sensorer målinger verdier temperatur min maks")),
        "grafer" => kw("grafer historikk kurver diagram", tr!("søkeord", "grafer historikk kurver diagram")),
        "grafikkort" => kw("grafikkort skjermkort gpu driver vram", tr!("søkeord", "grafikkort skjermkort gpu driver vram")),
        "prosessor" => kw("prosessor cpu kjerner tråder", tr!("søkeord", "prosessor cpu kjerner tråder")),
        "disker" => kw("disker lagring ssd nvme smart helse", tr!("søkeord", "disker lagring ssd nvme smart helse")),
        "system" => kw("system hovedkort bios minne operativsystem", tr!("søkeord", "system hovedkort bios minne operativsystem")),
        "kontroller" => kw("klokker effekt effektgrense overklokking offset", tr!("søkeord", "klokker effekt effektgrense overklokking offset")),
        "viftekurve" => kw("vifter viftekurve turtall kjøling rpm", tr!("søkeord", "vifter viftekurve turtall kjøling rpm")),
        "lys" => kw("rgb lys farger effekter led", tr!("søkeord", "rgb lys farger effekter led")),
        "oppgaver" => kw("oppgaver prosesser oppgavebehandling programmer minne ram", tr!("søkeord", "oppgaver prosesser oppgavebehandling programmer minne ram")),
        "nettverk" => kw("nettverk internett wifi ip-adresse nedlasting", tr!("søkeord", "nettverk internett wifi ip-adresse nedlasting")),
        "wattmaler" => kw("wattmåler strømforbruk watt kostnad kwh", tr!("søkeord", "wattmåler strømforbruk watt kostnad kwh")),
        _ => Cow::Borrowed(""),
    }
}

/// De norske søkeordene for en del av Innstillinger. Ingressen til delen er
/// oversatt fra før og gir ordene på språket som vises.
fn section_words(id: &str, lead: &'static str) -> Cow<'static, str> {
    match id {
        "generelt" => kw("generelt språk oppstart oppdatering bakgrunnstjeneste", lead),
        "utseende" => kw("utseende tema farger appikon skrift størrelse tetthet bevegelse", lead),
        "format" => kw("enheter format desimaler klokkeslett fahrenheit celsius", lead),
        "sidefelt" => kw("sidefelt statusblokk sider bredde", lead),
        "grafer" => kw("grafer sensorer tidsvindu varselfarger grenser", lead),
        "logging" => kw("logging logg varsler csv skrivebordsvarsler", lead),
        "styring" => kw("skjermkortstyring hjelper tillatelse administrator gjenoppretting", lead),
        "data" => kw("data eksport import mapper tilbakestilling sikkerhetskopi", lead),
        "om" => kw("om versjon hjelp feilsøking lisenser", lead),
        _ => Cow::Borrowed(lead),
    }
}

/// Det i vinduet som avgjør hva handlingene heter.
#[derive(Clone, Debug, Default)]
pub struct Look {
    /// `theme` i innstillingene: «light», «dark» eller «system».
    pub theme: String,
    pub side_collapsed: bool,
    /// Vinduet er så smalt at sidefeltet alltid er en ikonlist.
    pub narrow: bool,
    pub logging: bool,
}

/// Sidene, hurtighandlingene og delene av Innstillinger, i visningsrekkefølge.
pub fn fixed_items(look: &Look) -> Vec<Item> {
    let mut out = Vec::new();
    // Samme rekkefølge som sidefeltet, og samme taster.
    for section in [pages::Section::Monitor, pages::Section::Hardware, pages::Section::Control] {
        for (i, p) in PAGES.iter().enumerate().filter(|(_, p)| p.section == section) {
            let key = if p.id == "oppgaver" { Some("Ctrl+Shift+Esc".into()) } else { crate::sidebar::page_key(i) };
            out.push(Item::new(Kind::Page, p.icon, p.title(), pages::section_title(section), &page_words(p.id), Act::Go(p.id.into())).key(key));
        }
    }
    let theme_words = kw("bytt tema modus lys mørk utseende", tr!("søkeord", "bytt tema modus lys mørk utseende"));
    for (id, icon, title) in [("light", "sun", tr!("Lyst tema")), ("dark", "moon", tr!("Mørkt tema")), ("system", "sun-moon", tr!("Følg systemets tema"))] {
        let now = if look.theme == id { tr!("valgt nå") } else { "" };
        out.push(Item::new(Kind::Action, icon, title, now, &theme_words, Act::Theme(id)));
    }
    if !look.narrow {
        let (icon, title) = if look.side_collapsed { ("panel-left-open", tr!("Slå av kompakt sidefelt")) } else { ("panel-left-close", tr!("Slå på kompakt sidefelt")) };
        let words = kw("kompakt sidefelt ikonlist legg sammen utvid", tr!("søkeord", "kompakt sidefelt ikonlist legg sammen utvid"));
        out.push(Item::new(Kind::Action, icon, title, "", &words, Act::Sidebar).key(Some("Ctrl+B".into())));
    }
    let log = if look.logging { tr!("Stopp logg til fil") } else { tr!("Start logg til fil") };
    let words = kw("logg csv fil opptak eksport", tr!("søkeord", "logg csv fil opptak eksport"));
    out.push(Item::new(Kind::Action, "circle-dot", log, "", &words, Act::Log).key(Some("Ctrl+L".into())));
    let words = kw("rapport eksport lagre markdown", tr!("søkeord", "rapport eksport lagre markdown"));
    out.push(Item::new(Kind::Action, "save", tr!("Lagre rapport …"), "", &words, Act::Report));
    let words = kw("eksport import innstillinger sikkerhetskopi", tr!("søkeord", "eksport import innstillinger sikkerhetskopi"));
    out.push(Item::new(Kind::Action, "download", tr!("Eksporter innstillinger …"), "", &words, Act::Settings("data")));
    let words = kw("tastatursnarveier hurtigtaster hjelp", tr!("søkeord", "tastatursnarveier hurtigtaster hjelp"));
    out.push(Item::new(Kind::Action, "keyboard", tr!("Tastatursnarveier"), "", &words, Act::Shortcuts).key(Some("?".into())));
    for s in SECTIONS.iter() {
        let lead = (s.lead)();
        out.push(Item::new(Kind::Settings, s.icon, (s.name)(), lead, &section_words(s.id, lead), Act::Settings(s.id)));
    }
    out
}

fn unit_icon(u: Unit) -> &'static str {
    match u {
        Unit::Temp => "thermometer",
        Unit::Rpm => "fan",
        Unit::Watt | Unit::Volt | Unit::Amp => "zap",
        Unit::Mib | Unit::Gib => "memory-stick",
        Unit::DiskRate => "hard-drive",
        Unit::Rate => "network",
        _ => "activity",
    }
}

/// Det som måles, i ord: «temp», «rpm» og «watt» finner verdiene uansett navn.
fn unit_words(u: Unit) -> Cow<'static, str> {
    match u {
        Unit::Temp => kw("temperatur varme grader", tr!("søkeord", "temperatur varme grader")),
        Unit::Pct => kw("last belastning bruk prosent", tr!("søkeord", "last belastning bruk prosent")),
        Unit::Mhz => kw("klokke frekvens mhz", tr!("søkeord", "klokke frekvens mhz")),
        Unit::Watt => kw("effekt strømforbruk watt", tr!("søkeord", "effekt strømforbruk watt")),
        Unit::Rpm => kw("vifte turtall rpm o/min", tr!("søkeord", "vifte turtall rpm o/min")),
        Unit::Mib | Unit::Gib => kw("minne brukt ledig", tr!("søkeord", "minne brukt ledig")),
        Unit::Volt => kw("spenning volt", tr!("søkeord", "spenning volt")),
        Unit::Amp => kw("strøm ampere", tr!("søkeord", "strøm ampere")),
        Unit::Rate => kw("nettverk trafikk mottatt sendt", tr!("søkeord", "nettverk trafikk mottatt sendt")),
        Unit::DiskRate => kw("disk lesing skriving hastighet", tr!("søkeord", "disk lesing skriving hastighet")),
        Unit::Gen => Cow::Borrowed("pcie"),
    }
}

/// Formatet og de norske navnene for et felt på skjermkortet. Navnet på
/// språket som vises, står alt i tittelen.
fn gpu_field(f: &str) -> Option<(Unit, Cow<'static, str>)> {
    Some(match f {
        "temp" => (Unit::Temp, kw("gpu-temperatur", "")),
        "gpuUtil" => (Unit::Pct, kw("gpu-last", "")),
        "memUtil" => (Unit::Pct, kw("minnekontroller", "")),
        "encUtil" => (Unit::Pct, kw("videokoder encoder", "")),
        "decUtil" => (Unit::Pct, kw("videodekoder decoder", "")),
        "coreClock" => (Unit::Mhz, kw("kjerneklokke", "")),
        "smClock" => (Unit::Mhz, kw("sm-klokke", "")),
        "memClock" => (Unit::Mhz, kw("minneklokke", "")),
        "videoClock" => (Unit::Mhz, kw("videoklokke", "")),
        "power" => (Unit::Watt, kw("effekttrekk", "")),
        "powerLimit" => (Unit::Watt, kw("effektgrense", "")),
        "vramUsed" => (Unit::Mib, kw("videominne vram", "")),
        "pcieGen" => (Unit::Gen, kw("pcie-generasjon", "")),
        f if f.starts_with("fanRpm") => (Unit::Rpm, kw("viftens turtall", "")),
        f if f.starts_with("fan") => (Unit::Pct, kw("vifte viftefart", "")),
        _ => return None,
    })
}

fn hwmon_unit(kind: &str) -> Unit {
    match kind {
        "temp" => Unit::Temp,
        "fan" => Unit::Rpm,
        "in" => Unit::Volt,
        "power" => Unit::Watt,
        "curr" => Unit::Amp,
        _ => Unit::Pct,
    }
}

/// Sensorene i prøven som har en verdi. Enter går til raden på Sensorer; det
/// som ikke har en egen rad der (summene, trådene og RAPL), går til siden som
/// viser det. `gpu_name` gir kortnavnet for en GPU-ID.
pub fn sensor_items(t: &Telemetry, gpu_name: &dyn Fn(&str) -> String) -> Vec<Item> {
    let gpu_words = kw("skjermkort grafikkort gpu", tr!("søkeord", "skjermkort grafikkort gpu"));
    let cpu_words = kw("prosessor cpu", tr!("søkeord", "prosessor cpu"));
    let title_of = |id: &str| pages::def(id).map(|p| p.title()).unwrap_or("");
    let ram = sensorer::short_name("mem/usedPct").unwrap_or_default();
    // Prosessorens egen temperatur står som «cpu/temp» og «cpu/tctl».
    let own = SM::cpu_temp_sensor(&t.sys).map(|x| x.id.as_str());
    let hw_names = SK::hwmon_names(&t.sys);
    let mut out = Vec::new();
    for (key, _) in SK::flatten(t) {
        let short = sensorer::short_name(&key);
        let parts: Vec<&str> = key.split('/').collect();
        // (navn, dempet tekst, format, søkeord, siden når raden ikke finnes på Sensorer)
        let mut minor = false;
        let found: Option<(String, String, Unit, String, Option<&str>)> = if let Some((id, f)) = SK::split_gpu(&key) {
            // Med flere vifter har hver sin rad, og samlefeltet ingen.
            let several = t.gpus.get(id).is_some_and(|s| s.fans.len() > 1);
            match (gpu_field(f), short) {
                (Some((u, w)), Some(name)) if !(f == "fan" && several) => Some((name, gpu_name(id), u, format!("{gpu_words} {w}"), None)),
                _ => None,
            }
        } else {
            match (parts.as_slice(), short) {
                (["cpu", "temp" | "tctl"], Some(n)) => Some((n, title_of("prosessor").into(), Unit::Temp, cpu_words.to_string(), None)),
                (["cpu", "load"], Some(n)) => Some((n, title_of("prosessor").into(), Unit::Pct, cpu_words.to_string(), None)),
                (["cpu", "thread", _, what], Some(n)) => {
                    minor = true;
                    let u = if *what == "mhz" { Unit::Mhz } else { Unit::Pct };
                    Some((n, title_of("prosessor").into(), u, cpu_words.to_string(), Some("prosessor")))
                }
                (["mem", "usedPct"], Some(n)) => Some((n, String::new(), Unit::Pct, unit_words(Unit::Gib).to_string(), None)),
                (["mem", _], Some(n)) => Some((n, ram.clone(), Unit::Gib, String::new(), None)),
                (["net", "rx" | "tx"], Some(n)) => Some((n, title_of("nettverk").into(), Unit::Rate, String::new(), Some("nettverk"))),
                (["net", name, dir], _) => {
                    let wireless = t.sys.net.get(*name).is_some_and(|n| n.wireless);
                    let word = sensorer::short_name(&format!("net/{dir}")).unwrap_or_default();
                    Some((format!("{} {}", SM::net_name(name, wireless), if *dir == "rx" { "↓" } else { "↑" }), word, Unit::Rate, String::new(), None))
                }
                (["disk", "read" | "write"], Some(n)) => Some((n, title_of("disker").into(), Unit::DiskRate, String::new(), Some("disker"))),
                (["disk", id, what], Some(_)) => sensorer::disk_name(&key, &t.sys.disks).map(|(name, long)| {
                    let u = match *what {
                        "temp" => Unit::Temp,
                        "busy" => Unit::Pct,
                        _ => Unit::DiskRate,
                    };
                    let model = t.sys.disks.iter().find(|d| d.id == *id).map(|d| d.model.clone()).unwrap_or_default();
                    (name, model, u, ["disk", &long].join(" "), None)
                }),
                (["hwmon", dev, k], _) => hw_names.iter().position(|n| n == dev).and_then(|i| {
                    let d = &t.sys.hwmon[i];
                    let x = d.sensors.iter().find(|x| x.key == *k)?;
                    // USB-C-kontrolleren viser alltid 0 uten enhet, og står ikke på Sensorer.
                    let idle = d.name.starts_with("ucsi_source_psy") && d.sensors.iter().all(|x| x.value.unwrap_or(0.0) == 0.0);
                    let twin = Some(x.id.as_str()) == own || (x.label == "Tctl" && t.sys.cpu.tctl.is_some());
                    (!idle && !twin).then(|| (SM::sensor_name(d, x).0, d.name.clone(), hwmon_unit(&x.kind), String::new(), None))
                }),
                (["rapl", zone, _], _) => {
                    let name = t.sys.powercap.iter().find(|z| z.id == *zone).map(|z| z.name.clone()).unwrap_or_default();
                    Some((tr!("Prosessoreffekt").into(), name, Unit::Watt, cpu_words.to_string(), Some("wattmaler")))
                }
                _ => None,
            }
        };
        let Some((title, detail, unit, words, page)) = found else { continue };
        let act = Act::Go(page.map(str::to_string).unwrap_or_else(|| sensor_route(&key)));
        let mut item = Item::new(Kind::Sensor, unit_icon(unit), &title, &detail, &format!("{words} {}", unit_words(unit)), act);
        item.live = Some((key, unit));
        item.minor = minor;
        out.push(item);
    }
    out
}

// ================================================================ Søket

/// Små bokstaver uten aksenter: «Größe» og «grosse», «Lås» og «las» er like.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in search::norm(s).chars() {
        match c {
            'à'..='å' | 'ą' => out.push('a'),
            'æ' => out.push_str("ae"),
            'ç' | 'ć' => out.push('c'),
            'è'..='ë' | 'ę' => out.push('e'),
            'ì'..='ï' => out.push('i'),
            'ł' => out.push('l'),
            'ñ' | 'ń' => out.push('n'),
            'ò'..='ö' | 'ø' => out.push('o'),
            'œ' => out.push_str("oe"),
            'ß' => out.push_str("ss"),
            'ś' => out.push('s'),
            'ù'..='ü' => out.push('u'),
            'ý' | 'ÿ' => out.push('y'),
            'ź' | 'ż' => out.push('z'),
            c => out.push(c),
        }
    }
    out
}

/// Beste delstreng: (treffer, i starten av et ord).
fn find(hay: &str, term: &str) -> Option<bool> {
    let mut hit = false;
    for (i, _) in hay.match_indices(term) {
        if hay[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric()) {
            return Some(true);
        }
        hit = true;
    }
    hit.then_some(false)
}

/// Hvor godt ett ord passer: hele navnet, starten, et ord i navnet, inni
/// navnet, og til slutt søkeordene.
fn term_score(it: &Item, term: &str) -> Option<u32> {
    if it.title_f == term {
        return Some(100);
    }
    if it.title_f.starts_with(term) {
        return Some(90);
    }
    match (find(&it.title_f, term), find(&it.words_f, term)) {
        (Some(true), _) => Some(75),
        (Some(false), Some(true)) => Some(60),
        (Some(false), _) => Some(55),
        (None, Some(true)) => Some(45),
        (None, Some(false)) => Some(25),
        (None, None) => None,
    }
}

/// Bokstavene i rekkefølge i navnet, fra starten av et ord og ikke altfor
/// spredt. Mindre avstand gir flere poeng.
fn fuzzy_score(title: &str, term: &str) -> Option<u32> {
    let hay: Vec<char> = title.chars().collect();
    let want: Vec<char> = term.chars().collect();
    if want.len() < 3 {
        return None;
    }
    (0..hay.len())
        .filter(|&i| hay[i] == want[0] && (i == 0 || !hay[i - 1].is_alphanumeric()))
        .filter_map(|start| {
            let mut at = start;
            for c in &want[1..] {
                at += 1 + hay[at + 1..].iter().position(|h| h == c)?;
            }
            let gaps = at + 1 - start - want.len();
            (gaps <= want.len() * 2).then(|| 20u32.saturating_sub(gaps as u32))
        })
        .max()
}

/// Treffene, best først (indekser i `items`). Tomt søk gir alt unntatt
/// sensorene, i rekkefølgen de står.
pub fn rank(items: &[Item], query: &str) -> Vec<usize> {
    let q = fold(query);
    let terms: Vec<&str> = q.split(' ').filter(|t| !t.is_empty()).collect();
    if terms.is_empty() {
        return (0..items.len()).filter(|&i| items[i].kind != Kind::Sensor).collect();
    }
    let hits = |score: &dyn Fn(&Item, &str) -> Option<u32>| -> Vec<(u32, usize)> {
        items
            .iter()
            .enumerate()
            .filter_map(|(i, it)| {
                let sum = terms.iter().map(|t| score(it, t)).sum::<Option<u32>>()?;
                Some((sum * 10 + if it.minor { 0 } else { it.kind.boost() }, i))
            })
            .collect()
    };
    let mut found = hits(&term_score);
    if found.is_empty() {
        found = hits(&|it, t| term_score(it, t).or_else(|| fuzzy_score(&it.title_f, t)));
    }
    found.sort_by_key(|&(s, i)| (std::cmp::Reverse(s), i));
    found.into_iter().take(MAX_HITS).map(|(_, i)| i).collect()
}

// ================================================================ Flaten

/// En synlig rad: oppføringen, raden og verdien.
struct Shown {
    item: usize,
    row: gtk::ListBoxRow,
    value: Option<gtk::Label>,
}

pub struct Palette {
    app: Weak<App>,
    pub root: gtk::Box,
    entry: gtk::Entry,
    list: gtk::ListBox,
    scroll: gtk::ScrolledWindow,
    empty: gtk::Label,
    count: gtk::Label,
    items: RefCell<Vec<Item>>,
    shown: RefCell<Vec<Shown>>,
    /// Overskriften over den første raden i hver gruppe.
    heads: Rc<RefCell<HashMap<gtk::ListBoxRow, &'static str>>>,
    /// Det som hadde fokus før (får det tilbake når søket lukkes).
    before: RefCell<Option<gtk::Widget>>,
    /// Inndatametoden (kinesisk, japansk) komponerer: tastene er dens.
    composing: Rc<Cell<bool>>,
}

impl Palette {
    pub fn new(app: &Rc<App>) -> Rc<Palette> {
        let root = vbox(0, &["palette-scrim"]);
        root.set_visible(false);
        let card = vbox(0, &["palette"]);
        card.set_halign(gtk::Align::Center);
        card.set_valign(gtk::Align::Start);
        card.set_vexpand(true);
        card.set_size_request(WIDTH, -1);
        card.set_overflow(gtk::Overflow::Hidden);
        card.set_accessible_role(gtk::AccessibleRole::Dialog);
        card.update_property(&[gtk::accessible::Property::Label(tr!("Hurtigsøk")), gtk::accessible::Property::Modal(true)]);
        root.append(&card);

        let find = hbox(10, &["palette-find"]);
        find.append(&Icon::new("search", 16));
        let entry = gtk::Entry::new();
        entry.set_hexpand(true);
        entry.set_placeholder_text(Some(tr!("Søk etter side, sensor, innstilling eller handling")));
        entry.update_property(&[gtk::accessible::Property::Label(tr!("Hurtigsøk"))]);
        find.append(&entry);
        card.append(&find);

        let list = gtk::ListBox::new();
        list.set_selection_mode(gtk::SelectionMode::Browse);
        list.set_activate_on_single_click(true);
        list.update_property(&[gtk::accessible::Property::Label(tr!("Treff"))]);
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
        scroll.set_propagate_natural_height(true);
        scroll.set_max_content_height(420);
        scroll.set_child(Some(&list));
        card.append(&scroll);
        let empty = label("", &["palette-empty"]);
        empty.set_wrap(true);
        empty.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        empty.set_visible(false);
        card.append(&empty);

        let foot = hbox(6, &["palette-foot"]);
        for (keys, what) in [(&["↑", "↓"][..], tr!("flytt")), (&["Enter"][..], tr!("åpne")), (&["Esc"][..], tr!("lukk"))] {
            for k in keys {
                let cap = label(k, &["keycap"]);
                cap.set_valign(gtk::Align::Center);
                foot.append(&cap);
            }
            foot.append(&label(what, &["palette-hint"]));
        }
        let count = label("", &["palette-hint", "num"]);
        count.set_hexpand(true);
        count.set_xalign(1.0);
        foot.append(&count);
        card.append(&foot);

        let p = Rc::new(Palette {
            app: Rc::downgrade(app),
            root,
            entry,
            list,
            scroll,
            empty,
            count,
            items: RefCell::new(Vec::new()),
            shown: RefCell::new(Vec::new()),
            heads: Rc::new(RefCell::new(HashMap::new())),
            before: RefCell::new(None),
            composing: Rc::new(Cell::new(false)),
        });
        p.wire(app, &card);
        p
    }

    fn wire(self: &Rc<Self>, app: &Rc<App>, card: &gtk::Box) {
        let me = Rc::downgrade(self);
        self.entry.connect_changed(move |_| {
            if let Some(p) = me.upgrade()
                && p.is_open()
            {
                p.render(None);
            }
        });
        if let Some(t) = self.entry.delegate().and_downcast::<gtk::Text>() {
            let c = self.composing.clone();
            t.connect_preedit_changed(move |_, s| c.set(!s.is_empty()));
        }
        let me = Rc::downgrade(self);
        self.list.connect_row_activated(move |_, row| {
            if let Some(p) = me.upgrade() {
                p.run(row.index());
            }
        });
        let me = Rc::downgrade(self);
        self.list.connect_row_selected(move |_, row| {
            // Skjermleseren leser den valgte raden mens fokus står i feltet.
            if let (Some(p), Some(row)) = (me.upgrade(), row) {
                p.entry.update_relation(&[gtk::accessible::Relation::ActiveDescendant(row.upcast_ref())]);
            }
        });
        let heads = self.heads.clone();
        self.list.set_header_func(move |row, _| {
            if row.header().is_none()
                && let Some(text) = heads.borrow().get(row)
            {
                let h = label(text, &["menu-label"]);
                h.set_accessible_role(gtk::AccessibleRole::Presentation);
                row.set_header(Some(&h));
            }
        });
        // Klikk utenfor kortet lukker.
        let click = gtk::GestureClick::new();
        let (me, card) = (Rc::downgrade(self), card.clone());
        click.connect_pressed(move |g, _, x, y| {
            let Some(p) = me.upgrade() else { return };
            let inside = p.root.pick(x, y, gtk::PickFlags::DEFAULT).is_some_and(|w| w == *card.upcast_ref::<gtk::Widget>() || w.is_ancestor(&card));
            if !inside {
                g.set_state(gtk::EventSequenceState::Claimed);
                p.close();
            }
        });
        self.root.add_controller(click);
        let me = Rc::downgrade(self);
        app.on_telemetry.connect(move |_| {
            if let Some(p) = me.upgrade()
                && p.is_open()
            {
                p.refresh();
            }
        });
    }

    pub fn is_open(&self) -> bool {
        self.root.is_visible()
    }

    pub fn toggle(&self) {
        if self.is_open() { self.close() } else { self.open() }
    }

    pub fn open(&self) {
        let Some(app) = self.app.upgrade() else { return };
        let Some(win) = app.window() else { return };
        let focus = gtk::prelude::GtkWindowExt::focus(&win);
        // En åpen meny ville ligget over søket og holdt på musa.
        let menu = focus.as_ref().and_then(|f| f.ancestor(gtk::Popover::static_type())).and_downcast::<gtk::Popover>();
        *self.before.borrow_mut() = if menu.is_some() { None } else { focus };
        if let Some(m) = menu {
            m.popdown();
        }
        *self.items.borrow_mut() = build_items(&app);
        self.entry.set_text("");
        self.root.set_visible(true);
        self.render(None);
        self.entry.grab_focus();
        crate::motion::fade_in(&app, &self.root, 1, 0.0);
    }

    pub fn close(&self) {
        if !self.is_open() {
            return;
        }
        let back = self.before.borrow_mut().take().filter(|w| w.is_mapped());
        self.root.set_visible(false);
        self.composing.set(false);
        if let Some(win) = self.app.upgrade().and_then(|a| a.window()) {
            gtk::prelude::GtkWindowExt::set_focus(&win, back.as_ref());
        }
        self.list.remove_all();
        self.heads.borrow_mut().clear();
        self.shown.borrow_mut().clear();
        self.items.borrow_mut().clear();
    }

    /// Tastene mens søket er åpent. `false`: tasten hører til tekstfeltet.
    pub fn on_key(&self, key: K, ctrl: bool, shift: bool) -> bool {
        if self.composing.get() {
            return false;
        }
        match key {
            K::Escape => self.close(),
            K::k | K::K if ctrl => self.close(),
            K::Return | K::KP_Enter | K::ISO_Enter => {
                if let Some(r) = self.list.selected_row() {
                    self.run(r.index());
                }
            }
            K::Down | K::KP_Down => self.step(1, true),
            K::Up | K::KP_Up => self.step(-1, true),
            K::Page_Down | K::KP_Page_Down => self.step(PAGE_STEP, false),
            K::Page_Up | K::KP_Page_Up => self.step(-PAGE_STEP, false),
            // Fokus blir i feltet; Tab flytter i lista.
            K::Tab | K::KP_Tab if !shift => self.step(1, true),
            K::Tab | K::KP_Tab | K::ISO_Left_Tab => self.step(-1, true),
            _ => return false,
        }
        true
    }

    fn step(&self, by: i32, wrap: bool) {
        let n = self.shown.borrow().len() as i32;
        if n == 0 {
            return;
        }
        let at = self.list.selected_row().map(|r| r.index()).unwrap_or(0) + by;
        self.select(if wrap { at.rem_euclid(n) } else { at.clamp(0, n - 1) });
    }

    fn select(&self, i: i32) {
        let Some(row) = self.list.row_at_index(i) else { return };
        self.list.select_row(Some(&row));
        let adj = self.scroll.vadjustment();
        // Første rad: vis også overskriften over den.
        if i == 0 {
            adj.set_value(0.0);
        } else if let Some(b) = row.compute_bounds(&self.list) {
            adj.clamp_page(b.y() as f64, (b.y() + b.height()) as f64);
        }
    }

    fn run(&self, i: i32) {
        let act = {
            let shown = self.shown.borrow();
            let Some(s) = shown.get(i.max(0) as usize) else { return };
            self.items.borrow()[s.item].act.clone()
        };
        self.close();
        if let Some(app) = self.app.upgrade() {
            perform(&app, &act);
        }
    }

    /// Tegner treffene. `keep`: handlingen som skal være valgt etterpå.
    fn render(&self, keep: Option<&Act>) {
        let Some(app) = self.app.upgrade() else { return };
        let items = self.items.borrow();
        let text = self.entry.text().trim().to_string();
        let hits = rank(&items, &text);
        let terms: Vec<String> = search::norm(&text).split(' ').filter(|t| !t.is_empty()).map(String::from).collect();
        let bg = {
            let c = crate::theme::rgba(&app, "--accent-soft-strong");
            let b = |v: f32| (v * 255.0) as u8;
            format!("#{:02x}{:02x}{:02x}{:02x}", b(c.red()), b(c.green()), b(c.blue()), b(c.alpha()))
        };
        self.list.remove_all();
        self.heads.borrow_mut().clear();
        let mut shown = Vec::with_capacity(hits.len());
        let mut last: Option<Kind> = None;
        for i in hits {
            let it = &items[i];
            let (row, value) = build_row(&app, it, &terms, &bg);
            if terms.is_empty() && last != Some(it.kind) {
                self.heads.borrow_mut().insert(row.clone(), it.kind.group());
                last = Some(it.kind);
            }
            self.list.append(&row);
            shown.push(Shown { item: i, row, value });
        }
        let n = shown.len();
        let at = keep.and_then(|k| shown.iter().position(|s| items[s.item].act == *k)).unwrap_or(0);
        *self.shown.borrow_mut() = shown;
        self.scroll.set_visible(n > 0);
        self.empty.set_visible(n == 0);
        if n == 0 {
            self.empty.set_text(tr!("Ingen treff. Prøv et kortere ord, for eksempel temp, vifte eller tema."));
        }
        set_text(&self.count, &if terms.is_empty() { String::new() } else { trn!(n, "{antall} treff", "{antall} treff", antall = n) });
        self.select(at as i32);
    }

    /// Ny prøve: verdiene i lista, og nye rader når en sensor er kommet eller gått.
    fn refresh(&self) {
        let Some(app) = self.app.upgrade() else { return };
        let fresh = build_items(&app);
        let same = {
            let old = self.items.borrow();
            old.len() == fresh.len() && old.iter().zip(&fresh).all(|(a, b)| a.act == b.act && a.title == b.title)
        };
        if !same {
            let keep = self.list.selected_row().and_then(|r| self.shown.borrow().get(r.index() as usize).map(|s| self.items.borrow()[s.item].act.clone()));
            *self.items.borrow_mut() = fresh;
            self.render(keep.as_ref());
            return;
        }
        let items = self.items.borrow();
        for s in self.shown.borrow().iter() {
            if let (Some(l), Some((key, unit))) = (&s.value, &items[s.item].live) {
                let v = value_text(*unit, app.value(key));
                if l.text() != v {
                    l.set_text(&v);
                    describe(&s.row, &items[s.item], &v);
                }
            }
        }
    }
}

fn build_items(app: &Rc<App>) -> Vec<Item> {
    let look = {
        let s = app.settings();
        let rail = app.shell().sidebar.is_rail();
        Look { theme: s.theme.clone(), side_collapsed: s.side_collapsed, narrow: rail && !s.side_collapsed, logging: crate::logg_ui::is_active(app) }
    };
    let mut items = fixed_items(&look);
    if let Some(t) = app.telemetry() {
        let d = app.data.borrow();
        items.extend(sensor_items(&t, &|id| d.gpus.iter().find(|g| g.id == id).map(|g| rigg_core::model::short_gpu_name(&g.name)).unwrap_or_default()));
    }
    items
}

/// Det skjermleseren sier: navn, tekst og verdi.
fn describe(row: &gtk::ListBoxRow, it: &Item, value: &str) {
    let text = [it.title.as_str(), it.detail.as_str(), value].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
    row.update_property(&[gtk::accessible::Property::Label(&text)]);
}

fn build_row(app: &App, it: &Item, terms: &[String], bg: &str) -> (gtk::ListBoxRow, Option<gtk::Label>) {
    let bx = hbox(10, &[]);
    bx.append(&Icon::new(it.icon, 16));
    let title = label(&it.title, &["palette-title"]);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    bx.append(&title);
    let detail = label(&it.detail, &["palette-detail"]);
    detail.set_hexpand(true);
    detail.set_ellipsize(gtk::pango::EllipsizeMode::End);
    bx.append(&detail);
    if !terms.is_empty() {
        search::mark(&title, terms, bg);
    }
    let value = it.live.as_ref().map(|(key, unit)| {
        let v = label(&value_text(*unit, app.value(key)), &["palette-value", "num"]);
        bx.append(&v);
        v
    });
    if !terms.is_empty() {
        bx.append(&label(it.kind.tag(), &["palette-tag"]));
    }
    if let Some(k) = &it.key {
        let caps = hbox(4, &["caps"]);
        caps.set_valign(gtk::Align::Center);
        for part in k.split('+') {
            caps.append(&label(part, &["keycap"]));
        }
        bx.append(&caps);
    }
    let row = gtk::ListBoxRow::new();
    row.set_focusable(false);
    row.set_child(Some(&bx));
    class(&row, "sensor", it.kind == Kind::Sensor);
    describe(&row, it, &value.as_ref().map(|v| v.text().to_string()).unwrap_or_default());
    (row, value)
}

fn perform(app: &Rc<App>, act: &Act) {
    match act {
        Act::Go(page) => app.go(page),
        Act::Settings(section) => app.open_settings(section),
        Act::Theme(theme) => {
            app.set(json!({ "theme": theme }));
        }
        Act::Sidebar => app.shell().sidebar.ctrl_b(),
        Act::Log => crate::logg_ui::toggle(app),
        Act::Shortcuts => crate::shortcuts::show_dialog(app),
        Act::Report => {
            // Valgene for rapporten står under toppfeltet, som Innstillinger dekker.
            app.shell().close_settings();
            let bar = &app.shell().topbar;
            // Knappen er skjult i et smalt vindu; da henger valgene under hele toppfeltet.
            let anchor = if bar.search.is_visible() { bar.search.upcast_ref::<gtk::Widget>() } else { bar.handle.upcast_ref() };
            crate::rapport_ui::save_popover(app, anchor);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rigg_core::disk::DiskSample;
    use rigg_core::model::{GpuSample, HwmonDevice, HwmonSensor, NetSample};

    const GPU: &str = "0000:1c:00.0";

    fn telemetry() -> Telemetry {
        let mut t = Telemetry::default();
        t.gpus.insert(
            GPU.into(),
            GpuSample { temp: Some(44.0), power: Some(38.5), vram_used: Some(1536.0), core_clock: Some(1500.0), fan: Some(35.0), fans: vec![Some(35.0), Some(36.0)], fan_rpm: vec![Some(1100.0), Some(1120.0)], ..Default::default() },
        );
        t.sys.cpu.load = Some(12.0);
        t.sys.cpu.temp = Some(38.0);
        t.sys.cpu.core_load = vec![Some(1.0), Some(2.0)];
        t.sys.mem.total_kb = Some(1000.0);
        t.sys.mem.used_kb = Some(400.0);
        t.sys.net.insert("wlo1".into(), NetSample { rx: Some(1000.0), tx: Some(50.0), wireless: true, ..Default::default() });
        t.sys.disks = vec![DiskSample { id: "ABC".into(), name: "sda".into(), model: "Samsung SSD".into(), temp: Some(31.0), read: Some(1e6), ..Default::default() }];
        let sensor = |id: &str, kind: &str, key: &str, label: &str, v: f64| HwmonSensor { id: id.into(), kind: kind.into(), key: key.into(), label: label.into(), value: Some(v), err: None };
        t.sys.hwmon = vec![
            HwmonDevice { name: "k10temp".into(), sensors: vec![sensor("hwmon0/temp2", "temp", "temp2", "Tdie", 38.0)], ..Default::default() },
            HwmonDevice { name: "nct6775".into(), sensors: vec![sensor("hwmon1/fan1", "fan", "fan1", "", 900.0)], ..Default::default() },
        ];
        t
    }

    fn items() -> Vec<Item> {
        let mut v = fixed_items(&Look { theme: "dark".into(), ..Default::default() });
        v.extend(sensor_items(&telemetry(), &|_| "RTX 2080".into()));
        v
    }

    fn acts(q: &str) -> Vec<Act> {
        let all = items();
        rank(&all, q).into_iter().map(|i| all[i].act.clone()).collect()
    }

    fn go(p: &str) -> Act {
        Act::Go(p.into())
    }

    fn sensor(k: &str) -> Act {
        Act::Go(sensor_route(k))
    }

    #[test]
    fn tomt_søk_viser_alle_sidene_handlingene_og_innstillingene_men_ikke_sensorene() {
        let all = items();
        let shown = rank(&all, "  ");
        assert_eq!(shown.iter().filter(|&&i| all[i].kind == Kind::Page).count(), PAGES.len());
        assert_eq!(shown.iter().filter(|&&i| all[i].kind == Kind::Settings).count(), SECTIONS.len());
        assert!(shown.iter().all(|&i| all[i].kind != Kind::Sensor));
        assert_eq!(all[shown[0]].act, go("oversikt"));
        // Gruppene står samlet, så hver overskrift kommer én gang.
        let mut kinds: Vec<Kind> = shown.iter().map(|&i| all[i].kind).collect();
        kinds.dedup();
        assert_eq!(kinds, [Kind::Page, Kind::Action, Kind::Settings]);
    }

    #[test]
    fn sidene_viser_tastene_som_virker() {
        let all = items();
        let key = |p: &str| all.iter().find(|i| i.act == go(p)).unwrap().key.clone();
        assert_eq!(key("oversikt").as_deref(), Some("1"));
        assert_eq!(key("lys").as_deref(), Some("0"));
        assert_eq!(key("oppgaver").as_deref(), Some("Ctrl+Shift+Esc"));
        assert_eq!(key("nettverk"), None);
    }

    #[test]
    fn navnet_går_foran_søkeordene() {
        for p in PAGES.iter() {
            assert_eq!(acts(p.title())[0], go(p.id), "{}", p.title());
        }
        for s in SECTIONS.iter() {
            assert!(acts((s.name)()).contains(&Act::Settings(s.id)), "{}", s.id);
        }
        assert_eq!(acts("watt")[0], go("wattmaler"));
        assert_eq!(acts("prosesser")[0], go("oppgaver"));
        assert_eq!(acts("varsler")[0], Act::Settings("logging"));
    }

    #[test]
    fn sensorene_finnes_på_det_de_måler() {
        let gpu = |f: &str| sensor(&SK::gpu(GPU, f));
        let temp = acts("temp");
        assert_eq!(temp[0], gpu("temp"));
        assert!(temp.contains(&sensor("cpu/temp")) && temp.contains(&sensor("disk/ABC/temp")));
        assert_eq!(acts("vram")[0], gpu("vramUsed"));
        let rpm = acts("rpm");
        assert!(rpm.contains(&gpu("fanRpm0")) && rpm.contains(&gpu("fanRpm1")) && rpm.contains(&sensor("hwmon/nct6775/fan1")), "{rpm:?}");
        assert!(acts("watt").contains(&gpu("power")));
        // Flere ord snevrer inn.
        let both = acts("gpu temp");
        assert!(both.contains(&gpu("temp")) && !both.contains(&sensor("cpu/temp")), "{both:?}");
    }

    #[test]
    fn hver_sensor_går_til_noe_som_finnes_og_står_én_gang() {
        let all = sensor_items(&telemetry(), &|_| "RTX 2080".into());
        let keys: Vec<&str> = all.iter().filter_map(|i| i.live.as_ref()).map(|l| l.0.as_str()).collect();
        // Samlefeltet for viftene og prosessorens egen hwmon-temperatur er ikke rader på Sensorer.
        assert!(!keys.contains(&SK::gpu(GPU, "fan").as_str()));
        assert!(!keys.contains(&"hwmon/k10temp/temp2"));
        let act = |k: &str| all.iter().find(|i| i.live.as_ref().is_some_and(|l| l.0 == k)).unwrap().act.clone();
        assert_eq!(act("net/rx"), go("nettverk"));
        assert_eq!(act("disk/read"), go("disker"));
        assert_eq!(act("cpu/thread/1/load"), go("prosessor"));
        assert_eq!(act("net/wlo1/rx"), sensor("net/wlo1/rx"));
        for i in &all {
            let Act::Go(to) = &i.act else { panic!("en sensor er alltid et sted å gå") };
            assert!(pages::def(to.split('?').next().unwrap()).is_some(), "{to}");
            assert!(!i.title.is_empty());
        }
    }

    #[test]
    fn verdiene_har_riktig_enhet() {
        assert_eq!(value_text(Unit::Temp, Some(44.0)), F::temp(Some(44.0), 0));
        assert_eq!(value_text(Unit::Rpm, Some(1100.0)), F::rpm(Some(1100.0)));
        assert_eq!(value_text(Unit::Watt, None), F::watt(None, 1));
        let all = sensor_items(&telemetry(), &|_| String::new());
        let unit = |k: &str| all.iter().find_map(|i| i.live.as_ref().filter(|l| l.0 == k)).unwrap().1;
        assert_eq!(unit("mem/used"), Unit::Gib);
        assert_eq!(unit("mem/usedPct"), Unit::Pct);
        assert_eq!(unit("hwmon/nct6775/fan1"), Unit::Rpm);
        assert_eq!(unit(&SK::gpu(GPU, "fan0")), Unit::Pct);
    }

    #[test]
    fn trådene_står_etter_de_samlede_verdiene() {
        let hits = acts("cpu");
        let load = hits.iter().position(|a| *a == sensor("cpu/load")).unwrap();
        // Trådene går til Prosessor, som siden selv (den står først).
        let thread = hits.iter().rposition(|a| *a == go("prosessor")).unwrap();
        assert!(load < thread, "{hits:?}");
    }

    #[test]
    fn aksenter_og_store_bokstaver_er_like() {
        assert_eq!(fold("Wattmåler  RØD æ"), "wattmaler rod ae");
        assert_eq!(fold("Größe Żółć"), "grosse zolc");
        assert_eq!(acts("WATTMALER")[0], go("wattmaler"));
        assert_eq!(acts("mørkt")[0], Act::Theme("dark"));
        assert_eq!(acts("morkt")[0], Act::Theme("dark"));
    }

    #[test]
    fn bokstaver_i_rekkefølge_er_reserven() {
        assert_eq!(acts("ovsk")[0], go("oversikt"));
        assert_eq!(acts("nttvrk")[0], go("nettverk"));
        assert!(fuzzy_score("gpu-temp", "gtmp") > fuzzy_score("gpu-last-tempo-p", "gtmp"));
        assert_eq!(fuzzy_score("oversikt", "ot"), None, "to bokstaver passer nesten alt");
        assert!(acts("xyzzy").is_empty());
        // Vanlige treff slipper ikke inn reserven.
        assert!(!acts("temp").contains(&Act::Theme("dark")));
    }

    #[test]
    fn handlingene_følger_tilstanden() {
        let find = |look: &Look, a: &Act| fixed_items(look).into_iter().find(|i| i.act == *a);
        let look = Look { theme: "dark".into(), ..Default::default() };
        assert_eq!(find(&look, &Act::Theme("dark")).unwrap().detail, "valgt nå");
        assert_eq!(find(&look, &Act::Theme("light")).unwrap().detail, "");
        let open = find(&look, &Act::Sidebar).unwrap().title;
        let shut = find(&Look { side_collapsed: true, ..look.clone() }, &Act::Sidebar).unwrap().title;
        assert_ne!(open, shut);
        assert!(find(&Look { narrow: true, ..look.clone() }, &Act::Sidebar).is_none(), "et smalt vindu har alltid ikonlist");
        assert_ne!(find(&look, &Act::Log).unwrap().title, find(&Look { logging: true, ..look.clone() }, &Act::Log).unwrap().title);
        assert_eq!(acts("eksport").iter().filter(|a| matches!(a, Act::Report | Act::Log | Act::Settings("data"))).count(), 4);
        assert_eq!(acts("snarvei")[0], Act::Shortcuts);
    }

    #[test]
    fn treffene_har_et_tak() {
        let mut t = telemetry();
        t.sys.cpu.core_load = vec![Some(1.0); 64];
        t.sys.cpu.core_mhz = vec![Some(3000.0); 64];
        let all = sensor_items(&t, &|_| String::new());
        assert_eq!(rank(&all, "cpu").len(), MAX_HITS);
    }
}
