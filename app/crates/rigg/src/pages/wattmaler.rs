//! Wattmåler: effekt og energi per komponent, med målte tall og estimater
//! tydelig adskilt (regnestykket står i `rigg_core::power`).
//!
//! - **Flisene:** målt effekt nå, målt energi i økten (teller mens appen er
//!   åpen, `watt.rs`), anslått effekt fra vegguttaket og anslått energi siden
//!   maskinen startet (oppetid × snitt).
//! - **Grafen:** målt effekt (NVML, og RAPL når Linux lar en vanlig bruker
//!   lese den) med tidsvinduet fra toppfeltet.
//! - **Energi:** målt energi i historikken (1 t, 24 t, 48 t) med måletiden,
//!   og anslått forbruk per døgn og per 30 døgn med strømpris.
//! - **Komponenter:** én tabell med kilden for hver rad.
//! - **Beregningsgrunnlag:** antakelsene bak estimatene, lagret i `ui.json`.
//!
//! Historikken hentes når siden vises og hvert minutt mens den vises.

use super::Page;
use crate::state::App;
use crate::widgets::chart::{self, ChartOpts, ChartPanel, ChartSet, Cols, PanelOpts, SeriesDef};
use crate::widgets::setrow::SetRow;
use crate::widgets::{Panel, button, class, hbox, label, set_text, vbox};
use gtk::prelude::*;
use rigg_core::fmt as F;
use rigg_core::power::{self, Basis, CpuSource, ExtraReason, Facts, HistorySummary, HistoryWindow, PARTS, Part, PowerSettings, Source};
use rigg_core::{tr, trf, trn};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Hvor ofte historikken hentes mens siden vises (s).
const HISTORY_POLL_S: u32 = 60;
/// Vinduene i Energi-panelet: (sekunder, punkter = én bøtte per punkt).
const HISTORY_WINDOWS: [(i64, usize); 3] = [(3600, 360), (86_400, 1440), (172_800, 2880)];

// ---------------------------------------------------------------- Kildemerket

/// Merket «Målt» / «Estimat» / «Ingen måling».
#[derive(Clone)]
struct SrcTag {
    root: gtk::Box,
    text: gtk::Label,
}

impl SrcTag {
    fn new() -> SrcTag {
        let root = hbox(0, &["tag", "wm-src"]);
        root.set_valign(gtk::Align::Center);
        root.set_halign(gtk::Align::Start);
        let text = gtk::Label::new(None);
        root.append(&text);
        SrcTag { root, text }
    }

    fn set(&self, src: Option<Source>, detail: Option<&str>) {
        let (t, kind) = match src {
            Some(Source::Measured) => (detail.map(|d| trf!("Målt · {kilde}", kilde = d)).unwrap_or_else(|| tr!("Målt").into()), "ok"),
            Some(Source::Estimated) => (tr!("Estimat").to_string(), "quiet"),
            _ => (tr!("Ingen måling").to_string(), "quiet"),
        };
        set_text(&self.text, &t);
        class(&self.root, "ok", kind == "ok");
        class(&self.root, "quiet", kind == "quiet");
        class(&self.root, "wm-none", src.is_none_or(|s| s == Source::Missing));
    }
}

// ---------------------------------------------------------------- Flisene

struct Tile {
    root: gtk::Box,
    value: gtk::Label,
    unit: gtk::Label,
    sub: gtk::Label,
    tag: SrcTag,
}

fn tile(name: &str, extra: Option<&gtk::Widget>) -> Tile {
    let root = vbox(2, &["tile", "wm-tile"]);
    let head = hbox(6, &["wm-tile-head"]);
    let nl = label(name, &["tile-label"]);
    nl.set_hexpand(true);
    // Brytes heller enn å kuttes (merket og knappen tar plass ved store skrifter).
    nl.set_wrap(true);
    nl.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    head.append(&nl);
    let tag = SrcTag::new();
    head.append(&tag.root);
    if let Some(e) = extra {
        head.append(e);
    }
    root.append(&head);
    let vrow = hbox(3, &[]);
    let value = label("–", &["tile-value", "num"]);
    let unit = label("", &["tile-unit"]);
    value.set_valign(gtk::Align::Baseline);
    unit.set_valign(gtk::Align::Baseline);
    vrow.append(&value);
    vrow.append(&unit);
    root.append(&vrow);
    let sub = label("", &["tile-sub", "num"]);
    // Brytes heller enn å kuttes (store skrifter, smale spalter).
    sub.set_wrap(true);
    sub.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    root.append(&sub);
    root.update_property(&[gtk::accessible::Property::Label(name)]);
    Tile { root, value, unit, sub, tag }
}

impl Tile {
    /// `text` er «182 W»: tallet og enheten deles ved det smale mellomrommet.
    fn show(&self, text: &str, sub: &str, tip: &str) {
        let (v, u) = text.split_once(F::NNBSP).unwrap_or((text, ""));
        set_text(&self.value, v);
        class(&self.value, "na", v == F::DASH);
        set_text(&self.unit, u);
        set_text(&self.sub, sub);
        if self.root.tooltip_text().as_deref() != Some(tip) {
            self.root.set_tooltip_text(Some(tip));
        }
    }
}

// ---------------------------------------------------------------- Tabellen

struct TableRow {
    name: gtk::Label,
    tag: SrcTag,
    tag_box: gtk::Box,
    cells: [gtk::Label; 4],
}

impl TableRow {
    fn new(name: &str, sum: bool) -> TableRow {
        let extra: &[&str] = if sum { &["wm-td", "wm-sum"] } else { &["wm-td"] };
        let n = label(name, &[extra, &["wm-name"]].concat());
        n.set_hexpand(true);
        n.set_wrap(true);
        let tag = SrcTag::new();
        let tag_box = hbox(0, &[extra, &["wm-c"]].concat());
        tag_box.append(&tag.root);
        let cells = [cell("–", &[extra, &["num"]].concat()), cell("–", &[extra, &["num"]].concat()), cell("–", &[extra, &["num"]].concat()), cell("–", &[extra, &["num", "muted"]].concat())];
        TableRow { name: n, tag, tag_box, cells }
    }

    fn attach(&self, g: &gtk::Grid, r: i32) {
        g.attach(&self.name, 0, r, 1, 1);
        g.attach(&self.tag_box, 1, r, 1, 1);
        for (c, l) in self.cells.iter().enumerate() {
            g.attach(l, c as i32 + 2, r, 1, 1);
        }
    }

    fn detach(&self, g: &gtk::Grid) {
        g.remove(&self.name);
        g.remove(&self.tag_box);
        for l in &self.cells {
            g.remove(l);
        }
    }
}

/// Hvorfor en målt hwmon-sensor står utenfor summen (verktøytipset).
fn extra_tip(r: ExtraReason) -> &'static str {
    match r {
        ExtraReason::RaplUsed => tr!("Prosessorsensor i hwmon. RAPL gir allerede prosessoren, så denne telles ikke i summen."),
        ExtraReason::Gpu => tr!("Skjermkortsensor i hwmon. Skjermkortet måles via NVML, så denne telles ikke i summen."),
        ExtraReason::Psu => tr!("Sensor for hele strømforsyningen. Den dekker komponentene over og telles ikke i summen, så ingenting telles dobbelt."),
        ExtraReason::Other => tr!("Annen effektsensor i hwmon. Den kan overlappe anslaget for hovedkort og vifter og telles ikke i summen."),
    }
}

/// Navnet på en komponent i tabellen.
fn part_name(p: Part) -> &'static str {
    match p {
        Part::Gpu => tr!("Skjermkort"),
        Part::Cpu => tr!("Prosessor"),
        Part::Ram => tr!("Minne"),
        Part::Disks => tr!("Disker"),
        Part::Board => tr!("Hovedkort og vifter"),
        Part::PsuLoss => tr!("Tap i strømforsyningen"),
    }
}

/// W med én desimal under 10 W.
fn watt(v: Option<f64>) -> String {
    F::watt(v, if v.is_some_and(|v| v.abs() < 10.0) { 1 } else { 0 })
}

/// Tid uten hull: «45 s», ellers som oppetiden («3 t 12 min»).
fn span(sec: f64) -> String {
    if sec < 60.0 { F::with_unit(F::num(Some(sec.max(0.0).floor()), 0), "s") } else { F::uptime(Some(sec)) }
}

fn cell(text: &str, classes: &[&str]) -> gtk::Label {
    let l = label(text, classes);
    l.add_css_class("wm-c");
    l.set_xalign(1.0);
    l.set_halign(gtk::Align::Fill);
    l
}

// ---------------------------------------------------------------- Antakelsene

/// Feltene i Beregningsgrunnlag: (JSON-navn, tittel, enhet, desimaler, steg).
type FieldDef = (&'static str, fn() -> &'static str, &'static str, u32, f64);

const FIELDS: [FieldDef; 9] = [
    ("cpuTdpW", || tr!("Prosessor, TDP"), "W", 0, 1.0),
    ("cpuIdleW", || tr!("Prosessor i hvile"), "W", 0, 1.0),
    ("ramWPer8gb", || tr!("Minne per 8\u{202f}GB"), "W", 1, 0.5),
    ("nvmeW", || tr!("Per NVMe-disk"), "W", 1, 0.5),
    ("ssdW", || tr!("Per SATA-SSD"), "W", 1, 0.5),
    ("hddW", || tr!("Per harddisk (HDD)"), "W", 1, 0.5),
    ("boardW", || tr!("Hovedkort og vifter"), "W", 0, 1.0),
    ("psuEfficiencyPct", || tr!("Virkningsgrad i strømforsyningen"), "%", 0, 1.0),
    ("pricePerKwh", || tr!("Strømpris per kWh"), "", 2, 0.05),
];

fn field_value(s: &PowerSettings, key: &str, spec_tdp: Option<f64>) -> f64 {
    match key {
        "cpuTdpW" => s.tdp(spec_tdp),
        "cpuIdleW" => s.idle(spec_tdp),
        "ramWPer8gb" => s.ram_w_per_8gb,
        "nvmeW" => s.nvme_w,
        "ssdW" => s.ssd_w,
        "hddW" => s.hdd_w,
        "boardW" => s.board_w,
        "psuEfficiencyPct" => s.psu_efficiency_pct,
        _ => s.price_per_kwh,
    }
}

struct Field {
    key: &'static str,
    spin: gtk::SpinButton,
    unit: gtk::Label,
    sub: gtk::Label,
}

// ---------------------------------------------------------------- Siden

/// En sumrad: nå, økten, snittet etter grunnlaget og kilden.
type SumRow<'a> = (Option<f64>, &'a power::Integrator, Option<f64>, Option<Source>);

/// Summene i historikken, regnet med de antakelsene som gjaldt sist.
type HistCache = Option<(PowerSettings, Facts, Option<f64>, Vec<(i64, HistorySummary)>)>;

struct State {
    app: Rc<App>,
    visible: Cell<bool>,
    tiles: [Tile; 4],
    rows: Vec<TableRow>,
    sums: [TableRow; 3],
    parts_grid: gtk::Grid,
    /// Målte hwmon-sensorer utenfor summen: (sensornøkkel, rad).
    extra_rows: RefCell<Vec<(String, TableRow)>>,
    hist_rows: Vec<[gtk::Label; 3]>,
    forecast: [(gtk::Label, gtk::Label); 2],
    forecast_note: gtk::Label,
    hist_note: gtk::Label,
    fields: Vec<Field>,
    currency: gtk::Entry,
    syncing: Cell<bool>,
    /// TDP fra modelltabellen da feltene sist ble fylt.
    synced_spec: Cell<Option<Option<f64>>>,
    notes: [gtk::Label; 3],
    /// Vinduene fra `get_history`, som rå bøtter.
    hist: RefCell<Vec<(i64, HistoryWindow)>>,
    hist_loading: Cell<u32>,
    hist_cache: RefCell<HistCache>,
    hist_timer: RefCell<Option<gtk::glib::SourceId>>,
    // Grafen
    set: Rc<ChartSet>,
    chart_slot: gtk::Box,
    chart: RefCell<Option<Rc<ChartPanel>>>,
    /// Nøklene grafen er bygd for.
    chart_keys: RefCell<Vec<String>>,
    /// `facts_gen` da vegganslaget i grafen sist ble regnet.
    chart_facts: Cell<u32>,
    window_dd: gtk::DropDown,
}

pub struct Wattmaler {
    root: gtk::Box,
    actions: gtk::Box,
    st: Rc<State>,
}

impl Page for Wattmaler {
    fn widget(&self) -> gtk::Widget {
        self.root.clone().upcast()
    }
    fn actions(&self) -> Option<gtk::Widget> {
        Some(self.actions.clone().upcast())
    }
    fn show(&self, _q: Option<&str>) {
        let st = &self.st;
        st.visible.set(true);
        st.set.set_visible(true);
        if !st.app.watt.borrow().facts_done {
            crate::watt::load_facts(&st.app);
        }
        st.rebuild_chart(false);
        st.sync_fields();
        st.load_history();
        if st.hist_timer.borrow().is_none() {
            let w = Rc::downgrade(st);
            *st.hist_timer.borrow_mut() = Some(gtk::glib::timeout_add_seconds_local(HISTORY_POLL_S, move || {
                let Some(s) = w.upgrade() else { return gtk::glib::ControlFlow::Break };
                s.load_history();
                gtk::glib::ControlFlow::Continue
            }));
        }
        st.refresh();
    }
    fn hide(&self) {
        self.st.visible.set(false);
        self.st.set.set_visible(false);
        if let Some(t) = self.st.hist_timer.borrow_mut().take() {
            t.remove();
        }
    }
}

/// Nøklene grafen og historikken trenger.
#[derive(Clone, Default, PartialEq)]
struct Keys {
    /// Valgt skjermkort (målt serie) og alle kortene (til anslaget).
    gpu: Option<String>,
    gpus: Vec<String>,
    /// RAPL-pakkene som gir verdier, og alle pakkene.
    rapl_live: Vec<String>,
    rapl: Vec<String>,
    /// CPU-sensorene i hwmon (målt prosessor når RAPL mangler).
    hwmon_cpu: Vec<String>,
}

fn keys(app: &App) -> Keys {
    let mut k = Keys { gpu: app.gpu_key("power"), ..Default::default() };
    k.gpus = app.data.borrow().gpus.iter().filter(|g| !g.id.is_empty()).map(|g| rigg_core::sensor_key::gpu(&g.id, "power")).collect();
    if let Some(t) = app.telemetry() {
        for z in t.sys.powercap.iter().filter(|z| z.is_package()) {
            let key = rigg_core::sensor_key::rapl(&z.id);
            if z.err.is_none() {
                k.rapl_live.push(key.clone());
            }
            k.rapl.push(key);
        }
        k.hwmon_cpu = power::hwmon_powers(&t.sys).into_iter().filter(|h| h.role == power::HwmonRole::Cpu).map(|h| h.key).collect();
    }
    k
}

impl Keys {
    fn signature(&self) -> Vec<String> {
        let mut v: Vec<String> = self.gpu.iter().cloned().collect();
        v.push("|".into());
        v.extend(self.gpus.iter().cloned());
        v.push("|".into());
        v.extend(self.rapl_live.iter().cloned());
        v.push("|".into());
        v.extend(self.rapl.iter().cloned());
        v.push("|".into());
        v.extend(self.hwmon_cpu.iter().cloned());
        v
    }
}

/// Vegganslaget i ett punkt med antakelsene og fakta som gjelder nå.
fn wall_point(app: &App, k: (usize, usize, usize), vals: &[Option<f64>]) -> Option<f64> {
    let (ng, nr, nh) = k;
    if vals.len() < ng + nr + nh + 1 {
        return None;
    }
    let t = app.telemetry()?;
    let facts = app.watt.try_borrow().ok().map(|m| m.facts(&t)).unwrap_or_default();
    let s = app.settings().power.clone();
    power::wall_estimate(&vals[..ng], &vals[ng..ng + nr], &vals[ng + nr..ng + nr + nh], vals[ng + nr + nh], t.sys.mem.total_kb, &facts, &s)
}

impl State {
    fn rebuild_chart(&self, force: bool) {
        let k = keys(&self.app);
        let sig = k.signature();
        if !force && self.chart.borrow().is_some() && *self.chart_keys.borrow() == sig {
            // Nye disktyper eller CPU-modell: regn anslaget i grafen på nytt.
            let facts_gen = self.app.watt.borrow().facts_gen;
            if self.chart_facts.replace(facts_gen) != facts_gen
                && let Some(p) = self.chart.borrow().as_ref()
            {
                p.view.load();
            }
            return;
        }
        self.chart_facts.set(self.app.watt.borrow().facts_gen);
        if let Some(old) = self.chart.borrow_mut().take() {
            self.set.remove(&old);
            self.chart_slot.remove(&old.root);
        }
        // Målt: heltrukne linjer. Anslaget: stiplet, uten fyll.
        let mut series: Vec<SeriesDef> = Vec::new();
        if let Some(g) = &k.gpu {
            series.push(SeriesDef::new(g, tr!("Skjermkort (NVML)"), "--c-power").fill());
        }
        if !k.rapl_live.is_empty() {
            for r in &k.rapl_live {
                series.push(SeriesDef::new(r, tr!("Prosessor (RAPL)"), "--c-load"));
            }
        } else if !k.hwmon_cpu.is_empty() {
            let mut cpu = SeriesDef::new("watt/cpu-hwmon", tr!("Prosessor (hwmon)"), "--c-load").derived(k.hwmon_cpu.clone(), |v| {
                let w: Vec<f64> = v.iter().flatten().copied().filter(|w| w.is_finite() && *w >= 0.0).collect();
                (!w.is_empty()).then(|| w.iter().sum())
            });
            cpu.dashed = false;
            series.push(cpu);
        }
        let measured = !series.is_empty();
        let mut inputs: Vec<String> = k.gpus.clone();
        inputs.extend(k.rapl.iter().cloned());
        inputs.extend(k.hwmon_cpu.iter().cloned());
        inputs.push("cpu/load".into());
        let split = (k.gpus.len(), k.rapl.len(), k.hwmon_cpu.len());
        let wa = Rc::downgrade(&self.app);
        series.push(SeriesDef::new("watt/vegg", tr!("Anslag fra vegguttaket (estimat)"), "--c-memctl").derived(inputs, move |v| wa.upgrade().and_then(|a| wall_point(&a, split, v))));
        let title = if measured { tr!("Effekt: målt og anslått") } else { tr!("Anslått fra vegguttaket") };
        let mut opts = ChartOpts::new(&self.app, || (0.0, 300.0));
        opts.unit = Rc::new(|| "W".into());
        opts.hard = chart::HARD_POS;
        opts.min_span = Rc::new(|| 40.0);
        let wa = Rc::downgrade(&self.app);
        opts.stopped = Rc::new(move || wa.upgrade().and_then(|a| chart::gpu_stopped(&a)));
        let win = self.app.settings().windows.wattmaler as i64;
        let p = ChartPanel::new(&self.app, PanelOpts { title: title.into(), series, window: win, chart: opts, sync: None, stats: true, now: true, extra: None, flat: false });
        p.chart.set_size_request(-1, 200);
        p.root.set_vexpand(true);
        let note = label(
            if measured {
                tr!("Heltrukket linje: målt. Stiplet linje: anslag fra vegguttaket, regnet med antakelsene under. Tallene øverst gjelder den første synlige linjen.")
            } else {
                tr!("Ingen sensor gir effekt. Den stiplede linjen er et anslag fra vegguttaket, regnet med antakelsene under.")
            },
            &["group-note", "wm-chart-note"],
        );
        note.set_wrap(true);
        p.root.append(&note);
        self.chart_slot.append(&p.root);
        self.set.add(&p);
        if self.visible.get() {
            self.set.set_visible(true);
        }
        *self.chart_keys.borrow_mut() = sig;
        *self.chart.borrow_mut() = Some(p);
    }


    fn load_history(self: &Rc<Self>) {
        if self.hist_loading.get() > 0 || !self.app.client.is_connected() {
            return;
        }
        let k = keys(&self.app);
        let (gpus, rapl, hw) = (k.gpus, k.rapl, k.hwmon_cpu);
        let mut keys: Vec<String> = gpus.iter().chain(rapl.iter()).chain(hw.iter()).take(rigg_core::history::MAX_KEYS - 1).cloned().collect();
        keys.push("cpu/load".into());
        self.hist_loading.set(HISTORY_WINDOWS.len() as u32);
        for (window, points) in HISTORY_WINDOWS {
            let w = Rc::downgrade(self);
            let (g, r, h) = (gpus.clone(), rapl.clone(), hw.clone());
            self.app.client.request("get_history", json!({"window": window, "keys": keys, "points": points}), move |res| {
                let Some(s) = w.upgrade() else { return };
                s.hist_loading.set(s.hist_loading.get().saturating_sub(1));
                if let Ok(v) = res {
                    let h = parse_history(&v, &g, &r, &h);
                    let mut list = s.hist.borrow_mut();
                    list.retain(|(w, _)| *w != window);
                    list.push((window, h));
                    list.sort_by_key(|(w, _)| *w);
                    drop(list);
                    *s.hist_cache.borrow_mut() = None;
                    s.refresh();
                }
            });
        }
    }

    /// Summene for historikken med antakelsene som gjelder nå.
    fn summaries(&self, s: &PowerSettings, facts: &Facts, mem: Option<f64>) -> Vec<(i64, HistorySummary)> {
        if let Some((ps, pf, pm, list)) = self.hist_cache.borrow().as_ref()
            && ps == s
            && pf == facts
            && *pm == mem
        {
            return list.clone();
        }
        let list: Vec<(i64, HistorySummary)> = self.hist.borrow().iter().map(|(w, h)| (*w, power::summarize_history(h, facts, s, mem))).collect();
        *self.hist_cache.borrow_mut() = Some((s.clone(), facts.clone(), mem, list.clone()));
        list
    }

    /// Feltene i Beregningsgrunnlag fra innstillingene (uten å lagre).
    fn sync_fields(&self) {
        let s = self.app.settings().power.clone();
        let (spec, cpu) = {
            let m = self.app.watt.borrow();
            (m.spec_tdp, m.cpu_name.clone())
        };
        self.synced_spec.set(Some(spec));
        self.syncing.set(true);
        for f in &self.fields {
            let v = field_value(&s, f.key, spec);
            if (f.spin.value() - v).abs() > 1e-9 {
                f.spin.set_value(v);
            }
            if f.key == "pricePerKwh" {
                let unit = if s.currency.is_empty() { "/kWh".to_string() } else { format!("{}/kWh", s.currency) };
                set_text(&f.unit, &unit);
            }
            let sub = match f.key {
                "cpuTdpW" if s.cpu_tdp_w.is_some() => tr!("Eget valg").to_string(),
                "cpuTdpW" => match (spec, cpu.as_deref()) {
                    (Some(t), Some(n)) => trf!("Automatisk: {verdi} for {modell}", verdi = F::watt(Some(t), 0), modell = n),
                    _ => trf!("Automatisk: {verdi} (modellen er ikke i tabellen)", verdi = F::watt(Some(power::FALLBACK_TDP_W), 0)),
                },
                "cpuIdleW" if s.cpu_idle_w.is_some() => tr!("Eget valg").to_string(),
                "cpuIdleW" => tr!("Automatisk: 15\u{202f}% av TDP").to_string(),
                _ => String::new(),
            };
            set_text(&f.sub, &sub);
            f.sub.set_visible(!sub.is_empty());
        }
        if self.currency.text() != s.currency {
            self.currency.set_text(&s.currency);
        }
        self.syncing.set(false);
    }

    fn refresh(&self) {
        if !self.visible.get() {
            return;
        }
        let app = &self.app;
        let s = app.settings().power.clone();
        let tel = app.telemetry();
        let connected = app.client.is_connected();
        let uptime = tel.as_ref().and_then(|t| t.sys.uptime);
        let mem = tel.as_ref().and_then(|t| t.sys.mem.total_kb);
        let rapl_root = tel.as_ref().is_some_and(|t| t.sys.cpu_package_root_only());
        let rapl_any = tel.as_ref().is_some_and(|t| t.sys.powercap.iter().any(|z| z.is_package()));
        let gpu_count = tel.as_ref().map(|t| t.gpus.values().filter(|g| g.power.is_some()).count()).unwrap_or(0);
        let m = app.watt.borrow();
        let cpu_src = m.reading.and_then(|r| r.cpu_src);
        let hwmon_chips: Vec<String> = {
            let mut c: Vec<String> = tel.as_ref().map(|t| power::hwmon_powers(&t.sys).into_iter().filter(|h| h.role == power::HwmonRole::Cpu).map(|h| h.chip).collect()).unwrap_or_default();
            c.dedup();
            c
        };
        let facts = tel.as_ref().map(|t| m.facts(t)).unwrap_or_default();
        let b = if connected { m.last.clone() } else { None };
        let sess = &m.session;
        let hist = self.summaries(&s, &facts, mem);
        let session_s = sess.wall.covered_ms() as f64 / 1000.0;
        let (basis, hsum) = power::pick_basis(uptime, session_s, &hist);
        let basis_text = match basis {
            Basis::History { window_s, covered_s } => trf!("snitt fra historikken ({vindu}, {tid} med data)", vindu = chart::window_label(window_s), tid = span(covered_s)),
            Basis::Session { covered_s } => trf!("snitt i økten ({tid})", tid = span(covered_s)),
        };
        // Snitt per komponent og for summene etter grunnlaget.
        let part_avg = |p: Part| -> Option<f64> {
            match hsum {
                Some(h) => h.part_avg_w[p.index()],
                None => sess.parts[p.index()].avg_w(),
            }
        };
        let measured_avg = match hsum {
            Some(h) => h.measured_avg_w(),
            None => sess.measured.avg_w(),
        };
        let wall_avg = match hsum {
            Some(h) => h.wall_avg_w,
            None => sess.wall.avg_w(),
        };
        let dc_avg = match hsum {
            // Et kort uten måling er ukjent i historikken, ikke 0 W; summen er det andre.
            Some(h) => {
                let v: Vec<f64> = PARTS.iter().filter(|p| **p != Part::PsuLoss).filter_map(|p| h.part_avg_w[p.index()]).collect();
                (!v.is_empty()).then(|| v.iter().sum())
            }
            None => sess.dc.avg_w(),
        };
        let up_wh = |avg: Option<f64>| -> Option<f64> { Some(power::energy_over(avg?, uptime?)) };

        // ---- Flisene ----
        let gpu_now = b.as_ref().and_then(|b| b.row(Part::Gpu).w);
        let cpu_row = b.as_ref().map(|b| *b.row(Part::Cpu));
        let cpu_measured = cpu_row.filter(|r| r.source == Source::Measured).and_then(|r| r.w);
        let mut parts: Vec<String> = Vec::new();
        if let Some(w) = gpu_now {
            parts.push(trf!("Skjermkort {verdi}", verdi = watt(Some(w))));
        }
        if let Some(w) = cpu_measured {
            parts.push(trf!("Prosessor {verdi}", verdi = watt(Some(w))));
        } else if rapl_root {
            parts.push(tr!("RAPL krever root").into());
        }
        if !m.extras.is_empty() {
            parts.push(trn!(m.extras.len(), "{antall} sensor utenfor summen", "{antall} sensorer utenfor summen", antall = m.extras.len()));
        }
        let measured_now = b.as_ref().and_then(|b| b.measured_w);
        let t0 = &self.tiles[0];
        t0.tag.set(Some(if measured_now.is_some() { Source::Measured } else { Source::Missing }), None);
        t0.show(
            &watt(measured_now),
            &if parts.is_empty() { tr!("Ingen sensor gir effekt").to_string() } else { parts.join(" · ") },
            tr!("Summen av det som er målt nå: skjermkortet fra NVML og prosessoren fra RAPL når Linux lar en vanlig bruker lese den, ellers fra en CPU-sensor i hwmon. Andre hwmon-sensorer står for seg i tabellen."),
        );
        let t1 = &self.tiles[1];
        t1.tag.set(Some(if sess.measured.covered_ms() > 0 { Source::Measured } else { Source::Missing }), None);
        let covered = sess.measured.covered_ms() as f64 / 1000.0;
        let t1_sub = if covered > 0.0 {
            trf!("Telletid {tid} · snitt {snitt}", tid = span(covered), snitt = watt(sess.measured.avg_w()))
        } else {
            tr!("Teller når en sensor gir effekt").to_string()
        };
        let t1_tip = match (sess.started, sess.measured.min_w(), sess.measured.max_w()) {
            (Some(t), Some(lo), Some(hi)) => trf!(
                "Målt energi siden {tid}, med trapesregelen over faktisk tid mellom prøvene. Hull over 10\u{202f}s (dvale, lukket tjeneste) telles ikke.\nLaveste {min} · høyeste {maks}",
                tid = F::since(crate::app::local_time(t), crate::app::local_now()),
                min = watt(Some(lo)),
                maks = watt(Some(hi))
            ),
            _ => tr!("Målt energi mens appen er åpen. Hull over 10\u{202f}s (dvale, lukket tjeneste) telles ikke.").to_string(),
        };
        t1.show(&if covered > 0.0 { power::energy(Some(sess.measured.energy_wh())) } else { F::DASH.into() }, &t1_sub, &t1_tip);
        let t2 = &self.tiles[2];
        t2.tag.set(b.as_ref().map(|_| Source::Estimated), None);
        t2.show(
            &watt(b.as_ref().map(|b| b.wall_w)),
            &b.as_ref().map(|b| trf!("Internt {dc} · virkningsgrad {pst}", dc = watt(Some(b.dc_w)), pst = F::pct(Some(s.psu_efficiency_pct), 0))).unwrap_or_default(),
            tr!("Ingen måling fra stikkontakten: internt forbruk (målt og estimert) delt på virkningsgraden. En strømmåler i stikkontakten gir det sanne tallet."),
        );
        let t3 = &self.tiles[3];
        let up_total = up_wh(wall_avg);
        t3.tag.set(up_total.map(|_| Source::Estimated), None);
        let cost = up_total.and_then(|wh| power::cost(wh, s.price_per_kwh));
        let t3_sub = match (uptime, cost) {
            (Some(u), Some(c)) => trf!("Oppetid {tid} · ≈ {kost}", tid = F::uptime(Some(u)), kost = power::money(Some(c), &s.currency)),
            (Some(u), None) => trf!("Oppetid {tid}", tid = F::uptime(Some(u))),
            _ => String::new(),
        };
        t3.show(&power::energy(up_total), &t3_sub, &trf!("Anslag: maskinens oppetid × {grunnlag}, fra vegguttaket.", grunnlag = basis_text));

        // ---- Komponentene ----
        for (row, p) in self.rows.iter().zip(PARTS) {
            let r = b.as_ref().map(|b| *b.row(p));
            let src = r.map(|r| r.source).or(sess.sources[p.index()]);
            let detail = match p {
                Part::Gpu => Some("NVML"),
                Part::Cpu if cpu_src == Some(CpuSource::Hwmon) => Some("hwmon"),
                Part::Cpu => Some("RAPL"),
                _ => None,
            };
            row.tag.set(src, detail);
            let integ = &sess.parts[p.index()];
            let has_sess = integ.covered_ms() > 0;
            set_text(&row.cells[0], &watt(r.and_then(|r| r.w)));
            set_text(&row.cells[1], &if has_sess { watt(integ.avg_w()) } else { F::DASH.into() });
            set_text(&row.cells[2], &if has_sess { power::energy(Some(integ.energy_wh())) } else { F::DASH.into() });
            set_text(&row.cells[3], &power::energy(up_wh(part_avg(p))));
            let name = match p {
                Part::Gpu if gpu_count > 1 => trf!("Skjermkort ({antall})", antall = gpu_count),
                _ => part_name(p).to_string(),
            };
            set_text(&row.name, &name);
            let tip = match (p, cpu_src) {
                (Part::Cpu, Some(CpuSource::Hwmon)) if r.is_some_and(|r| r.source == Source::Measured) => {
                    trf!("Målt av en CPU-sensor i hwmon ({brikke}). Brukes fordi RAPL ikke gir prosessoren.", brikke = hwmon_chips.join(", "))
                }
                _ => self.row_tip(p, r.map(|r| r.source), &s, &facts, tel.as_ref().and_then(|t| t.sys.cpu.load), rapl_root, rapl_any),
            };
            if row.name.tooltip_text().as_deref() != Some(tip.as_str()) {
                row.name.set_tooltip_text(Some(&tip));
            }
        }
        self.update_extras(&m.extras, sess);
        let sums: [SumRow; 3] = [
            (measured_now, &sess.measured, measured_avg, Some(if measured_now.is_some() || sess.measured.covered_ms() > 0 { Source::Measured } else { Source::Missing })),
            (b.as_ref().map(|b| b.dc_w), &sess.dc, dc_avg, b.as_ref().map(|_| Source::Estimated)),
            (b.as_ref().map(|b| b.wall_w), &sess.wall, wall_avg, b.as_ref().map(|_| Source::Estimated)),
        ];
        for (row, (now, integ, avg, src)) in self.sums.iter().zip(sums) {
            row.tag.set(src, None);
            let has = integ.covered_ms() > 0;
            set_text(&row.cells[0], &watt(now));
            set_text(&row.cells[1], &if has { watt(integ.avg_w()) } else { F::DASH.into() });
            set_text(&row.cells[2], &if has { power::energy(Some(integ.energy_wh())) } else { F::DASH.into() });
            set_text(&row.cells[3], &power::energy(up_wh(avg)));
        }

        // ---- Energi: historikken og prognosen ----
        for (cells, (window, _)) in self.hist_rows.iter().zip(HISTORY_WINDOWS) {
            let h = hist.iter().find(|(w, _)| *w == window).map(|(_, h)| h);
            let has = h.is_some_and(|h| h.measured_s > 0.0);
            set_text(&cells[0], &if has { power::energy(h.map(|h| h.measured_wh)) } else { F::DASH.into() });
            set_text(&cells[1], &if has { watt(h.and_then(HistorySummary::measured_avg_w)) } else { F::DASH.into() });
            set_text(&cells[2], &h.map(|h| if h.measured_s > 0.0 { span(h.measured_s) } else { tr!("ingen måling").into() }).unwrap_or_else(|| F::DASH.into()));
        }
        let hist_note = if gpu_count == 0 && cpu_src.is_none() {
            tr!("Ingen komponent er målt nå. Historikken viser bare tid med en måling.")
        } else if cpu_src == Some(CpuSource::Rapl) {
            tr!("Bare målte komponenter: skjermkortet (NVML) og prosessorpakken (RAPL). Måletiden er tiden tjenesten tok opp i vinduet.")
        } else if cpu_src == Some(CpuSource::Hwmon) {
            tr!("Bare målte komponenter: skjermkortet (NVML) og prosessoren (hwmon). Måletiden er tiden tjenesten tok opp i vinduet.")
        } else {
            tr!("Bare målt skjermkort (NVML). Måletiden er tiden tjenesten tok opp i vinduet; med «Fortsett i bakgrunnen» av mangler tiden appen var lukket.")
        };
        set_text(&self.hist_note, hist_note);
        for ((kwh_l, cost_l), f) in self.forecast.iter().zip([power::per_day_kwh as fn(f64) -> f64, power::per_month_kwh]) {
            let kwh = wall_avg.map(f);
            set_text(kwh_l, &kwh.map(|k| power::energy(Some(k * 1000.0))).unwrap_or_else(|| F::DASH.into()));
            let c = kwh.and_then(|k| power::cost(k * 1000.0, s.price_per_kwh));
            set_text(cost_l, &c.map(|c| power::money(Some(c), &s.currency)).unwrap_or_else(|| F::DASH.into()));
        }
        let fnote = if wall_avg.is_some() { trf!("Anslag fra vegguttaket med {grunnlag}.", grunnlag = basis_text) } else { tr!("Anslaget kommer når økten eller historikken har data.").to_string() };
        set_text(&self.forecast_note, &fnote);

        // ---- Forklaringen ----
        let measured_txt = if cpu_measured.is_some() && cpu_src == Some(CpuSource::Hwmon) {
            tr!("Målt: skjermkortet fra NVML og prosessoren fra en CPU-sensor i hwmon. Estimat: minne, disker, hovedkort og vifter og tapet i strømforsyningen, regnet fra antakelsene over.")
        } else if cpu_measured.is_some() {
            tr!("Målt: skjermkortet fra NVML og prosessorpakken fra RAPL. Estimat: minne, disker, hovedkort og vifter og tapet i strømforsyningen, regnet fra antakelsene over.")
        } else {
            tr!("Målt: skjermkortet fra NVML. Estimat: prosessoren (skalert med målt CPU-last), minne, disker, hovedkort og vifter og tapet i strømforsyningen, regnet fra antakelsene over.")
        };
        set_text(&self.notes[0], measured_txt);
        let rapl_txt = if rapl_root && cpu_src == Some(CpuSource::Hwmon) {
            tr!("Prosessoren har en energiteller (RAPL), men Linux lar bare root lese den. Prosessoren måles derfor med CPU-sensoren i hwmon. Appen ber ikke om økte rettigheter for dette.")
        } else if cpu_src == Some(CpuSource::Hwmon) {
            ""
        } else if rapl_root {
            tr!("Prosessoren har en energiteller (RAPL), men Linux lar bare root lese den. Derfor estimeres prosessoren fra lasten. Appen ber ikke om økte rettigheter for dette.")
        } else if !rapl_any {
            tr!("Fant ingen energiteller (RAPL) for prosessoren. Den estimeres fra lasten.")
        } else {
            ""
        };
        set_text(&self.notes[1], rapl_txt);
        self.notes[1].set_visible(!rapl_txt.is_empty());
        set_text(&self.notes[2], tr!("Estimatene er ikke målinger. Juster antakelsene etter maskinen din, eller bruk en strømmåler i stikkontakten for det sanne tallet."));
        let spec = m.spec_tdp;
        drop(m);
        if self.synced_spec.get() != Some(spec) {
            self.sync_fields();
        }
        self.rebuild_chart(false);
    }

    /// Radene for målte hwmon-sensorer utenfor summen, mellom komponentene og
    /// summene. Bygges på nytt bare når settet av sensorer endres.
    fn update_extras(&self, extras: &[power::Extra], sess: &power::Session) {
        let want: Vec<String> = extras.iter().map(|e| e.sensor.key.clone()).collect();
        let have: Vec<String> = self.extra_rows.borrow().iter().map(|(k, _)| k.clone()).collect();
        if want != have {
            let g = &self.parts_grid;
            for (_, r) in self.extra_rows.borrow().iter() {
                r.detach(g);
            }
            for r in &self.sums {
                r.detach(g);
            }
            let base = PARTS.len() as i32 + 1;
            let rows: Vec<(String, TableRow)> = extras.iter().map(|e| (e.sensor.key.clone(), TableRow::new("", false))).collect();
            for (i, (_, r)) in rows.iter().enumerate() {
                r.attach(g, base + i as i32);
            }
            for (i, r) in self.sums.iter().enumerate() {
                r.attach(g, base + rows.len() as i32 + i as i32);
            }
            *self.extra_rows.borrow_mut() = rows;
        }
        for (e, (_, row)) in extras.iter().zip(self.extra_rows.borrow().iter()) {
            let name = trf!(
                "{enhet} · {sensor} (ikke i summen)",
                enhet = rigg_core::sensormeta::device_name(&e.sensor.chip),
                sensor = e.sensor.label
            );
            set_text(&row.name, &name);
            let tip = format!("{}\n{}", extra_tip(e.reason), e.sensor.key);
            if row.name.tooltip_text().as_deref() != Some(tip.as_str()) {
                row.name.set_tooltip_text(Some(&tip));
            }
            row.tag.set(Some(Source::Measured), Some("hwmon"));
            let integ = sess.extras.get(&e.sensor.key);
            let has = integ.is_some_and(|i| i.covered_ms() > 0);
            set_text(&row.cells[0], &watt(Some(e.sensor.w)));
            set_text(&row.cells[1], &if has { watt(integ.and_then(|i| i.avg_w())) } else { F::DASH.into() });
            set_text(&row.cells[2], &if has { power::energy(integ.map(|i| i.energy_wh())) } else { F::DASH.into() });
            set_text(&row.cells[3], F::DASH);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn row_tip(&self, p: Part, src: Option<Source>, s: &PowerSettings, facts: &Facts, load: Option<f64>, rapl_root: bool, rapl_any: bool) -> String {
        match p {
            Part::Gpu if src == Some(Source::Measured) => tr!("Målt av driveren (NVML): snitt fra energitelleren mellom prøvene.").into(),
            Part::Gpu => tr!("Ingen måling: tjenesten leser ikke noe NVIDIA-kort nå. Andre skjermkort er ikke med.").into(),
            Part::Cpu if src == Some(Source::Measured) => tr!("Målt av prosessoren (RAPL): pakken, fra energitelleren mellom prøvene.").into(),
            Part::Cpu => {
                let why = if rapl_root {
                    tr!("RAPL kan bare leses av root.")
                } else if rapl_any {
                    tr!("RAPL gir ingen verdi nå.")
                } else {
                    tr!("Fant ingen RAPL-teller.")
                };
                trf!(
                    "Estimat: {hvile} i hvile til {tdp} ved full last, skalert med målt CPU-last ({last}). {hvorfor}",
                    hvile = F::watt(Some(s.idle(facts.spec_tdp)), 0),
                    tdp = F::watt(Some(s.tdp(facts.spec_tdp)), 0),
                    last = F::pct(load, 0),
                    hvorfor = why
                )
            }
            Part::Ram => trf!("Estimat: {verdi} per 8\u{202f}GB minne.", verdi = F::watt(Some(s.ram_w_per_8gb), 1)),
            Part::Disks => {
                let n = |k: power::DiskKind| facts.disks.iter().filter(|d| **d == k).count();
                trf!(
                    "Estimat per disk i prøven: {nvme} NVMe, {ssd} SSD og {hdd} HDD.",
                    nvme = n(power::DiskKind::Nvme),
                    ssd = n(power::DiskKind::Ssd),
                    hdd = n(power::DiskKind::Hdd)
                )
            }
            Part::Board => tr!("Estimat: fast last for hovedkort, brikkesett, vifter og USB.").into(),
            Part::PsuLoss => trf!("Estimat: tapet med {pst} virkningsgrad (vegguttak − internt).", pst = F::pct(Some(s.psu_efficiency_pct), 0)),
        }
    }
}

/// Ett vindu fra `get_history`: kortene summert, og prosessoren fra RAPL
/// eller (i bøtter uten RAPL) CPU-sensorene i hwmon.
fn parse_history(v: &Value, gpus: &[String], rapl: &[String], hwmon_cpu: &[String]) -> HistoryWindow {
    let avg = |k: &str| -> Vec<Option<f64>> { v["series"][k]["avg"].as_array().map(|a| a.iter().map(Value::as_f64).collect()).unwrap_or_default() };
    let sum = |keys: &[String]| power::sum_series(&keys.iter().map(|k| avg(k)).collect::<Vec<_>>());
    let cpu_w = power::prefer_series(&sum(rapl), &sum(hwmon_cpu));
    HistoryWindow { step_s: v["step"].as_f64().unwrap_or(0.0), gpu_w: sum(gpus), cpu_w, cpu_load: avg("cpu/load") }
}

pub fn build(app: &Rc<App>) -> Box<dyn Page> {
    let root = vbox(8, &["page", "wm-page"]);

    // ---- Flisene ----
    let reset_btn = button(Some("rotate-ccw"), None, &["flat", "sm", "wm-reset"]);
    crate::widgets::tip(&reset_btn, tr!("Tilbakestill telleren"), None);
    reset_btn.update_property(&[gtk::accessible::Property::Label(tr!("Tilbakestill telleren"))]);
    let tiles = [
        tile(tr!("Målt effekt nå"), None),
        tile(tr!("Øktforbruk (målt)"), Some(reset_btn.upcast_ref())),
        tile(tr!("Anslått fra vegguttaket"), None),
        tile(tr!("Anslått siden oppstart"), None),
    ];
    let tiles_box = Cols::new(&[1.0; 4], 0, 0);
    tiles_box.add_css_class("tiles");
    tiles_box.add_css_class("wm-tiles");
    tiles_box.set_breaks(&[(1000, 2), (420, 1)]);
    tiles_box.set_bleed();
    for t in &tiles {
        tiles_box.append(&t.root);
    }
    root.append(&tiles_box);

    // ---- Grafen og energien ----
    let mid = Cols::new(&[3.0, 2.0], 8, 980);
    let chart_slot = vbox(0, &["wm-chart"]);
    mid.append(&chart_slot);
    let energy = Panel::new(tr!("Energi"));
    let eg = gtk::Grid::new();
    eg.add_css_class("wm-table");
    eg.set_column_spacing(0);
    let heads = [tr!("Vindu"), tr!("Målt energi"), tr!("Snitt"), tr!("Måletid")];
    for (i, h) in heads.iter().enumerate() {
        let l = if i == 0 { label(h, &["wm-th"]) } else { cell(h, &["wm-th"]) };
        l.set_wrap(true);
        eg.attach(&l, i as i32, 0, 1, 1);
    }
    let mut hist_rows = Vec::new();
    for (i, name) in [tr!("Siste time"), tr!("Siste 24\u{202f}t"), tr!("Siste 48\u{202f}t")].iter().enumerate() {
        let r = i as i32 + 1;
        let n = label(name, &["wm-td", "wm-name"]);
        n.set_hexpand(true);
        eg.attach(&n, 0, r, 1, 1);
        let cells = [cell("–", &["wm-td", "num"]), cell("–", &["wm-td", "num"]), cell("–", &["wm-td", "num", "muted"])];
        for (c, l) in cells.iter().enumerate() {
            eg.attach(l, c as i32 + 1, r, 1, 1);
        }
        hist_rows.push(cells);
    }
    energy.body.append(&eg);
    let hist_note = label("", &["group-note"]);
    hist_note.set_wrap(true);
    energy.body.append(&hist_note);
    let fg = gtk::Grid::new();
    fg.add_css_class("wm-table");
    fg.add_css_class("wm-forecast");
    fg.set_column_spacing(0);
    let fheads = [tr!("Anslått forbruk"), tr!("Energi"), tr!("Kostnad")];
    for (i, h) in fheads.iter().enumerate() {
        let l = if i == 0 { label(h, &["wm-th"]) } else { cell(h, &["wm-th"]) };
        l.set_wrap(true);
        fg.attach(&l, i as i32, 0, 1, 1);
    }
    let mut forecast = Vec::new();
    for (i, name) in [tr!("Per døgn"), tr!("Per 30 døgn")].iter().enumerate() {
        let r = i as i32 + 1;
        let n = label(name, &["wm-td", "wm-name"]);
        n.set_hexpand(true);
        fg.attach(&n, 0, r, 1, 1);
        let a = cell("–", &["wm-td", "num"]);
        let c = cell("–", &["wm-td", "num"]);
        fg.attach(&a, 1, r, 1, 1);
        fg.attach(&c, 2, r, 1, 1);
        forecast.push((a, c));
    }
    energy.body.append(&fg);
    let forecast_note = label("", &["group-note"]);
    forecast_note.set_wrap(true);
    energy.body.append(&forecast_note);
    mid.append(&energy.root);
    root.append(&mid);

    // ---- Komponentene ----
    let comp = Panel::new(tr!("Komponenter"));
    let g = gtk::Grid::new();
    g.add_css_class("wm-table");
    g.add_css_class("wm-parts");
    g.set_column_spacing(0);
    let heads = [tr!("Komponent"), tr!("Kilde"), tr!("Nå"), tr!("Snitt i økt"), tr!("Økt"), tr!("Oppetid (anslag)")];
    for (i, h) in heads.iter().enumerate() {
        let l = if i == 0 {
            label(h, &["wm-th"])
        } else if i == 1 {
            label(h, &["wm-th", "wm-c"])
        } else {
            cell(h, &["wm-th"])
        };
        l.set_wrap(true);
        if i == 5 {
            l.set_tooltip_text(Some(tr!("Anslag: snittet × maskinens oppetid")));
        }
        g.attach(&l, i as i32, 0, 1, 1);
    }
    let make_row = |g: &gtk::Grid, r: i32, name: &str, sum: bool| -> TableRow {
        let row = TableRow::new(name, sum);
        row.attach(g, r);
        row
    };
    let rows: Vec<TableRow> = PARTS.iter().enumerate().map(|(i, p)| make_row(&g, i as i32 + 1, part_name(*p), false)).collect();
    let base = PARTS.len() as i32 + 1;
    let sums = [make_row(&g, base, tr!("Sum målt"), true), make_row(&g, base + 1, tr!("Sum internt (DC)"), true), make_row(&g, base + 2, tr!("Sum fra vegguttaket"), true)];
    comp.body.append(&g);
    root.append(&comp.root);
    let parts_grid = g;

    // ---- Beregningsgrunnlag og strømpris ----
    let inputs = Panel::new(tr!("Beregningsgrunnlag og strømpris"));
    let reset_defaults = button(Some("rotate-ccw"), Some(tr!("Tilbakestill til standard")), &["flat", "sm"]);
    inputs.aside.append(&reset_defaults);
    let grid = Cols::new(&[1.0, 1.0, 1.0], 16, 0);
    grid.set_breaks(&[(1100, 2), (640, 1)]);
    grid.set_row_gap(0);
    grid.add_css_class("wm-fields");
    let mut fields = Vec::new();
    for (key, title, unit, digits, step) in FIELDS {
        let (lo, hi) = power::limits(key);
        let spin = gtk::SpinButton::with_range(lo, hi, step);
        spin.set_digits(digits);
        spin.set_numeric(true);
        spin.set_valign(gtk::Align::Center);
        spin.add_css_class("wm-spin");
        spin.update_property(&[gtk::accessible::Property::Label(title())]);
        let ul = label(unit, &["muted", "wm-unit"]);
        let ctrl = hbox(6, &[]);
        ctrl.append(&spin);
        ctrl.append(&ul);
        let text = vbox(0, &[]);
        text.set_valign(gtk::Align::Center);
        let tl = label(title(), &[]);
        tl.set_wrap(true);
        text.append(&tl);
        let sub = label("", &["dim", "wm-field-sub"]);
        sub.set_wrap(true);
        sub.set_visible(false);
        text.append(&sub);
        let row = SetRow::new(&text, &ctrl, false);
        row.add_css_class("wm-field");
        grid.append(&row);
        fields.push(Field { key, spin, unit: ul, sub });
    }
    let currency = gtk::Entry::new();
    currency.set_max_length(8);
    currency.set_width_chars(5);
    currency.set_max_width_chars(5);
    currency.set_halign(gtk::Align::Start);
    currency.add_css_class("wm-currency");
    currency.set_valign(gtk::Align::Center);
    currency.update_property(&[gtk::accessible::Property::Label(tr!("Valuta"))]);
    let ctext = label(tr!("Valuta"), &[]);
    let crow = SetRow::new(&ctext, &currency, false);
    crow.add_css_class("wm-field");
    grid.append(&crow);
    inputs.body.append(&grid);
    let notes = [label("", &["group-note"]), label("", &["group-note"]), label("", &["group-note"])];
    for n in &notes {
        n.set_wrap(true);
        inputs.body.append(n);
    }
    root.append(&inputs.root);

    // ---- Toppfeltet: tidsvindu for grafen ----
    let actions = hbox(4, &[]);
    let window_dd = {
        let a = app.clone();
        chart::window_dropdown(app.settings().windows.wattmaler as i64, tr!("Tidsvindu for grafen på Wattmåler"), move |sec| {
            a.set(json!({"windows": {"wattmaler": sec}}));
        })
    };
    actions.append(&window_dd);

    let st = Rc::new(State {
        app: app.clone(),
        visible: Cell::new(false),
        tiles,
        rows,
        sums,
        parts_grid,
        extra_rows: RefCell::new(Vec::new()),
        hist_rows,
        forecast: [forecast.remove(0), forecast.remove(0)],
        forecast_note,
        hist_note,
        fields,
        currency,
        syncing: Cell::new(false),
        synced_spec: Cell::new(None),
        notes,
        hist: RefCell::new(Vec::new()),
        hist_loading: Cell::new(0),
        hist_cache: RefCell::new(None),
        hist_timer: RefCell::new(None),
        set: ChartSet::new(app),
        chart_slot,
        chart: RefCell::new(None),
        chart_keys: RefCell::new(Vec::new()),
        chart_facts: Cell::new(0),
        window_dd,
    });

    // Lagrer et felt (ikke mens feltene fylles fra innstillingene).
    for f in &st.fields {
        let w = Rc::downgrade(&st);
        let key = f.key;
        f.spin.connect_value_changed(move |sp| {
            let Some(s) = w.upgrade() else { return };
            if s.syncing.get() {
                return;
            }
            s.app.set(json!({"power": {key: sp.value()}}));
        });
    }
    {
        let w = Rc::downgrade(&st);
        st.currency.connect_changed(move |e| {
            let Some(s) = w.upgrade() else { return };
            if s.syncing.get() || e.text().trim() == s.app.settings().power.currency {
                return;
            }
            s.app.set(json!({"power": {"currency": e.text().to_string()}}));
        });
    }
    {
        let w = Rc::downgrade(&st);
        reset_defaults.connect_clicked(move |_| {
            if let Some(s) = w.upgrade() {
                let d = serde_json::to_value(PowerSettings::default()).unwrap_or(Value::Null);
                s.app.set(json!({ "power": d }));
                s.app.toast(crate::toast::Toast::new(tr!("Antakelsene er tilbake til standard")).ms(2500));
            }
        });
    }
    {
        let w = Rc::downgrade(&st);
        reset_btn.connect_clicked(move |_| {
            if let Some(s) = w.upgrade() {
                crate::watt::reset(&s.app);
                s.refresh();
            }
        });
    }
    {
        let w = Rc::downgrade(&st);
        app.on_telemetry.connect(move |_| {
            if let Some(s) = w.upgrade() {
                s.refresh();
            }
        });
    }
    {
        let w = Rc::downgrade(&st);
        app.on_settings.connect(move |keys| {
            let Some(s) = w.upgrade() else { return };
            if keys.iter().any(|k| k == "windows") {
                let win = s.app.settings().windows.wattmaler as i64;
                chart::set_window_dropdown(&s.window_dd, win);
                if let Some(p) = s.chart.borrow().clone()
                    && p.view.window() != win
                {
                    p.set_window(win);
                }
            }
            if keys.iter().any(|k| k == "power") {
                s.sync_fields();
                // Vegganslaget i grafen regnes med de nye antakelsene.
                if let Some(p) = s.chart.borrow().clone() {
                    p.view.load();
                }
            }
            s.refresh();
        });
    }
    {
        let w = Rc::downgrade(&st);
        st.set.connect_gpu(move || {
            if let Some(s) = w.upgrade() {
                s.rebuild_chart(true);
            }
        });
    }
    {
        let w = Rc::downgrade(&st);
        app.on_conn.connect(move |c| {
            if let Some(s) = w.upgrade()
                && *c == crate::state::Conn::Connected
                && s.visible.get()
            {
                s.load_history();
            }
        });
    }
    Box::new(Wattmaler { root, actions, st })
}
