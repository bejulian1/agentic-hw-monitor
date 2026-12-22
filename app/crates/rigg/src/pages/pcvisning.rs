//! PC-visning: hele maskinen i 3D eller 2D. Den kan eksploderes, vris og
//! klikkes på, og oppsettet tilpasses av brukeren.
//!
//! - **Scenen:** `pc3d::PcView` (3D) eller `pc3d::flat::FlatPc` (2D). 3D er
//!   førstevalget; 2D overtar av seg selv når grafikken ikke kan tegne den.
//! - **Innsiden:** strømforsyningen, hovedkortet, prosessoren, minnet,
//!   skjermkortet, kjølingen og hver disk kan åpnes. Da er det smådelene inni
//!   som kan velges, og glideren skiller dem. Stien øverst går tilbake.
//! - **Detaljer:** delen som er valgt, med tall fra den samme prøven som
//!   resten av appen. Hver gruppe er merket «Målt», «Systeminfo», «Beregnet»
//!   eller «Brukeroppsett», så det alltid er klart hvor tallet kommer fra.
//!   «Forklaring» er allmenn kunnskap om delen, ikke lest fra maskinen.
//! - **Deler:** den samme utvelgelsen som liste, for tastatur og skjermleser.
//! - **Bygg PC-en:** trinnene maskinen settes sammen i, og én del alene
//!   (`pcvisning::guide`).
//! - **Termisk og luftstrøm:** delene med målt temperatur får farge etter den,
//!   resten er grått. Luftstrømmen følger kjølingen du har valgt og er
//!   skjematisk. Forklaringen i hjørnet skiller det målte fra det skjematiske.
//! - **Tilpass:** oppsettet i `ui.json › pcView` (`rigg_core::pcview`).
//!
//! 3D-visningen stopper når siden er skjult eller vinduet minimert, og alt på
//! grafikkortet frigjøres etter noen sekunder (`widgets::lease`). Kameraet, det
//! som er åpnet og valgt, og det siste bildet står til siden vises igjen.

pub(crate) mod guide;

use super::{Key, Page};
use crate::motion::Level;
use crate::pc3d::flat::{FlatPc, Look};
use crate::pc3d::parts::GROUPS;
use crate::pc3d::{self, Comp, Config, Fan, Fans, Found, Heat, Hide, LAYERS, Labels, PcView, Saved, Sub, Target, VIEWS};
use crate::state::{App, Data};
use crate::widgets::chart::Cols;
use crate::widgets::lease::{self, Lease};
use crate::widgets::setrow::SetRow;
use crate::widgets::{Icon, Panel, Seg, button, class, clear, hbox, label, popover, set_text, tip, vbox};
use gtk::prelude::*;
use gtk::{gdk, glib};
use rigg_core::disk::{self, Disk};
use rigg_core::fmt as F;
use rigg_core::model::{GpuSample, SysSample};
use rigg_core::pcview::{self, PcView as Setup};
use rigg_core::power::{Part, Source};
use rigg_core::{tr, trf, trn};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Under denne bredden står detaljene under scenen.
const STACK_BELOW: i32 = 900;
/// Plass til gruppeoverskrift og tre–fire deler når detaljene er lange.
const LIST_MIN: i32 = 140;
/// Trinnkortet trenger også plass. Behold lesbar detaljtekst og tre rader i listen.
const STEP_LIST_MIN: i32 = 96;

// ---------------------------------------------------------------- tallene

/// Hvor en opplysning kommer fra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Src {
    Measured,
    System,
    Computed,
    Setup,
}

impl Src {
    fn title(self) -> &'static str {
        match self {
            Src::Measured => tr!("Målt"),
            Src::System => tr!("Systeminfo"),
            Src::Computed => tr!("Beregnet"),
            Src::Setup => tr!("Brukeroppsett"),
        }
    }
    fn tip(self) -> &'static str {
        match self {
            Src::Measured => tr!("Lest fra en sensor i siste prøve."),
            Src::System => tr!("Lest fra operativsystemet på denne maskinen."),
            Src::Computed => tr!("Regnet ut fra målingene og antakelsene på Wattmåler."),
            Src::Setup => tr!("Satt av deg under Tilpass. Appen har ikke lest dette fra maskinen."),
        }
    }
}

/// Radene i detaljpanelet: gruppene i rekkefølge, hver med navn og verdi.
type Facts = Vec<(Src, Vec<(String, String)>)>;

/// Samler radene, og dropper grupper uten innhold.
#[derive(Default)]
struct Rows([Vec<(String, String)>; 4]);

impl Rows {
    fn add(&mut self, src: Src, name: &str, value: Option<String>) {
        if let Some(v) = value.filter(|v| !v.is_empty() && v != F::DASH) {
            self.0[src as usize].push((name.to_string(), v));
        }
    }
    fn done(self) -> Facts {
        [Src::Measured, Src::System, Src::Computed, Src::Setup].into_iter().zip(self.0).filter(|(_, r)| !r.is_empty()).collect()
    }
}

/// Radene om en disk. En smådel viser bare dem som gjelder den.
#[derive(Clone, Copy, PartialEq)]
enum Row {
    Temp,
    Speed,
    Name,
    Size,
    Link,
    Spin,
    Health,
    Wear,
}

fn st(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn join(parts: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let v: Vec<String> = parts.into_iter().flatten().filter(|s| !s.is_empty() && s != F::DASH).collect();
    (!v.is_empty()).then(|| v.join(" · "))
}

/// «SATA · 6,0 Gb/s» eller «NVMe · PCIe 3.0 ×4».
fn iface(d: &Disk) -> Option<String> {
    let bus = if d.bus.is_empty() { d.kind.clone() } else { d.bus.clone() };
    join([Some(bus), d.link.clone()])
}

/// Helsen etter SMART, med de viktigste grunnene.
fn health(d: &Disk) -> String {
    let mut why = disk::health(&d.kind, &d.smart).reasons;
    if why.is_empty() {
        why = d.health.reasons.clone();
    }
    why.truncate(2);
    join([Some(d.health.level.text().to_string()), Some(why.join(" · "))]).unwrap_or_default()
}

fn cooler_name(id: &str) -> &'static str {
    match id {
        "air" => tr!("Luftkjøler"),
        "aio-single" => tr!("AIO, én vifterad"),
        _ => tr!("AIO, push-pull"),
    }
}

fn form_name(id: &str) -> &'static str {
    match id {
        "matx" => "mATX",
        "itx" => "Mini-ITX",
        _ => "ATX",
    }
}

fn place_name(id: &str) -> &'static str {
    match id {
        "front" => tr!("Front"),
        "rear" => tr!("Bak"),
        _ => tr!("Topp"),
    }
}

fn color_name(id: &str) -> &'static str {
    match id {
        "black" => tr!("Svart"),
        "white" => tr!("Hvit"),
        _ => tr!("Grafitt"),
    }
}

fn light_name(id: &str) -> &'static str {
    match id {
        "off" => tr!("Av"),
        "rgb" => tr!("Følg RGB-lys"),
        "accent" => tr!("Aksentfargen"),
        _ => tr!("Hvit"),
    }
}

fn pcb_name(id: &str) -> &'static str {
    if id == "green" { tr!("Grønn") } else { tr!("Svart") }
}

fn preset_name(id: &str) -> &'static str {
    match id {
        "air" => tr!("Luftkjølt tårn"),
        "matx" => tr!("Kompakt mATX"),
        "auto" => tr!("Auto fra denne PC-en"),
        _ => tr!("ATX · AIO push-pull"),
    }
}

// ---------------------------------------------------------------- kontroller

/// Nedtrekksliste med faste verdier.
struct Choice {
    dd: gtk::DropDown,
    vals: Vec<&'static str>,
}

impl Choice {
    fn new(opts: &[(&'static str, &'static str)], name: &str) -> Choice {
        let texts: Vec<&str> = opts.iter().map(|o| o.1).collect();
        let dd = gtk::DropDown::from_strings(&texts);
        dd.set_valign(gtk::Align::Center);
        dd.update_property(&[gtk::accessible::Property::Label(name)]);
        Choice { dd, vals: opts.iter().map(|o| o.0).collect() }
    }
    fn set(&self, v: &str) {
        if let Some(i) = self.vals.iter().position(|x| *x == v)
            && self.dd.selected() != i as u32
        {
            self.dd.set_selected(i as u32);
        }
    }
    fn connect(&self, f: impl Fn(&str) + 'static) {
        let vals = self.vals.clone();
        self.dd.connect_selected_notify(move |d| {
            if let Some(v) = vals.get(d.selected() as usize) {
                f(v);
            }
        });
    }
}

fn spin(lo: f64, hi: f64, step: f64, name: &str) -> gtk::SpinButton {
    let s = gtk::SpinButton::with_range(lo, hi, step);
    s.set_numeric(true);
    s.set_valign(gtk::Align::Center);
    s.add_css_class("pc-spin");
    s.update_property(&[gtk::accessible::Property::Label(name)]);
    s
}

/// En fargeprøve foran teksten i en segmentknapp.
fn swatch(seg: &Seg, value: &str, text: &str, class: &str) {
    let Some(b) = seg.button(value) else { return };
    let row = hbox(5, &[]);
    let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    dot.add_css_class("pc-swatch");
    dot.add_css_class(class);
    dot.set_valign(gtk::Align::Center);
    row.append(&dot);
    row.append(&label(text, &[]));
    b.set_child(Some(&row));
    b.update_property(&[gtk::accessible::Property::Label(text)]);
}

/// Svart/Grønn PCB. Står både under scenen og i Tilpass.
fn pcb_seg() -> Seg {
    let seg = Seg::new(&[("black", tr!("Svart")), ("green", tr!("Grønn"))], "black", tr!("Farge på kretskortene")).small();
    swatch(&seg, "black", tr!("Svart"), "black");
    swatch(&seg, "green", tr!("Grønn"), "green");
    seg
}

fn field(list: &gtk::Box, name: &str, ctrl: &impl IsA<gtk::Widget>) -> SetRow {
    let t = label(name, &[]);
    t.set_wrap(true);
    t.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    t.set_valign(gtk::Align::Center);
    let r = SetRow::new(&t, ctrl, false);
    r.add_css_class("pc-field");
    list.append(&r);
    r
}

fn heading(list: &gtk::Box, text: &str) {
    let l = label(text, &["pc-group"]);
    l.set_accessible_role(gtk::AccessibleRole::Heading);
    list.append(&l);
}

struct Form {
    root: gtk::Box,
    presets: Vec<(&'static str, gtk::ToggleButton)>,
    form: Seg,
    ram: Seg,
    cooler: Choice,
    radiator: Seg,
    radiator_row: SetRow,
    place: Seg,
    place_row: SetRow,
    gpu: Choice,
    psu_name: gtk::Entry,
    psu_pick: gtk::Button,
    psu_w: gtk::SpinButton,
    shroud: gtk::Switch,
    disks: Seg,
    counts: [gtk::SpinButton; 3],
    count_rows: [SetRow; 3],
    color: Seg,
    pcb: Seg,
    light: Choice,
    notes: gtk::Label,
    reset: gtk::Button,
}

fn build_form() -> Form {
    let root = vbox(0, &["pc-form"]);
    let flow = gtk::FlowBox::new();
    flow.set_selection_mode(gtk::SelectionMode::None);
    flow.set_homogeneous(true);
    flow.set_min_children_per_line(1);
    flow.set_max_children_per_line(2);
    flow.set_column_spacing(4);
    flow.set_row_spacing(4);
    flow.add_css_class("pc-presets");
    let mut presets = Vec::new();
    for id in pcview::PRESETS {
        let b = gtk::ToggleButton::new();
        let t = label(preset_name(id), &[]);
        t.set_wrap(true);
        t.set_xalign(0.5);
        t.set_justify(gtk::Justification::Center);
        b.set_child(Some(&t));
        b.add_css_class("pc-preset");
        let i = gtk::FlowBoxChild::new();
        i.set_focusable(false);
        i.set_child(Some(&b));
        flow.insert(&i, -1);
        presets.push((id, b));
    }
    heading(&root, tr!("Profil"));
    root.append(&flow);

    heading(&root, tr!("Hovedkort og minne"));
    let form = Seg::new(&[("atx", "ATX"), ("matx", "mATX"), ("itx", "Mini-ITX")], "atx", tr!("Format")).small();
    field(&root, tr!("Format"), &form.root);
    let ram = Seg::new(&[("1", "1"), ("2", "2"), ("4", "4")], "4", tr!("RAM-brikker")).small();
    field(&root, tr!("RAM-brikker"), &ram.root);
    let pcb = pcb_seg();
    field(&root, tr!("Kretskort (PCB)"), &pcb.root);

    heading(&root, tr!("Kjøling"));
    let cooler = Choice::new(&["aio-push-pull", "aio-single", "air"].map(|c| (c, cooler_name(c))), tr!("Prosessorkjøler"));
    field(&root, tr!("Prosessorkjøler"), &cooler.dd);
    let radiator = Seg::new(&[("120", "120"), ("240", "240"), ("280", "280"), ("360", "360")], "360", tr!("Radiator (mm)")).small();
    let radiator_row = field(&root, tr!("Radiator (mm)"), &radiator.root);
    let place = Seg::new(&[("top", place_name("top")), ("front", place_name("front")), ("rear", place_name("rear"))], "top", tr!("Plassering")).small();
    let place_row = field(&root, tr!("Plassering"), &place.root);

    heading(&root, tr!("Skjermkort og strøm"));
    let gpu = Choice::new(&[("auto", tr!("Auto")), ("none", tr!("Ingen")), ("2", tr!("2 vifter")), ("3", tr!("3 vifter"))], tr!("Skjermkort"));
    field(&root, tr!("Skjermkort"), &gpu.dd);
    let psu_name = gtk::Entry::new();
    psu_name.set_max_length(pcview::PSU_NAME_MAX as i32);
    psu_name.set_width_chars(12);
    psu_name.set_max_width_chars(22);
    psu_name.set_hexpand(true);
    psu_name.set_placeholder_text(Some(tr!("Modellnavn")));
    psu_name.update_property(&[gtk::accessible::Property::Label(tr!("Strømforsyning, modellnavn"))]);
    let psu_pick = button(Some("chevron-down"), None, &["flat", "sm"]);
    tip(&psu_pick, tr!("Velg en kjent modell"), None);
    psu_pick.update_property(&[gtk::accessible::Property::Label(tr!("Velg en kjent modell"))]);
    let psu_box = hbox(2, &[]);
    psu_box.set_valign(gtk::Align::Center);
    psu_box.append(&psu_name);
    psu_box.append(&psu_pick);
    field(&root, tr!("Strømforsyning"), &psu_box);
    let psu_w = spin(f64::from(pcview::PSU_W.0), f64::from(pcview::PSU_W.1), 50.0, tr!("Nominell effekt"));
    let w_box = hbox(6, &[]);
    w_box.append(&psu_w);
    w_box.append(&label("W", &["muted"]));
    field(&root, tr!("Nominell effekt"), &w_box);
    let shroud = gtk::Switch::new();
    shroud.set_valign(gtk::Align::Center);
    shroud.update_property(&[gtk::accessible::Property::Label(tr!("PSU-deksel"))]);
    field(&root, tr!("PSU-deksel"), &shroud);

    heading(&root, tr!("Lagring"));
    let disks = Seg::new(&[("auto", tr!("Auto")), ("manual", tr!("Manuelt"))], "auto", tr!("Disker")).small();
    field(&root, tr!("Disker"), &disks.root);
    let names = ["NVMe (M.2)", tr!("2,5\" SSD"), tr!("3,5\" harddisk")];
    let counts: [gtk::SpinButton; 3] = std::array::from_fn(|i| spin(0.0, f64::from(pcview::DISK_MAX[i]), 1.0, names[i]));
    let count_rows: [SetRow; 3] = std::array::from_fn(|i| field(&root, names[i], &counts[i]));

    heading(&root, tr!("Utseende"));
    let colors = ["graphite", "black", "white"].map(|c| (c, color_name(c)));
    let color = Seg::new(&colors, "graphite", tr!("Kabinettfarge")).small();
    field(&root, tr!("Kabinettfarge"), &color.root);
    let light = Choice::new(&["off", "white", "rgb", "accent"].map(|c| (c, light_name(c))), tr!("Aksentlys"));
    field(&root, tr!("Aksentlys"), &light.dd);

    let notes = label("", &["group-note"]);
    notes.set_wrap(true);
    root.append(&notes);
    let reset = button(Some("rotate-ccw"), Some(tr!("Tilbakestill til standard")), &["flat", "sm"]);
    reset.set_halign(gtk::Align::Start);
    root.append(&reset);
    Form {
        root,
        presets,
        form,
        ram,
        cooler,
        radiator,
        radiator_row,
        place,
        place_row,
        gpu,
        psu_name,
        psu_pick,
        psu_w,
        shroud,
        disks,
        counts,
        count_rows,
        color,
        pcb,
        light,
        notes,
        reset,
    }
}

// ---------------------------------------------------------------- siden

/// Forklaringen til fargene, i hjørnet av scenen.
struct Legend {
    root: gtk::Box,
    heat: gtk::Box,
    /// Gradene under rutene i skalaen.
    steps: Vec<gtk::Label>,
    /// Prosessor, skjermkort og disker: raden og tallet.
    rows: [(gtk::Box, gtk::Label); 3],
    none: gtk::Label,
    air: gtk::Box,
}

struct Ui {
    root: gtk::Box,
    outer: gtk::ScrolledWindow,
    stage: gtk::Overlay,
    stack: gtk::Stack,
    mode_seg: Seg,
    layer_seg: Seg,
    angle_seg: Seg,
    angle_slot: gtk::Widget,
    heat_seg: Seg,
    air_btn: gtk::ToggleButton,
    legend: Legend,
    corner: gtk::Box,
    reset_btn: gtk::Button,
    explode: gtk::Scale,
    explode_out: gtk::Label,
    pcb: Seg,
    caption: gtk::Label,
    keys: gtk::Label,
    loading: gtk::Label,
    note: gtk::Label,
    title: gtk::Label,
    crumbs: gtk::Box,
    layer_slot: gtk::Widget,
    explode_slot: gtk::Widget,
    back: gtk::Button,
    back_text: gtk::Label,
    tip_box: gtk::Box,
    tip_name: gtk::Label,
    tip_value: gtk::Label,
    guide: guide::Ui,
    custom_btn: gtk::ToggleButton,
    side: gtk::Stack,
    // Detaljer
    d_scroll: gtk::ScrolledWindow,
    d_icon: Icon,
    d_name: gtk::Label,
    d_group: gtk::Label,
    d_model: gtk::Label,
    d_why: gtk::Box,
    d_desc: gtk::Label,
    d_facts: gtk::Box,
    d_hint: gtk::Label,
    d_inside: gtk::Button,
    d_inside_text: gtk::Label,
    d_solo: gtk::Button,
    d_solo_text: gtk::Label,
    d_solo_icon: Icon,
    d_zoom: gtk::Button,
    d_zoom_text: gtk::Label,
    d_open: gtk::Button,
    d_open_text: gtk::Label,
    d_close: gtk::Button,
    // Deler
    parts_panel: gtk::Box,
    list: gtk::Box,
    list_scroll: gtk::ScrolledWindow,
    form_scroll: gtk::ScrolledWindow,
    form: Form,
}

struct ListRow {
    at: Target,
    btn: gtk::ToggleButton,
    value: gtk::Label,
}

/// En komponent som er åpnet: hva som var valgt før, og glideren for den.
#[derive(Clone, Copy)]
struct Depth {
    at: Target,
    from: Option<Target>,
    e: f64,
}

/// Radene som står i detaljpanelet: gruppene med navnene, og verdiene.
type FactRows = (Vec<(Src, Vec<String>)>, Vec<gtk::Label>);

struct Pc {
    app: Rc<App>,
    ui: Ui,
    flat: Rc<FlatPc>,
    view: RefCell<Option<Rc<PcView>>>,
    system: RefCell<Value>,
    /// Diskene i `system`, lest ut én gang: NVMe, SSD og harddisk.
    disks: RefCell<[Vec<Option<Rc<Disk>>>; 3]>,
    disk_count: Cell<Option<[usize; 3]>>,
    /// Temperaturene som står i scenen og forklaringen.
    heat: RefCell<Option<Heat>>,
    /// Viftene slik de er målt.
    fans: Cell<Fans>,
    /// Beskrivelsen skjermleseren har fått av 3D-visningen.
    described: RefCell<String>,
    loading_system: Cell<bool>,
    cfg: RefCell<Config>,
    labels: RefCell<Labels>,
    found: RefCell<Found>,
    rows: RefCell<Vec<ListRow>>,
    /// Formen på radene som står i detaljpanelet, og verdiene.
    facts: RefCell<FactRows>,
    selected: Cell<Option<Target>>,
    hover: Cell<Option<Target>>,
    /// Det som er åpnet, ytterst først (hovedkortet, så prosessoren).
    open: RefCell<Vec<Depth>>,
    guide: guide::State,
    explode: Cell<f64>,
    hide: Cell<Hide>,
    saved: Cell<Option<Saved>>,
    rgb: Cell<Option<[u8; 3]>>,
    gl_error: RefCell<Option<String>>,
    slow_warned: Cell<bool>,
    visible: Cell<bool>,
    away: Cell<bool>,
    ticking: Cell<bool>,
    last_us: Cell<i64>,
    quiet: Cell<bool>,
    lease: Rc<Lease>,
    name_save: RefCell<Option<glib::SourceId>>,
}

thread_local! {
    static CURRENT: RefCell<std::rc::Weak<Pc>> = const { RefCell::new(std::rc::Weak::new()) };
}

fn current() -> Option<Rc<Pc>> {
    CURRENT.with(|c| c.borrow().upgrade())
}

/// Setter laget, kamera og valgt del rett (skjermbilder).
pub(crate) fn debug_scene(view: &str, explode: f64, hide: Hide, part: Option<&str>, focus: bool) {
    let Some(p) = current() else { return };
    while p.opened().is_some() {
        p.back();
    }
    p.set_layer(explode, hide, true);
    if let Some(v) = p.view.borrow().clone() {
        v.set_view(view);
    }
    let c = part.and_then(debug_target);
    p.select(c);
    p.focus_on(c.filter(|_| focus));
}

/// «hdd:2» er den tredje harddisken.
fn debug_target(s: &str) -> Option<Target> {
    let (id, n) = s.split_once(':').unwrap_or((s, "0"));
    Some(Target::new(Comp::from_id(id)?, n.parse().ok()?))
}

/// Åpner en komponent og velger en smådel i den (skjermbilder).
pub(crate) fn debug_open(part: &str, explode: f64) {
    let (Some(p), Some(t)) = (current(), debug_target(part)) else { return };
    while p.opened().is_some() {
        p.back();
    }
    p.select(Some(t));
    p.open(t);
    p.set_inner(explode, true);
}

/// Smådelen som velges i det som er åpnet, eventuelt i nærbilde.
pub(crate) fn debug_sub(id: &str, focus: bool) {
    let Some(p) = current() else { return };
    let at = p.rows.borrow().iter().map(|r| r.at).find(|t| t.sub.is_some_and(|s| s.id() == id));
    p.select(at);
    p.focus_on(at.filter(|_| focus));
}

pub(crate) fn debug_view() -> Option<(String, bool)> {
    current()?.view.borrow().as_ref().map(|v| v.debug_state())
}

pub(crate) fn debug_custom(on: bool) {
    if let Some(p) = current() {
        p.ui.custom_btn.set_active(on);
    }
}

/// Samme treff skal gi samme plassering uansett hvor tipset sto sist.
pub(crate) fn debug_tip() {
    let p = current().unwrap();
    let t = &p.ui.tip_box;
    let (w, h) = (p.ui.stage.width(), p.ui.stage.height());
    for c in [Comp::Glass, Comp::Gpu] {
        for (x, y) in [(0.68, 0.68), (0.99, 0.99), (0.01, 0.01)] {
            let place = || {
                p.hovered(Some(c.into()), x * w as f32, y * h as f32);
                (t.margin_start(), t.margin_top())
            };
            let first = place();
            for _ in 0..4 {
                assert_eq!(place(), first, "Ustabil plassering ved samme treff ({c:?})");
            }
            let width = t.measure(gtk::Orientation::Horizontal, -1).1;
            assert!(width <= w && t.measure(gtk::Orientation::Vertical, width).1 <= h);
        }
    }
    p.hovered(None, 0.0, 0.0);
}

/// Sjekk at tegneflaten fremdeles får musehendelsene under forklaringen.
pub(crate) fn debug_legend() {
    let p = current().unwrap();
    let ui = &p.ui;
    let legend = &ui.legend.root;
    let r = legend.compute_bounds(&ui.stage).unwrap();
    let (x, y) = (r.x() + r.width() / 2.0, r.y() + r.height() / 2.0);
    let hit = ui.stage.pick(f64::from(x), f64::from(y), gtk::PickFlags::DEFAULT).unwrap();
    assert!(hit.is_ancestor(&ui.stack), "Forklaringen sperrer for modellen: {hit:?}");
    p.hovered(Some(Comp::Radiator.into()), x, y);
    assert!(legend.opacity() < 0.2);
    p.hovered(None, 0.0, 0.0);
    assert_eq!(legend.opacity(), 1.0);
}

/// Den siste prøven, uten å kopiere den.
fn sys_of(d: &Data) -> Option<&SysSample> {
    d.telemetry.as_ref().map(|t| &t.sys)
}

fn gpu_of(d: &Data) -> Option<&GpuSample> {
    d.telemetry.as_ref()?.gpus.get(d.gpu.as_ref()?)
}

/// Prøven til en disk.
fn sample_of<'a>(d: &'a Data, disk: &Disk) -> Option<&'a disk::DiskSample> {
    sys_of(d)?.disks.iter().find(|x| x.id == disk.id || x.name == disk.name)
}

/// Det laveste og det høyeste tallet: «38 °C» eller «31–44 °C».
fn span(temps: impl Iterator<Item = f64>) -> Option<String> {
    let (lo, hi) = temps.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), t| (a.min(t), b.max(t)));
    (lo <= hi).then(|| if lo == hi { F::temp(Some(hi), 0) } else { format!("{}–{}", F::temp_num(Some(lo), 0), F::temp(Some(hi), 0)) })
}

/// Hvorfor viftene i en del går eller står i modellen.
fn fan_hint(c: Comp, fans: &Fans, cfg: &Config, three: bool) -> Option<&'static str> {
    let slots = pc3d::spin::slots_of(c, cfg.mount);
    let n = if c == Comp::Gpu { usize::from(cfg.gpu_fans) } else { slots.len() };
    let mine: Vec<Fan> = slots.iter().take(n).map(|i| fans[*i]).collect();
    if mine.is_empty() {
        return None;
    }
    let any = |f: fn(&Fan) -> bool| mine.iter().any(f);
    Some(if three && mine.contains(&Fan::Unknown) {
        estimate_hint()
    } else if any(|f| matches!(f, Fan::Percent(p) if *p > 0.0)) {
        tr!("Turtallet er ikke oppgitt. Viften går etter prosenten, som en illustrasjon.")
    } else if any(|f| matches!(f, Fan::Rpm(v) if *v > 0.0)) {
        tr!("Viftene følger målt turtall, langsommere enn i virkeligheten.")
    } else if any(|f| *f != Fan::Unknown) {
        tr!("Viftene er målt til å stå stille.")
    } else {
        tr!("Appen vet ikke farten på disse viftene, så de står stille i modellen.")
    })
}

fn estimate_hint() -> &'static str {
    tr!("Vifter uten måling går med anslått fart i 3D. Farten følger temperaturen når den er kjent.")
}

struct Wrap(Rc<Pc>);

impl Page for Wrap {
    fn widget(&self) -> gtk::Widget {
        self.0.ui.root.clone().upcast()
    }
    fn scrolls(&self) -> bool {
        false
    }
    fn show(&self, _q: Option<&str>) {
        self.0.show();
    }
    fn hide(&self) {
        self.0.leave();
    }
    fn window_hidden(&self, hidden: bool) {
        if self.0.away.replace(hidden) == hidden {
            return;
        }
        self.0.set_running();
        if self.0.active() {
            self.0.live();
        }
    }
    fn on_key(&self, k: &Key) -> bool {
        self.0.key(k)
    }
}

fn chip(text: &str, classes: &[&str], h: gtk::Align, v: gtk::Align) -> gtk::Label {
    let l = label(text, &[&["stage-chip"], classes].concat());
    l.set_halign(h);
    l.set_valign(v);
    l.set_can_target(false);
    l
}

fn pair(name: Option<&str>, kids: &[&gtk::Widget]) -> gtk::Box {
    let b = hbox(6, &["pair"]);
    b.set_valign(gtk::Align::Center);
    if let Some(n) = name {
        b.append(&label(n, &["muted", "sm"]));
    }
    for k in kids {
        b.append(*k);
    }
    b
}

/// En rute i en av de fargene scenen tegner med.
fn heat_cell(color: [f32; 3], w: i32) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::new();
    a.set_content_width(w);
    a.set_content_height(8);
    a.set_valign(gtk::Align::Center);
    a.set_draw_func(move |_, cr, w, h| {
        let [r, g, b] = color.map(f64::from);
        cr.set_source_rgb(r, g, b);
        cr.rectangle(0.0, 0.0, f64::from(w), f64::from(h));
        let _ = cr.fill();
    });
    a
}

fn build_legend() -> Legend {
    let root = vbox(6, &["pc-legend"]);
    root.set_halign(gtk::Align::Start);
    root.set_can_target(false);
    root.set_visible(false);
    let heat = vbox(3, &[]);
    heat.append(&label(tr!("Målt temperatur"), &["bold"]));
    let scale = hbox(1, &["pc-scale"]);
    scale.set_homogeneous(true);
    let steps = pc3d::heat::STEPS
        .iter()
        .map(|t| {
            let c = vbox(1, &[]);
            c.append(&heat_cell(pc3d::heat::color(*t), 26));
            let l = label("", &["num"]);
            l.set_xalign(0.5);
            c.append(&l);
            scale.append(&c);
            l
        })
        .collect();
    heat.append(&scale);
    let rows = [tr!("Prosessor"), tr!("Skjermkort"), tr!("Disker")].map(|n| {
        let r = hbox(12, &[]);
        let k = label(n, &["dim"]);
        k.set_hexpand(true);
        let v = label("", &["num"]);
        r.append(&k);
        r.append(&v);
        heat.append(&r);
        (r, v)
    });
    let none = label("", &["dim"]);
    heat.append(&none);
    let air = vbox(3, &[]);
    air.append(&label(tr!("Luftstrøm"), &["bold"]));
    let ends = hbox(6, &[]);
    for (warm, name) in [(0.0, tr!("Kjølig inn")), (1.0, tr!("Varm ut"))] {
        ends.append(&heat_cell(pc3d::heat::air(warm), 14));
        ends.append(&label(name, &[]));
    }
    air.append(&ends);
    air.append(&label(tr!("Skjematisk, ikke målt"), &["dim"]));
    root.append(&heat);
    root.append(&air);
    Legend { root, heat, steps, rows, none, air }
}

fn build_ui(flat: &FlatPc) -> Ui {
    let root = vbox(0, &["page", "pcvisning", "fill"]);

    // ---- Scenen ----
    let main = Panel::new(tr!("Hele PC-en"));
    main.root.add_css_class("pc-main");
    main.root.set_vexpand(true);
    main.body.add_css_class("flush");
    main.body.set_vexpand(true);
    let mode_seg = Seg::new(&[("3d", "3D"), ("2d", "2D")], "3d", tr!("Visning")).small();
    let custom_btn = gtk::ToggleButton::new();
    let cb = hbox(6, &[]);
    cb.append(&Icon::new("sliders-horizontal", 15));
    cb.append(&label(tr!("Tilpass"), &[]));
    custom_btn.set_child(Some(&cb));
    custom_btn.add_css_class("sm");
    tip(&custom_btn, tr!("Velg kabinett, kjøling, minne, strømforsyning og disker"), None);
    let guide = guide::Ui::new();
    main.aside.append(&mode_seg.root);
    main.aside.append(&guide.start);
    main.aside.append(&custom_btn);

    let stack = gtk::Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);
    stack.add_named(&flat.area, Some("2d"));
    let stage = gtk::Overlay::new();
    stage.add_css_class("pc-stage");
    stage.set_overflow(gtk::Overflow::Hidden);
    stage.set_vexpand(true);
    stage.set_child(Some(&stack));
    let caption = chip("", &[], gtk::Align::Start, gtk::Align::End);
    caption.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let keys = chip("", &["stage-hint"], gtk::Align::End, gtk::Align::End);
    keys.set_wrap(true);
    keys.set_wrap_mode(gtk::pango::WrapMode::Word);
    keys.set_justify(gtk::Justification::Right);
    keys.set_hexpand(true);
    let loading = chip(tr!("Bygger PC-en …"), &[], gtk::Align::Center, gtk::Align::Center);
    let note = chip("", &[], gtk::Align::Start, gtk::Align::Start);
    for l in [&loading, &note] {
        l.set_visible(false);
    }
    // Bildeteksten og tastene deler én linje, så de aldri ligger over
    // hverandre. Er det trangt, brytes tastene.
    let foot = hbox(0, &[]);
    foot.set_valign(gtk::Align::End);
    foot.set_can_target(false);
    foot.append(&caption);
    foot.append(&keys);
    // Stien inn i det som er åpnet. Merket om animasjon står under den.
    let crumbs = hbox(4, &["pc-crumbs"]);
    crumbs.set_visible(false);
    let corner = vbox(0, &[]);
    corner.set_can_target(false);
    corner.set_halign(gtk::Align::Start);
    corner.set_valign(gtk::Align::Start);
    corner.append(&crumbs);
    let legend = build_legend();
    corner.append(&legend.root);
    corner.append(&note);
    let back = gtk::Button::new();
    back.set_css_classes(&["sm", "stage-back"]);
    let back_text = label("", &[]);
    let br = hbox(6, &[]);
    br.append(&Icon::new("rotate-ccw", 14));
    br.append(&back_text);
    back.set_child(Some(&br));
    back.set_halign(gtk::Align::End);
    back.set_valign(gtk::Align::Start);
    back.set_visible(false);
    let tip_box = vbox(1, &["stage-tip"]);
    tip_box.set_halign(gtk::Align::Start);
    tip_box.set_valign(gtk::Align::Start);
    tip_box.set_can_target(false);
    tip_box.set_visible(false);
    let tip_name = label("", &["bold"]);
    let tip_value = label("", &["sm"]);
    tip_box.append(&tip_name);
    tip_box.append(&tip_value);
    stage.add_overlay(&foot);
    stage.add_overlay(&loading);
    stage.add_overlay(&corner);
    guide.tools.append(&back);
    stage.add_overlay(&guide.tools);
    stage.add_overlay(&tip_box);
    // Fremdriften står over scenen, så den alltid er framme.
    main.body.append(&guide.nav);
    main.body.append(&stage);

    // ---- Linja under scenen ----
    let bar = gtk::FlowBox::new();
    bar.add_css_class("pc-bar");
    bar.set_selection_mode(gtk::SelectionMode::None);
    bar.set_min_children_per_line(1);
    bar.set_max_children_per_line(6);
    bar.set_column_spacing(14);
    bar.set_row_spacing(6);
    let slot = |w: &gtk::Box| -> gtk::Widget {
        let c = gtk::FlowBoxChild::new();
        c.set_focusable(false);
        c.set_halign(gtk::Align::Start);
        c.set_child(Some(w));
        bar.insert(&c, -1);
        c.upcast()
    };
    let layers: Vec<(&str, &str)> = LAYERS.iter().map(|l| (l.0, (l.1)())).collect();
    let layer_seg = Seg::new(&layers, "samlet", tr!("Lag")).small();
    let layer_slot = slot(&pair(None, &[layer_seg.root.upcast_ref()]));
    let explode = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
    explode.set_draw_value(false);
    explode.set_size_request(130, -1);
    explode.add_css_class("ctl-scale");
    explode.update_property(&[gtk::accessible::Property::Label(tr!("Eksploder"))]);
    let explode_out = label(&F::pct(Some(0.0), 0), &["mono", "muted", "sm"]);
    explode_out.set_width_chars(5);
    let reset_btn = button(Some("rotate-ccw"), None, &["flat", "sm"]);
    tip(&reset_btn, tr!("Tilbakestill visningen"), Some("0"));
    reset_btn.update_property(&[gtk::accessible::Property::Label(tr!("Tilbakestill visningen"))]);
    slot(&guide.way_box());
    slot(&guide.play);
    slot(&guide.sides);
    let explode_slot = slot(&pair(Some(tr!("Eksploder")), &[explode.upcast_ref(), explode_out.upcast_ref(), reset_btn.upcast_ref()]));
    let angles: Vec<(&str, &str)> = VIEWS.iter().map(|v| (v.0, (v.1)())).collect();
    let angle_seg = Seg::new(&angles, "skraatt", tr!("Vinkel")).small();
    let angle_slot = slot(&pair(None, &[angle_seg.root.upcast_ref()]));
    let heat_seg = Seg::new(&[("normal", tr!("Normal")), ("termisk", tr!("Termisk"))], "normal", tr!("Farger")).small();
    if let Some(b) = heat_seg.button("termisk") {
        b.set_tooltip_text(Some(tr!("Farger prosessoren, skjermkortet og diskene etter målt temperatur. Resten er grått.")));
    }
    let air_btn = gtk::ToggleButton::with_label(tr!("Luftstrøm"));
    air_btn.add_css_class("sm");
    air_btn.set_tooltip_text(Some(tr!("Viser hvordan luften går gjennom kabinettet med kjølingen du har valgt. Skjematisk, ikke målt.")));
    slot(&pair(None, &[heat_seg.root.upcast_ref(), air_btn.upcast_ref()]));
    let pcb = pcb_seg();
    slot(&pair(Some("PCB"), &[pcb.root.upcast_ref()]));
    main.body.append(&bar);

    // ---- Detaljer ----
    let detail = Panel::new(tr!("Detaljer"));
    let d_close = button(Some("x"), None, &["flat", "sm"]);
    tip(&d_close, tr!("Fjern valget"), Some("Esc"));
    d_close.update_property(&[gtk::accessible::Property::Label(tr!("Fjern valget"))]);
    detail.aside.append(&d_close);
    let head = hbox(10, &["pc-d-head"]);
    let d_icon = Icon::new("pc-case", 22);
    d_icon.set_valign(gtk::Align::Center);
    head.append(&d_icon);
    let names = vbox(0, &[]);
    names.set_hexpand(true);
    let d_name = label("", &["pc-d-name"]);
    d_name.set_wrap(true);
    d_name.set_accessible_role(gtk::AccessibleRole::Heading);
    let d_group = label("", &["muted", "sm"]);
    d_group.set_wrap(true);
    d_group.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    names.append(&d_name);
    names.append(&d_group);
    head.append(&names);
    let d_model = label("", &["pc-d-model"]);
    d_model.set_wrap(true);
    d_model.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    let d_desc = label("", &["pc-d-desc"]);
    d_desc.set_wrap(true);
    d_desc.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    let d_facts = vbox(0, &["pc-facts"]);
    let d_hint = label("", &["group-note"]);
    d_hint.set_wrap(true);
    let acts = gtk::FlowBox::new();
    acts.set_selection_mode(gtk::SelectionMode::None);
    acts.set_max_children_per_line(2);
    acts.set_column_spacing(4);
    acts.set_row_spacing(4);
    acts.add_css_class("pc-actions");
    let act = |icon: &str, classes: &[&str]| {
        let b = gtk::Button::new();
        b.set_css_classes(classes);
        let r = hbox(6, &[]);
        r.set_halign(gtk::Align::Center);
        let i = Icon::new(icon, 15);
        r.append(&i);
        let l = label("", &[]);
        r.append(&l);
        b.set_child(Some(&r));
        let c = gtk::FlowBoxChild::new();
        c.set_focusable(false);
        c.set_child(Some(&b));
        acts.insert(&c, -1);
        (b, l, i)
    };
    let (d_inside, d_inside_text, _) = act("chevrons-up-down", &["sm", "suggested"]);
    let (d_solo, d_solo_text, d_solo_icon) = act("rotate-cw", &["sm"]);
    let (d_zoom, d_zoom_text, _) = act("crosshair", &["sm"]);
    let (d_open, d_open_text, _) = act("arrow-right", &["sm"]);
    let why = hbox(0, &["pc-src"]);
    let why_tag = label(tr!("Forklaring"), &["tag", "quiet"]);
    why_tag.set_tooltip_text(Some(tr!("Allmenn forklaring av delen. Den er ikke lest fra maskinen.")));
    why.append(&why_tag);
    // Når det er trangt, ruller bare teksten. Handlingene blir stående.
    let content = vbox(0, &[]);
    for w in [head.upcast_ref::<gtk::Widget>(), d_model.upcast_ref(), why.upcast_ref(), d_desc.upcast_ref(), d_facts.upcast_ref(), d_hint.upcast_ref()] {
        content.append(w);
    }
    let d_scroll = gtk::ScrolledWindow::new();
    d_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    d_scroll.set_min_content_height(100);
    d_scroll.set_propagate_natural_height(true);
    d_scroll.set_child(Some(&content));
    detail.body.append(&d_scroll);
    detail.body.append(&acts);

    // ---- Deler ----
    let parts = Panel::new(tr!("Deler"));
    parts.root.set_vexpand(true);
    parts.body.add_css_class("flush");
    parts.body.set_vexpand(true);
    let list = vbox(0, &["pc-list"]);
    let list_scroll = gtk::ScrolledWindow::new();
    list_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    list_scroll.set_min_content_height(LIST_MIN);
    list_scroll.set_vexpand(true);
    list_scroll.set_child(Some(&list));
    parts.body.append(&list_scroll);
    let info = vbox(8, &[]);
    info.append(&guide.panel.root);
    info.append(&detail.root);
    info.append(&parts.root);
    info.append(&guide.list_panel.root);

    // ---- Tilpass ----
    let custom = Panel::new(tr!("Tilpass PC-en"));
    let c_close = button(Some("x"), None, &["flat", "sm"]);
    tip(&c_close, tr!("Lukk"), None);
    c_close.update_property(&[gtk::accessible::Property::Label(tr!("Lukk"))]);
    let cbtn = custom_btn.clone();
    c_close.connect_clicked(move |_| cbtn.set_active(false));
    custom.aside.append(&c_close);
    custom.root.set_vexpand(true);
    custom.body.set_vexpand(true);
    custom.body.add_css_class("flush");
    let form = build_form();
    let form_scroll = gtk::ScrolledWindow::new();
    form_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    form_scroll.set_vexpand(true);
    form_scroll.set_child(Some(&form.root));
    custom.body.append(&form_scroll);

    let side = gtk::Stack::new();
    side.set_vhomogeneous(false);
    side.set_hhomogeneous(false);
    side.add_named(&info, Some("info"));
    side.add_named(&custom.root, Some("custom"));

    let cols = Cols::new(&[2.35, 1.0], 8, STACK_BELOW);
    cols.set_fill(0);
    cols.set_scroll_col(1);
    cols.append(&main.root);
    cols.append(&side);
    cols.set_vexpand(true);
    let outer = gtk::ScrolledWindow::new();
    outer.set_hscrollbar_policy(gtk::PolicyType::Never);
    outer.set_vexpand(true);
    outer.set_child(Some(&cols));
    root.append(&outer);

    Ui {
        root,
        outer,
        stage,
        stack,
        mode_seg,
        layer_seg,
        angle_seg,
        angle_slot,
        heat_seg,
        air_btn,
        legend,
        corner,
        reset_btn,
        explode,
        explode_out,
        pcb,
        caption,
        keys,
        loading,
        note,
        title: main.title,
        crumbs,
        layer_slot,
        explode_slot,
        back,
        back_text,
        tip_box,
        tip_name,
        tip_value,
        guide,
        custom_btn,
        side,
        d_scroll,
        d_icon,
        d_name,
        d_group,
        d_model,
        d_why: why,
        d_desc,
        d_facts,
        d_hint,
        d_inside,
        d_inside_text,
        d_solo,
        d_solo_text,
        d_solo_icon,
        d_zoom,
        d_zoom_text,
        d_open,
        d_open_text,
        d_close,
        parts_panel: parts.root,
        list,
        list_scroll,
        form_scroll,
        form,
    }
}

pub fn build(app: &Rc<App>) -> Box<dyn Page> {
    let flat = FlatPc::new();
    let ui = build_ui(&flat);
    let page = Rc::new_cyclic(|me: &std::rc::Weak<Pc>| Pc {
        app: app.clone(),
        ui,
        flat,
        view: RefCell::new(None),
        system: RefCell::new(Value::Null),
        disks: RefCell::default(),
        disk_count: Cell::new(None),
        heat: RefCell::new(None),
        fans: Cell::new(Fans::default()),
        described: RefCell::default(),
        loading_system: Cell::new(false),
        cfg: RefCell::new(Config::resolve(&Setup::default(), &Found::default())),
        labels: RefCell::new(Labels::default()),
        found: RefCell::new(Found::default()),
        rows: RefCell::new(vec![]),
        facts: RefCell::new((vec![], vec![])),
        selected: Cell::new(None),
        hover: Cell::new(None),
        open: RefCell::new(vec![]),
        guide: guide::State::default(),
        explode: Cell::new(0.0),
        hide: Cell::new(Hide::None),
        saved: Cell::new(None),
        rgb: Cell::new(None),
        gl_error: RefCell::new(None),
        slow_warned: Cell::new(false),
        visible: Cell::new(false),
        away: Cell::new(false),
        ticking: Cell::new(false),
        last_us: Cell::new(0),
        quiet: Cell::new(false),
        lease: {
            let w = me.clone();
            Lease::new(move || {
                if let Some(p) = w.upgrade() {
                    p.release();
                }
            })
        },
        name_save: RefCell::new(None),
    });
    CURRENT.with(|c| *c.borrow_mut() = Rc::downgrade(&page));
    page.wire();
    page.wire_form();
    page.wire_guide();
    page.sync_setup();
    page.rebuild_list();
    page.render_mode();
    page.render_detail();
    Box::new(Wrap(page))
}

impl Pc {
    fn motion(&self) -> Level {
        crate::motion::level(&self.app)
    }

    fn three(&self) -> Option<Rc<PcView>> {
        self.view.borrow().clone().filter(|_| self.wanted() == "3d")
    }

    fn setup(&self) -> Setup {
        self.app.settings().pc_view.clone()
    }

    fn save(&self, patch: Value) {
        if !self.quiet.get() {
            self.app.set(json!({ "pcView": patch }));
        }
    }

    fn wire(self: &Rc<Self>) {
        let ui = &self.ui;
        let w = Rc::downgrade(self);
        ui.mode_seg.connect(move |v| {
            if let Some(p) = w.upgrade() {
                if v == "3d" {
                    p.gl_error.borrow_mut().take();
                    p.slow_warned.set(false);
                }
                p.save(json!({ "view": v }));
                p.ensure_renderer();
            }
        });
        let w = Rc::downgrade(self);
        ui.layer_seg.connect(move |v| {
            if let Some(p) = w.upgrade()
                && let Some(l) = LAYERS.iter().find(|l| l.0 == v)
            {
                p.focus_on(None);
                p.set_layer(l.2, l.3, false);
            }
        });
        let w = Rc::downgrade(self);
        ui.explode.connect_value_changed(move |s| {
            if let Some(p) = w.upgrade()
                && !p.quiet.get()
            {
                if p.opened().is_some() {
                    p.set_inner(s.value() / 100.0, true);
                    return;
                }
                // «Bare hovedkort» kan også eksploderes; glasset kommer tilbake.
                let hide = if p.hide.get() == Hide::Rest { Hide::Rest } else { Hide::None };
                p.set_layer(s.value() / 100.0, hide, true);
            }
        });
        let w = Rc::downgrade(self);
        ui.angle_seg.connect(move |v| {
            if let Some(p) = w.upgrade()
                && let Some(cv) = p.three()
            {
                cv.set_view(v);
            }
        });
        let w = Rc::downgrade(self);
        ui.reset_btn.connect_clicked(move |_| {
            if let Some(p) = w.upgrade() {
                p.reset();
            }
        });
        let w = Rc::downgrade(self);
        ui.back.connect_clicked(move |_| {
            if let Some(p) = w.upgrade() {
                p.focus_on(None);
            }
        });
        // Termisk viser også luften; «Luftstrøm» slår bare den av og på.
        let w = Rc::downgrade(self);
        ui.heat_seg.connect(move |v| {
            if let Some(p) = w.upgrade() {
                let on = v == "termisk";
                p.save(json!({ "thermal": on, "airflow": on }));
            }
        });
        let w = Rc::downgrade(self);
        ui.air_btn.connect_clicked(move |b| {
            if let Some(p) = w.upgrade() {
                p.save(json!({ "airflow": b.is_active() }));
            }
        });
        for seg in [&ui.pcb, &ui.form.pcb] {
            let w = Rc::downgrade(self);
            seg.connect(move |v| {
                if let Some(p) = w.upgrade() {
                    p.save(json!({ "pcb": v }));
                }
            });
        }
        let w = Rc::downgrade(self);
        ui.custom_btn.connect_toggled(move |b| {
            if let Some(p) = w.upgrade() {
                p.ui.side.set_visible_child_name(if b.is_active() { "custom" } else { "info" });
                p.hide_tip();
            }
        });
        let w = Rc::downgrade(self);
        ui.d_close.connect_clicked(move |_| {
            if let Some(p) = w.upgrade() {
                p.select(None);
                p.focus_on(None);
            }
        });
        let w = Rc::downgrade(self);
        ui.d_inside.connect_clicked(move |_| {
            if let Some(p) = w.upgrade() {
                match p.way_in() {
                    Some(t) => p.open(t),
                    None => p.back(),
                }
            }
        });
        let w = Rc::downgrade(self);
        ui.d_zoom.connect_clicked(move |_| {
            if let Some(p) = w.upgrade() {
                let c = p.selected.get();
                p.focus_on(if p.focused().is_some() { None } else { c });
            }
        });
        let w = Rc::downgrade(self);
        ui.d_open.connect_clicked(move |_| {
            if let Some(p) = w.upgrade()
                && let Some(t) = p.shown()
            {
                p.app.go(t.comp.page().0);
            }
        });
        // 2D-visningen.
        let w = Rc::downgrade(self);
        *self.flat.on_hover.borrow_mut() = Some(Box::new(move |c, x, y| {
            if let Some(p) = w.upgrade() {
                p.hovered(c, x, y);
            }
        }));
        let w = Rc::downgrade(self);
        *self.flat.on_pick.borrow_mut() = Some(Box::new(move |c, double| {
            if let Some(p) = w.upgrade() {
                p.clicked(c, double);
            }
        }));
        let w = Rc::downgrade(self);
        *self.flat.on_wake.borrow_mut() = Some(Box::new(move || {
            if let Some(p) = w.upgrade() {
                p.kick();
            }
        }));
        // Smalt vindu: detaljene og Tilpass står under scenen i full høyde.
        let w = Rc::downgrade(self);
        ui.outer.hadjustment().connect_page_size_notify(move |a| {
            let narrow = a.page_size() < f64::from(STACK_BELOW);
            let w = w.clone();
            glib::idle_add_local_once(move || {
                if let Some(p) = w.upgrade() {
                    p.set_narrow(narrow);
                }
            });
        });
        // Prøver, innstillinger, tema og tilkobling.
        let w = Rc::downgrade(self);
        self.app.on_telemetry.connect(move |_| {
            if let Some(p) = w.upgrade()
                && p.active()
            {
                p.live();
            }
        });
        let w = Rc::downgrade(self);
        self.app.on_settings.connect(move |_| {
            if let Some(p) = w.upgrade() {
                p.sync_setup();
                p.flat.set_motion(p.motion());
                if let Some(v) = p.view.borrow().clone() {
                    v.set_motion(p.motion());
                }
                if p.visible.get() {
                    p.ensure_renderer();
                    p.render_detail();
                }
            }
        });
        let w = Rc::downgrade(self);
        self.app.on_theme.connect(move |_| {
            if let Some(p) = w.upgrade() {
                p.paint();
            }
        });
        let w = Rc::downgrade(self);
        self.app.on_conn.connect(move |c| {
            if let Some(p) = w.upgrade()
                && *c == crate::state::Conn::Connected
                && p.visible.get()
            {
                p.load_system();
            }
        });
    }

    fn set_narrow(&self, narrow: bool) {
        self.ui.stage.set_size_request(-1, if narrow { 340 } else { 400 });
        self.ui.form_scroll.set_vscrollbar_policy(if narrow { gtk::PolicyType::Never } else { gtk::PolicyType::Automatic });
        self.ui.d_scroll.set_vscrollbar_policy(if narrow { gtk::PolicyType::Never } else { gtk::PolicyType::Automatic });
        self.ui.list_scroll.set_min_content_height(if narrow { 300 } else { LIST_MIN });
        self.ui.guide.scroll.set_min_content_height(if narrow { 300 } else { STEP_LIST_MIN });
    }

    fn wire_form(self: &Rc<Self>) {
        let f = &self.ui.form;
        for (id, b) in &f.presets {
            let (w, id) = (Rc::downgrade(self), *id);
            b.connect_clicked(move |_| {
                let Some(p) = w.upgrade() else { return };
                let found = pcview::Found {
                    board: st(&p.system.borrow()["board"]["board_name"]),
                    sticks: p.system.borrow()["board"]["spd"]["chips"].as_u64().map(|n| n as usize),
                };
                let next = p.setup().preset(id, &found);
                p.save(next.to_value());
                // Knappen speiler oppsettet, ikke klikket.
                p.sync_form();
            });
        }
        let seg = |s: &Seg, key: &'static str, number: bool| {
            let w = Rc::downgrade(self);
            s.connect(move |v| {
                if let Some(p) = w.upgrade() {
                    let val = if number { json!(v.parse::<u32>().unwrap_or(0)) } else { json!(v) };
                    p.save(json!({ key: val }));
                }
            });
        };
        seg(&f.form, "form", false);
        seg(&f.ram, "ram", true);
        seg(&f.radiator, "radiator", true);
        seg(&f.place, "placement", false);
        seg(&f.disks, "disks", false);
        seg(&f.color, "color", false);
        for (c, key) in [(&f.cooler, "cooler"), (&f.gpu, "gpu"), (&f.light, "light")] {
            let w = Rc::downgrade(self);
            c.connect(move |v| {
                if let Some(p) = w.upgrade() {
                    p.save(json!({ key: v }));
                }
            });
        }
        for (s, key) in [(&f.psu_w, "psuW"), (&f.counts[0], "nvme"), (&f.counts[1], "ssd"), (&f.counts[2], "hdd")] {
            let w = Rc::downgrade(self);
            s.connect_value_changed(move |s| {
                if let Some(p) = w.upgrade() {
                    p.save(json!({ key: s.value().round() }));
                }
            });
        }
        let w = Rc::downgrade(self);
        f.shroud.connect_active_notify(move |s| {
            if let Some(p) = w.upgrade() {
                p.save(json!({ "shroud": s.is_active() }));
            }
        });
        // Navnet lagres når du stopper å skrive.
        let w = Rc::downgrade(self);
        f.psu_name.connect_changed(move |_| {
            let Some(p) = w.upgrade() else { return };
            if p.quiet.get() {
                return;
            }
            if let Some(t) = p.name_save.borrow_mut().take() {
                t.remove();
            }
            let w = Rc::downgrade(&p);
            *p.name_save.borrow_mut() = Some(glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
                if let Some(p) = w.upgrade() {
                    p.name_save.borrow_mut().take();
                    p.save(json!({ "psuName": p.ui.form.psu_name.text().to_string() }));
                }
            }));
        });
        let w = Rc::downgrade(self);
        f.psu_pick.connect_clicked(move |b| {
            let m = popover::Menu::new(b);
            for (name, watts) in pcview::PSU_CHOICES {
                let w = w.clone();
                m.item(None, &format!("{name} · {}", F::watt(Some(f64::from(watts)), 0)), None, move || {
                    if let Some(p) = w.upgrade() {
                        p.save(json!({ "psuName": name, "psuW": watts }));
                    }
                });
            }
            m.show();
        });
        let w = Rc::downgrade(self);
        f.reset.connect_clicked(move |_| {
            if let Some(p) = w.upgrade() {
                // Valgt visning (2D/3D, termisk, luftstrøm) hører ikke til oppsettet.
                let Setup { view, thermal, airflow, .. } = p.setup();
                p.save(Setup { view, thermal, airflow, ..Setup::default() }.to_value());
            }
        });
    }

    // ---- Oppsett og faste data ----

    fn load_system(self: &Rc<Self>) {
        if !self.system.borrow()["disks"]["disks"].is_array() && !self.loading_system.replace(true) {
            let w = Rc::downgrade(self);
            self.app.client.request("get_system", json!({}), move |res| {
                let Some(p) = w.upgrade() else { return };
                p.loading_system.set(false);
                if let Ok(v) = res {
                    // Diskene leses i bakgrunnen; spør igjen til de er klare.
                    let done = v["disks"]["disks"].is_array();
                    *p.disks.borrow_mut() = pc3d::internal_disks(&v).unwrap_or_default().map(|l| l.into_iter().map(|d| serde_json::from_value(d.clone()).ok().map(Rc::new)).collect());
                    p.disk_count.set(pc3d::count_disks(&v));
                    *p.system.borrow_mut() = v;
                    p.sync_setup();
                    p.render_detail();
                    p.sync_heat();
                    if !done {
                        let w = Rc::downgrade(&p);
                        glib::timeout_add_seconds_local_once(2, move || {
                            if let Some(p) = w.upgrade()
                                && p.visible.get()
                            {
                                p.load_system();
                            }
                        });
                    }
                }
            });
        }
    }

    /// Kortlyset slik tjenesten sist leste det (bare når du har valgt «Følg
    /// RGB-lys»). `refresh: false` rører ikke maskinvaren.
    fn load_rgb(self: &Rc<Self>) {
        if self.setup().light != "rgb" {
            return;
        }
        let w = Rc::downgrade(self);
        self.app.client.request("get_rgb_helper", json!({"refresh": false}), move |res| {
            let Some(p) = w.upgrade() else { return };
            let c = res.ok().and_then(|v| {
                let o = &v["status"]["state"]["observed"];
                let k = o["brightnessRaw"].as_f64()? / 100.0;
                let a = o["color"].as_array()?;
                let c = |i: usize| a.get(i).and_then(Value::as_f64).map(|v| (v * k).round().clamp(0.0, 255.0) as u8);
                Some([c(0)?, c(1)?, c(2)?])
            });
            if p.rgb.replace(c) != c {
                p.paint();
            }
            p.sync_form();
        });
    }

    fn find(&self) -> Found {
        Found {
            gpu: self.app.gpu_info().map(|g| g.name),
            gpu_fans: self.app.statics().and_then(|s| s.fan_count),
            disks: self.disk_count.get(),
        }
    }

    /// Bygger scenen av oppsettet og det som er funnet, når noe er endret.
    fn sync_setup(self: &Rc<Self>) {
        let s = self.setup();
        let found = self.find();
        let cfg = Config::resolve(&s, &found);
        let labels = {
            let sys = self.system.borrow();
            let t = |v: &Value| st(v).unwrap_or_default();
            Labels {
                board: t(&sys["board"]["board_name"]),
                board_vendor: t(&sys["board"]["board_vendor"]),
                cpu: st(&sys["cpu"]["name"]).or_else(|| self.app.watt.borrow().cpu_name.clone()).unwrap_or_default(),
                gpu: found.gpu.clone().unwrap_or_default(),
                chipset: t(&sys["pci"]["chipset"]),
                psu: s.psu_name.clone(),
                psu_w: s.psu_w,
                disks: pc3d::disk_labels(&sys),
            }
        };
        let changed = *self.cfg.borrow() != cfg || *self.labels.borrow() != labels || *self.found.borrow() != found;
        *self.found.borrow_mut() = found;
        self.flat.set_setup(&cfg, &labels);
        if let Some(v) = self.view.borrow().clone() {
            v.set_setup(cfg.clone(), labels.clone());
        }
        *self.cfg.borrow_mut() = cfg;
        *self.labels.borrow_mut() = labels;
        if changed {
            // En disk kan være tatt ut, eller en del valgt bort i Tilpass.
            while self.opened().is_some_and(|t| !self.has(t)) {
                self.back();
            }
            self.rebuild_list();
            if self.selected.get().is_some_and(|t| !self.has(t)) {
                self.focus_on(None);
                self.select(None);
            }
            self.guide_setup();
        }
        self.sync_form();
        self.sync_layers();
        self.paint();
    }

    /// Termisk og luftstrøm slik de er valgt: knappene, forklaringen og scenen.
    fn sync_layers(&self) {
        let (thermal, airflow) = {
            let s = self.app.settings();
            (s.pc_view.thermal, s.pc_view.airflow)
        };
        let ui = &self.ui;
        ui.heat_seg.set(if thermal { "termisk" } else { "normal" });
        ui.air_btn.set_active(airflow);
        // Luften går gjennom kabinettet; inni en åpnet del er det ingen å vise.
        // Det samme gjelder «Bare hovedkort».
        let room = self.opened().is_none() && self.hide.get() != Hide::Rest && !self.guide.on() && self.guide.solo().is_none();
        let air = airflow && room;
        ui.air_btn.set_sensitive(room);
        ui.legend.root.set_visible(thermal || air);
        ui.legend.heat.set_visible(thermal);
        ui.legend.air.set_visible(air);
        for (l, t) in ui.legend.steps.iter().zip(pc3d::heat::STEPS) {
            let more = if t >= pc3d::heat::RANGE.1 { "+" } else { "" };
            set_text(l, &(F::temp_num(Some(t), 0) + more));
        }
        self.render_legend();
        self.flat.set_layers(thermal, airflow);
        if let Some(v) = self.view.borrow().as_ref() {
            v.set_layers(thermal, airflow);
        }
    }

    /// Temperaturene som er målt nå, i hele grader.
    fn measured(&self) -> Heat {
        let d = self.app.data.borrow();
        let temp = |x: &Option<Rc<Disk>>| x.as_ref().and_then(|x| sample_of(&d, x)?.temp);
        Heat {
            cpu: sys_of(&d).and_then(|s| s.cpu.temp),
            gpu: gpu_of(&d).and_then(|s| s.temp),
            disks: self.disks.borrow().each_ref().map(|l| l.iter().map(temp).collect()),
        }
        .rounded()
    }

    /// Gir scenen og forklaringen nye temperaturer, når noen er endret.
    fn sync_heat(&self) {
        let h = self.measured();
        if self.heat.borrow().as_ref() == Some(&h) {
            return;
        }
        self.flat.set_heat(&h);
        if let Some(v) = self.view.borrow().as_ref() {
            v.set_heat(&h);
        }
        *self.heat.borrow_mut() = Some(h);
        self.render_legend();
    }

    fn render_legend(&self) {
        let heat = self.heat.borrow();
        let Some(h) = heat.as_ref() else { return };
        let one = |t: Option<f64>| t.map(|t| F::temp(Some(t), 0));
        let vals = [one(h.cpu), one(h.gpu), span(h.disks.iter().flatten().flatten().copied())];
        let any = vals.iter().any(Option::is_some);
        for ((row, l), v) in self.ui.legend.rows.iter().zip(vals) {
            row.set_visible(v.is_some());
            set_text(l, v.as_deref().unwrap_or_default());
        }
        set_text(&self.ui.legend.none, if any { tr!("Grått: ikke målt") } else { tr!("Ingen temperaturer er målt") });
    }

    fn sync_form(&self) {
        let s = self.setup();
        let f = &self.ui.form;
        let was = self.quiet.replace(true);
        let cur = s.matching_preset();
        for (id, b) in &f.presets {
            b.set_active(cur == Some(*id));
        }
        f.form.set(&s.form);
        f.ram.set(&s.ram.to_string());
        f.cooler.set(&s.cooler);
        // Bakfestet har én størrelse. Husk ønsket størrelse i topp/front.
        let rear = s.placement == "rear";
        f.radiator.set(&if rear { 120 } else { s.radiator }.to_string());
        f.radiator.root.set_sensitive(!rear);
        f.radiator_row.set_visible(s.aio());
        f.place.set(&s.placement);
        f.place_row.set_visible(s.aio());
        f.gpu.set(&s.gpu);
        if f.psu_name.text().trim() != s.psu_name && self.name_save.borrow().is_none() {
            f.psu_name.set_text(&s.psu_name);
        }
        f.psu_w.set_value(f64::from(s.psu_w));
        f.shroud.set_active(s.shroud);
        f.disks.set(&s.disks);
        let room = pc3d::disk_room(self.cfg.borrow().form);
        for (i, n) in [s.nvme, s.ssd, s.hdd].into_iter().enumerate() {
            f.counts[i].set_range(0.0, room[i].max(usize::from(n)) as f64);
            f.counts[i].set_value(f64::from(n));
            f.count_rows[i].set_visible(s.disks == "manual");
        }
        f.color.set(&s.color);
        f.pcb.set(&s.pcb);
        f.light.set(&s.light);
        self.ui.pcb.set(&s.pcb);
        self.quiet.set(was);
        let notes = self.notes(&s);
        set_text(&f.notes, &notes.join("\n"));
        f.notes.set_visible(!notes.is_empty());
    }

    /// Det modellen ikke kan vise slik du har satt det.
    fn notes(&self, s: &Setup) -> Vec<String> {
        let mut v = Vec::new();
        let form = form_name(&s.form);
        if s.ram_fit() < s.ram {
            v.push(trf!("{format} har to minnespor, så to brikker vises.", format = form));
        }
        if s.aio() && s.placement != "rear" && s.radiator_fit() < s.radiator {
            v.push(trf!("{format} har plass til {mm}\u{202f}mm radiator, så den vises.", format = form, mm = s.radiator_fit()));
        }
        let found = self.found.borrow();
        let want = if s.disks == "manual" { [s.nvme, s.ssd, s.hdd].map(usize::from) } else { found.disks.unwrap_or([0; 3]) };
        let room = pc3d::disk_room(self.cfg.borrow().form);
        if want.iter().zip(room).any(|(w, r)| *w > r) {
            v.push(tr!("Det er flere disker enn modellen har plass til. Alle står likevel i detaljene.").into());
        }
        if s.disks == "auto" && found.disks.is_none() {
            v.push(tr!("Diskene er ikke lest ennå.").into());
        }
        if s.gpu == "auto" && found.gpu.is_none() {
            v.push(tr!("Fant ikke noe skjermkort, så det vises ikke. Velg antall vifter for å vise et likevel.").into());
        }
        if s.light == "rgb" && self.rgb.get().is_none() {
            v.push(tr!("Fargen på kortlyset er ikke lest, så aksentlyset er av.").into());
        }
        v
    }

    /// Fargene: scenen, markeringen og aksentlyset.
    fn paint(&self) {
        let bg = crate::theme::rgba(&self.app, "--stage");
        let ac = crate::theme::rgba(&self.app, "--stage-focus");
        let light: [f32; 3] = match self.setup().light.as_str() {
            "off" => [0.0; 3],
            "rgb" => self.rgb.get().map_or([0.0; 3], |c| c.map(|v| f32::from(v) / 255.0)),
            "accent" => {
                let a = crate::theme::rgba(&self.app, "--accent");
                [a.red(), a.green(), a.blue()]
            }
            _ => [0.96, 0.97, 1.0],
        };
        let f = |c: &gdk::RGBA| [c.red(), c.green(), c.blue()].map(f64::from);
        self.flat.set_look(Look { bg: f(&bg), accent: f(&ac), light: light.map(f64::from) });
        if let Some(v) = self.view.borrow().clone() {
            v.set_colors(bg, ac);
            v.set_light(light);
        }
    }

    // ---- Visningen ----

    fn wanted(&self) -> &'static str {
        if self.app.settings().pc_view.view != "2d" && self.gl_error.borrow().is_none() && !self.slow_warned.get() { "3d" } else { "2d" }
    }

    fn mode(&self) -> &'static str {
        if self.three().is_some() { "3d" } else { "2d" }
    }

    fn active(&self) -> bool {
        self.visible.get() && !self.away.get()
    }

    fn show(self: &Rc<Self>) {
        self.visible.set(true);
        if !self.app.watt.borrow().facts_done {
            crate::watt::load_facts(&self.app);
        }
        self.load_system();
        self.load_rgb();
        self.sync_setup();
        self.ensure_renderer();
        self.set_running();
        self.live();
    }

    fn leave(self: &Rc<Self>) {
        self.visible.set(false);
        self.set_running();
        self.hide_tip();
    }

    /// Starter eller stopper tegningen, og henter eller slipper 3D-ressursene.
    fn set_running(self: &Rc<Self>) {
        let on = self.active();
        let view = self.view.borrow().clone();
        if !on {
            if let Some(v) = view {
                v.set_running(false);
                self.lease.later(if self.visible.get() { lease::WINDOW } else { lease::PAGE }, true);
            }
            return;
        }
        self.lease.hold(view.is_some());
        if let Some(v) = view {
            if v.dock.parked() {
                v.wake_up();
                self.ui.loading.set_visible(!v.dock.has_still());
            }
            v.set_running(true);
        }
        self.kick();
    }

    /// Slipper alt 3D-visningen har på grafikkortet.
    fn release(&self) {
        if self.active() {
            return;
        }
        if let Some(v) = self.view.borrow().as_ref() {
            v.park();
        }
        self.ui.loading.set_visible(false);
    }

    fn ensure_renderer(self: &Rc<Self>) {
        if !self.visible.get() {
            self.render_mode();
            return;
        }
        if self.wanted() == "3d" {
            if self.view.borrow().is_none() {
                self.create_3d();
            }
            self.ui.stack.set_visible_child_name("3d");
        } else {
            self.drop_3d();
            self.ui.stack.set_visible_child_name("2d");
        }
        self.render_mode();
        self.kick();
    }

    fn create_3d(self: &Rc<Self>) {
        let v = PcView::new(self.cfg.borrow().clone(), self.labels.borrow().clone());
        v.set_motion(self.motion());
        let mut s = self.saved.take().unwrap_or(Saved { yaw: VIEWS[0].2, pitch: VIEWS[0].3, zoom: 1.0, explode: 0.0, hide: Hide::None });
        (s.explode, s.hide) = (self.explode.get(), self.hide.get());
        v.restore(s);
        if let Some(l) = self.level() {
            v.open(Some(l.at), l.e);
        }
        self.guide_into(&v);
        v.select(self.selected.get());
        {
            let s = self.app.settings();
            v.set_layers(s.pc_view.thermal, s.pc_view.airflow);
        }
        if let Some(h) = self.heat.borrow().as_ref() {
            v.set_heat(h);
        }
        self.described.borrow_mut().clear();
        let w = Rc::downgrade(self);
        *v.on_change.borrow_mut() = Some(Box::new(move || {
            if let Some(p) = w.upgrade() {
                p.sync_view_state();
            }
        }));
        let w = Rc::downgrade(self);
        *v.on_wake.borrow_mut() = Some(Box::new(move || {
            if let Some(p) = w.upgrade() {
                p.kick();
            }
        }));
        let w = Rc::downgrade(self);
        *v.on_hover.borrow_mut() = Some(Box::new(move |c, x, y| {
            if let Some(p) = w.upgrade() {
                p.hovered(c, x, y);
            }
        }));
        let w = Rc::downgrade(self);
        *v.on_pick.borrow_mut() = Some(Box::new(move |c, double| {
            if let Some(p) = w.upgrade() {
                p.clicked(c, double);
            }
        }));
        let w = Rc::downgrade(self);
        *v.on_ready.borrow_mut() = Some(Box::new(move || {
            let w = w.clone();
            glib::idle_add_local_once(move || {
                if let Some(p) = w.upgrade() {
                    p.ui.loading.set_visible(false);
                    p.kick();
                }
            });
        }));
        let w = Rc::downgrade(self);
        *v.on_fail.borrow_mut() = Some(Box::new(move |msg| {
            let w = w.clone();
            glib::idle_add_local_once(move || {
                let Some(p) = w.upgrade() else { return };
                *p.gl_error.borrow_mut() = Some(msg);
                p.ensure_renderer();
                p.app.toast(crate::toast::Toast::new(tr!("PC-en vises i 2D")).body(tr!("3D-visningen kunne ikke tegnes med grafikken her. 2D-visningen har de samme delene og detaljene.")));
            });
        }));
        // Den andre 3D-siden slipper grafikkminnet før denne tar sitt.
        self.lease.hold(true);
        self.ui.stack.add_named(&v.dock.root, Some("3d"));
        self.ui.loading.set_visible(true);
        v.set_running(self.active());
        *self.view.borrow_mut() = Some(v);
        self.paint();
        self.live();
    }

    fn drop_3d(self: &Rc<Self>) {
        if self.view.borrow().is_some() {
            self.set_solo(None);
        }
        let Some(v) = self.view.borrow_mut().take() else { return };
        self.saved.set(Some(v.saved()));
        self.hide_tip();
        v.set_running(false);
        self.ui.stack.remove(&v.dock.root);
        self.ui.loading.set_visible(false);
        glib::idle_add_local_once(crate::widgets::trim_memory);
    }

    fn render_mode(&self) {
        let three = self.mode() == "3d";
        self.ui.mode_seg.set(if three || (self.wanted() == "3d" && !self.visible.get()) { "3d" } else { "2d" });
        self.ui.angle_slot.set_visible(three);
        if let Some(b) = self.ui.mode_seg.button("3d") {
            let t = match self.gl_error.borrow().as_ref() {
                Some(e) => trf!("3D kan ikke tegnes her ({feil}). Klikk for å prøve igjen.", feil = e),
                None if self.slow_warned.get() => tr!("Grafikken tegnet 3D for tregt. Klikk for å prøve igjen.").into(),
                None => tr!("PC-en i 3D. Dra for å vri.").into(),
            };
            b.set_tooltip_text(Some(&t));
        }
        if let Some(b) = self.ui.mode_seg.button("2d") {
            b.set_tooltip_text(Some(tr!("PC-en sett fra siden. Bruker minst ressurser.")));
        }
        let m = self.motion();
        self.ui.note.set_visible(three && m != Level::Full);
        set_text(&self.ui.note, tr!("Animasjon av"));
        if !three {
            self.ui.loading.set_visible(false);
        }
        self.sync_view_state();
        self.render_hint();
    }

    /// Knappene og bildeteksten etter kameraet og lagene.
    fn sync_view_state(&self) {
        let ui = &self.ui;
        let was = self.quiet.replace(true);
        let level = self.level();
        let e = level.map_or(self.explode.get(), |l| l.e);
        // Trinnene og delen alene har sine egne knapper.
        let (step, solo) = (self.guide.on(), self.guide.solo());
        ui.layer_slot.set_visible(level.is_none() && !step && solo.is_none());
        ui.explode_slot.set_visible((!step || level.is_some()) && solo.is_none());
        ui.angle_slot.set_visible(self.three().is_some() && solo.is_none());
        self.sync_solo();
        let layer = pc3d::current_layer(self.explode.get(), self.hide.get());
        for (id, ..) in LAYERS {
            if let Some(b) = ui.layer_seg.button(id) {
                class(&b, "pc-off", layer != Some(id));
            }
        }
        if let Some(l) = layer {
            ui.layer_seg.set(l);
        }
        let pct = (e * 100.0).round();
        if (ui.explode.value() - pct).abs() > 0.5 {
            ui.explode.set_value(pct);
        }
        set_text(&ui.explode_out, &F::pct(Some(pct), 0));
        let three = self.three();
        if let Some(v) = &three {
            let cur = v.current_view();
            for (id, ..) in VIEWS {
                if let Some(b) = ui.angle_seg.button(id) {
                    class(&b, "pc-off", cur != Some(id));
                }
            }
            if let Some(c) = cur {
                ui.angle_seg.set(c);
            }
            let d = v.describe();
            if *self.described.borrow() != d {
                v.area.update_property(&[gtk::accessible::Property::Description(&d)]);
                *self.described.borrow_mut() = d;
            }
        }
        self.quiet.set(was);
        let focus = self.focused();
        let out = if level.is_some() { tr!("Vis hele delen") } else { tr!("Vis hele PC-en") };
        ui.back.set_visible(focus.is_some() && solo.is_none());
        set_text(&ui.back_text, out);
        set_text(&ui.d_zoom_text, if focus.is_some() { out } else { tr!("Zoom inn") });
        let open = level.is_some();
        set_text(
            &ui.keys,
            match (three.is_some(), open) {
                _ if step || open || solo.is_some() => guide::keys(three.is_some(), solo.is_some(), step && !open),
                (true, _) => tr!("Dra for å vri · rull for zoom · dobbeltklikk for å åpne"),
                (false, _) => tr!("Dra for å flytte · rull for zoom · dobbeltklikk for å åpne"),
            },
        );
        self.caption();
    }

    /// Stien øverst i scenen og tittelen: «← Hele PC-en › Hovedkort › Prosessor».
    fn render_crumbs(self: &Rc<Self>) {
        let ui = &self.ui;
        clear(&ui.crumbs);
        let open: Vec<Target> = self.open.borrow().iter().map(|l| l.at).collect();
        ui.crumbs.set_visible(!open.is_empty());
        ui.corner.set_can_target(!open.is_empty());
        set_text(&ui.title, &open.last().map_or_else(|| tr!("Hele PC-en").to_string(), |t| self.name_of(*t)));
        let Some((last, before)) = open.split_last() else { return };
        for (i, name) in std::iter::once(tr!("Hele PC-en").to_string()).chain(before.iter().map(|t| self.name_of(*t))).enumerate() {
            let b = button(if i == 0 { Some("arrow-left") } else { None }, Some(&name), &["sm", "stage-back"]);
            let w = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                if let Some(p) = w.upgrade() {
                    p.close_to(i);
                }
            });
            ui.crumbs.append(&b);
        }
        let here = label(&self.name_of(*last), &["stage-chip"]);
        here.set_ellipsize(gtk::pango::EllipsizeMode::End);
        here.set_valign(gtk::Align::Center);
        ui.crumbs.append(&here);
    }

    // ---- Innsiden ----

    fn level(&self) -> Option<Depth> {
        self.open.borrow().last().copied()
    }

    /// Komponenten som er åpnet.
    fn opened(&self) -> Option<Target> {
        self.level().map(|l| l.at)
    }

    /// Det detaljene handler om: det som er valgt, ellers det som er åpnet.
    fn shown(&self) -> Option<Target> {
        self.selected.get().or(self.opened())
    }

    /// Komponenten som kan åpnes fra det som vises, når det ikke alt er åpent.
    fn way_in(&self) -> Option<Target> {
        self.shown().and_then(Target::inside).filter(|t| Some(t.outer()) != self.opened())
    }

    /// Åpner komponenten og velger smådelen `t` peker på.
    fn open(self: &Rc<Self>, t: Target) {
        let at = t.outer();
        self.set_solo(None);
        if self.opened() != Some(at) {
            let e = 1.0;
            self.open.borrow_mut().push(Depth { at, from: self.selected.get(), e });
            self.show_inside(at, e);
        }
        self.select(t.sub.map(|_| t));
    }

    fn show_inside(self: &Rc<Self>, at: Target, e: f64) {
        self.hovered(None, 0.0, 0.0);
        self.selected.set(None);
        self.flat.open(Some(at), e);
        if let Some(v) = self.view.borrow().clone() {
            v.open(Some(at), e);
        }
        self.after_open();
    }

    /// Ett nivå tilbake. Det som var valgt før, er valgt igjen.
    fn back(self: &Rc<Self>) {
        let n = self.open.borrow().len();
        self.close_to(n.saturating_sub(1));
    }

    fn close_to(self: &Rc<Self>, n: usize) {
        let gone: Vec<Depth> = {
            let mut o = self.open.borrow_mut();
            let n = n.min(o.len());
            o.drain(n..).collect()
        };
        let Some(first) = gone.first() else { return };
        self.set_solo(None);
        match self.level() {
            Some(l) => self.show_inside(l.at, l.e),
            None => {
                self.hovered(None, 0.0, 0.0);
                self.selected.set(None);
                self.flat.open(None, 0.0);
                if let Some(v) = self.view.borrow().clone() {
                    v.open(None, 0.0);
                }
                self.after_open();
            }
        }
        self.select(first.from.filter(|t| self.has(*t)));
    }

    fn after_open(self: &Rc<Self>) {
        self.ui.d_scroll.vadjustment().set_value(0.0);
        self.sync_layers();
        self.rebuild_list();
        self.render_crumbs();
        self.render_guide();
        self.sync_view_state();
        self.ui.list_scroll.vadjustment().set_value(0.0);
    }

    /// Glideren for det som er åpnet.
    fn set_inner(&self, e: f64, follow: bool) {
        if let Some(l) = self.open.borrow_mut().last_mut() {
            l.e = e;
        }
        self.flat.set_explode(e, follow);
        if let Some(v) = self.view.borrow().clone() {
            v.set_explode(e, follow);
        }
        self.sync_view_state();
    }

    /// Finnes delen nå? Disker modellen ikke har plass til, regnes med.
    fn has(&self, t: Target) -> bool {
        match t.sub {
            Some(_) => self.opened() == Some(t.outer()),
            None => t.unit < self.units(t.comp) && (pc3d::disk_kind(t.comp).is_some() || self.cfg.borrow().comps().contains(&t.comp)),
        }
    }

    /// Antallet av en del: alle diskene som er funnet, ellers modellens.
    fn units(&self, c: Comp) -> u8 {
        let n = self.cfg.borrow().units(c);
        match pc3d::disk_kind(c) {
            Some(k) if self.app.settings().pc_view.disks != "manual" => self.found.borrow().disks.map_or(n, |d| n.max(d[k].min(99) as u8)),
            _ => n,
        }
    }

    /// Modellen har plass til delen.
    fn in_model(&self, t: Target) -> bool {
        t.unit < self.cfg.borrow().units(t.comp)
    }

    /// Den virkelige disken bak en disk i modellen.
    fn disk_of(&self, t: Target) -> Option<Rc<Disk>> {
        self.disks.borrow()[pc3d::disk_kind(t.comp)?].get(usize::from(t.unit))?.clone()
    }

    /// Navnet på delen i listen, stien og verktøytipset.
    fn name_of(&self, t: Target) -> String {
        if let Some(s) = t.sub {
            return s.name().to_string();
        }
        let many = self.units(t.comp) > 1;
        let nr = usize::from(t.unit) + 1;
        match t.comp {
            Comp::Ram if many => trf!("Minnebrikke {nr}", nr = nr),
            c if pc3d::disk_kind(c).is_some() => self.disk_of(t).map(|d| d.model.trim().to_string()).filter(|m| !m.is_empty()).unwrap_or_else(|| if many { format!("{} {nr}", c.name()) } else { c.name().to_string() }),
            c => c.name().to_string(),
        }
    }

    fn caption(&self) {
        let c = self.hover.get().or(self.selected.get());
        let t = match c {
            Some(c) => join([Some(self.name_of(c)), self.about(c)]).unwrap_or_default(),
            None if self.opened().is_some() => self.opened().and_then(|t| join([Some(self.name_of(t)), self.about(t)])).unwrap_or_default(),
            None => {
                let s = self.setup();
                let cfg = self.cfg.borrow();
                let cool = if cfg.aio { format!("{} {}\u{202f}mm", cooler_name(&s.cooler), cfg.radiator) } else { cooler_name("air").to_string() };
                format!("{} · {cool}", form_name(&s.form))
            }
        };
        set_text(&self.ui.caption, &t);
    }

    fn focused(&self) -> Option<Target> {
        match self.three() {
            Some(v) => v.focused(),
            None => self.flat.focused(),
        }
    }

    fn set_layer(&self, e: f64, hide: Hide, follow: bool) {
        self.explode.set(e);
        if self.hide.replace(hide) != hide {
            self.sync_layers();
        }
        self.flat.set_explode(e, follow);
        self.flat.set_hide(hide);
        if let Some(v) = self.view.borrow().clone() {
            v.set_explode(e, follow);
            v.set_hide(hide);
        }
        self.sync_view_state();
        self.render_hint();
    }

    fn reset(&self) {
        if self.guide.solo().is_some() {
            self.flat.reset_zoom();
            if let Some(v) = self.three() {
                v.reset_solo();
            }
            return;
        }
        self.focus_on(None);
        if self.guide.on() && self.opened().is_none() {
            self.flat.reset_zoom();
            if let Some(v) = self.three() {
                v.reset_guide();
            }
            return;
        }
        if self.opened().is_some() {
            self.set_inner(1.0, false);
        } else {
            self.set_layer(0.0, Hide::None, false);
        }
        if let Some(v) = self.three() {
            v.reset_view();
        }
    }

    fn focus_on(&self, t: Option<Target>) {
        let t = t.filter(|t| t.sub.is_some() || self.in_model(*t));
        if let Some(c) = t.filter(|t| t.sub.is_none()).map(|t| t.comp) {
            // Det som sitter under noe annet, må fram før det er noe å se på.
            if self.hide.get().hides(c) {
                self.set_layer(self.explode.get(), Hide::None, false);
            }
            // I 3D løses det som er i veien, opp av seg selv.
            if self.covered(c) && self.three().is_none() {
                self.set_layer(1.0, self.hide.get(), false);
            }
        }
        self.flat.focus_on(t);
        if let Some(v) = self.view.borrow().clone() {
            v.focus_on(t);
        }
        self.sync_view_state();
    }

    /// Delen ligger under en annen så lenge maskinen er samlet.
    fn covered(&self, c: Comp) -> bool {
        self.explode.get() < 0.6 && !self.guide.on() && matches!(c, Comp::Cpu | Comp::Socket | Comp::Nvme)
    }

    fn select(self: &Rc<Self>, c: Option<Target>) {
        let c = c.filter(|c| self.has(*c));
        if let Some(x) = c
            && self.opened().is_none()
            && self.hide.get().hides(x.comp)
        {
            self.set_layer(self.explode.get(), Hide::None, false);
        }
        if self.selected.replace(c) != c {
            self.ui.d_scroll.vadjustment().set_value(0.0);
        }
        self.flat.select(c);
        if let Some(v) = self.view.borrow().clone() {
            v.select(c);
        }
        for r in self.rows.borrow().iter() {
            let on = Some(r.at) == c;
            if r.btn.is_active() != on {
                r.btn.set_active(on);
            }
            if on {
                self.reveal(&r.btn);
            }
        }
        if self.guide.solo().is_some() {
            // En annen del i listen tar plassen til den som var alene.
            self.set_solo(c.filter(|t| t.sub.is_some() || self.in_model(*t)));
        }
        self.sync_solo();
        self.render_detail();
        self.caption();
    }

    /// Ruller raden fram i listen (ikke hele siden).
    fn reveal(&self, b: &gtk::ToggleButton) {
        let Some(r) = b.compute_bounds(&self.ui.list) else { return };
        let a = self.ui.list_scroll.vadjustment();
        let (y, h) = (f64::from(r.y()), f64::from(r.height()));
        if y < a.value() || y + h > a.value() + a.page_size() {
            a.set_value(y - (a.page_size() - h) / 2.0);
        }
    }

    fn clicked(self: &Rc<Self>, c: Option<Target>, double: bool) {
        if self.guide.solo().is_some() {
            // Delen er alt som er der. Dobbeltklikk retter den opp igjen.
            if double {
                self.reset();
            }
            return;
        }
        if double {
            match c {
                Some(t) => {
                    self.select(c);
                    match t.inside().filter(|i| Some(i.outer()) != self.opened()) {
                        Some(i) => self.open(i),
                        None => self.toggle_solo(),
                    }
                }
                None => self.reset(),
            }
            return;
        }
        // Et nytt klikk på den valgte delen lar den stå, så dobbeltklikk virker.
        self.select(c);
        if self.ui.custom_btn.is_active() && c.is_some() {
            self.ui.custom_btn.set_active(false);
        }
    }

    fn hovered(&self, c: Option<Target>, x: f32, y: f32) {
        // Ton ned forklaringen når pekeren treffer en del bak den,
        // for eksempel radiatoren som er trukket ut av bakveggen.
        let legend = &self.ui.legend.root;
        if legend.is_visible() || legend.opacity() < 1.0 {
            let behind = c.is_some() && legend.compute_bounds(&self.ui.stage)
                .is_some_and(|r| r.contains_point(&gtk::graphene::Point::new(x, y)));
            legend.set_opacity(if behind { 0.1 } else { 1.0 });
        }
        if self.hover.replace(c) != c {
            for r in self.rows.borrow().iter() {
                class(&r.btn, "hover", Some(r.at) == c);
            }
            self.caption();
        }
        let Some(c) = c else {
            self.hide_tip();
            return;
        };
        set_text(&self.ui.tip_name, &self.name_of(c));
        let v = if c.sub.is_some() { String::new() } else { join([self.about(c), Some(self.short(c))]).unwrap_or_default() };
        set_text(&self.ui.tip_value, &v);
        self.ui.tip_value.set_visible(!v.is_empty());
        let t = &self.ui.tip_box;
        t.set_visible(true);
        // GTK tar med margene fra forrige treff. Uten fratrekk kan tipset
        // bytte side for hvert musevarsel, selv på nøyaktig samme sted.
        let measured = t.measure(gtk::Orientation::Horizontal, -1).1;
        let w = measured - t.margin_start();
        let h = t.measure(gtk::Orientation::Vertical, measured).1 - t.margin_top();
        let (sw, sh) = (self.ui.stage.width(), self.ui.stage.height());
        let mut px = x as i32 + 16;
        if px + w > sw - 6 {
            px = x as i32 - w - 12;
        }
        let mut py = y as i32 + 14;
        if py + h > sh - 6 {
            py = y as i32 - h - 10;
        }
        t.set_margin_start(px.max(4));
        t.set_margin_top(py.max(4));
    }

    fn hide_tip(&self) {
        self.ui.tip_box.set_visible(false);
    }

    fn key(self: &Rc<Self>, k: &Key) -> bool {
        if k.typing || k.ctrl || k.alt {
            return false;
        }
        if self.guide_key(k) {
            return true;
        }
        if k.key == gdk::Key::Escape {
            if self.focused().is_some() {
                self.focus_on(None);
                return true;
            }
            if self.selected.get().is_some() {
                self.select(None);
                return true;
            }
            if self.opened().is_some() {
                self.back();
                return true;
            }
            if self.guide.on() {
                self.stop_guide();
                return true;
            }
            return false;
        }
        if matches!(k.key, gdk::Key::Return | gdk::Key::KP_Enter) {
            // Bare når scenen har tastaturet; ellers hører tasten til knappen.
            let here = self.flat.area.has_focus() || self.view.borrow().as_ref().is_some_and(|v| v.area.has_focus());
            let Some(t) = self.way_in().filter(|_| here) else { return false };
            self.open(t);
            return true;
        }
        let plus = matches!(k.key, gdk::Key::plus | gdk::Key::equal | gdk::Key::KP_Add);
        if plus || matches!(k.key, gdk::Key::minus | gdk::Key::KP_Subtract) {
            let f = if plus { 1.15 } else { 1.0 / 1.15 };
            match self.three() {
                Some(v) => v.zoom_by(f as f32),
                None => self.flat.zoom_by(f),
            }
            return true;
        }
        if matches!(k.key, gdk::Key::_0 | gdk::Key::KP_0) {
            self.reset();
            return true;
        }
        let step = if k.shift { 15.0 } else { 5.0 };
        let (x, y) = match k.key {
            gdk::Key::Left => (-1.0, 0.0),
            gdk::Key::Right => (1.0, 0.0),
            gdk::Key::Up => (0.0, 1.0),
            gdk::Key::Down => (0.0, -1.0),
            _ => return false,
        };
        match self.three() {
            Some(v) => v.rotate_by(x * step, y * step),
            None => self.flat.pan_by(f64::from(-x * step) * 6.0, f64::from(y * step) * 6.0),
        }
        true
    }

    // ---- Løkka ----

    fn kick(self: &Rc<Self>) {
        if !self.active() || self.ticking.replace(true) {
            return;
        }
        self.last_us.set(0);
        let w = Rc::downgrade(self);
        self.ui.stage.add_tick_callback(move |_, clock| {
            let Some(p) = w.upgrade() else { return glib::ControlFlow::Break };
            if p.step(clock.frame_time()) {
                glib::ControlFlow::Continue
            } else {
                p.ticking.set(false);
                glib::ControlFlow::Break
            }
        });
    }

    fn step(self: &Rc<Self>, now_us: i64) -> bool {
        if !self.active() {
            return false;
        }
        crate::maal::count("lokke-pc");
        let last = self.last_us.get();
        if crate::widgets::cairo_renderer() && last > 0 && now_us - last < 30_000 {
            if let Some(v) = self.view.borrow().as_ref() {
                v.poll();
            }
            return true;
        }
        self.last_us.set(now_us);
        let dt = if last > 0 { ((now_us - last) as f64 / 1e6).min(0.1) } else { 1.0 / 60.0 };
        let Some(v) = self.three() else {
            let busy = self.flat.advance(dt);
            self.sync_play();
            return busy;
        };
        let busy = v.advance();
        self.sync_play();
        if v.slow() && self.motion() == Level::Full && !self.slow_warned.replace(true) {
            let w = Rc::downgrade(self);
            glib::idle_add_local_once(move || {
                if let Some(p) = w.upgrade() {
                    p.ensure_renderer();
                    p.app.toast(crate::toast::Toast::new(tr!("PC-en vises i 2D")).body(tr!("Grafikken tegnet 3D for tregt. Velg 3D over scenen for å prøve igjen.")));
                }
            });
        }
        busy || !v.ready()
    }

    // ---- Tallene ----

    /// En ny prøve: listen, detaljene, pumpeskjermen og viftefarten.
    fn live(self: &Rc<Self>) {
        // Skjermkortet kan dukke opp etter at siden er bygd.
        if self.find() != *self.found.borrow() {
            self.sync_setup();
        }
        for r in self.rows.borrow().iter() {
            set_text(&r.value, &self.row_value(r.at));
        }
        self.render_facts();
        self.sync_heat();
        let (cpu_temp, gpu_temp, fans) = {
            let d = self.app.data.borrow();
            let (sys, gpu) = (sys_of(&d), gpu_of(&d));
            (sys.and_then(|s| s.cpu.temp), gpu.and_then(|g| g.temp), pc3d::spin::read(gpu, sys.map_or(&[], |s| &s.hwmon)))
        };
        let temp = cpu_temp.map(|t| F::temp(Some(t), 0));
        self.flat.show_fans(&fans);
        if self.fans.replace(fans) != fans {
            self.render_hint();
        }
        if let Some(v) = self.view.borrow().clone() {
            v.set_lcd(temp.clone());
            v.show_fans(&pc3d::spin::for_3d(fans, cpu_temp, gpu_temp));
        }
        self.flat.set_lcd(temp);
    }

    /// Modellnavnet på delen, når det finnes.
    fn model_of(&self, t: Target) -> Option<String> {
        if pc3d::disk_kind(t.comp).is_some() {
            return self.disk_of(t).map(|d| d.model.trim().to_string()).filter(|m| !m.is_empty());
        }
        let c = t.comp;
        let l = self.labels.borrow();
        let s = Some;
        match c {
            Comp::Cpu | Comp::Socket => s(l.cpu.clone()),
            Comp::Gpu => s(l.gpu.clone()),
            Comp::Board => s(l.board.clone()),
            Comp::Chipset => s(l.chipset.clone()),
            Comp::Psu => s(l.psu.clone()),
            _ => None,
        }
        .filter(|t| !t.trim().is_empty())
    }

    /// Det som står etter navnet i bildeteksten og verktøytipset.
    fn about(&self, t: Target) -> Option<String> {
        if t.sub.is_some() {
            return Some(self.name_of(t.outer()));
        }
        if let Some(d) = self.disk_of(t) {
            return join([Some(d.name.clone()), d.size.map(disk::disk_bytes)]);
        }
        if t.comp == Comp::Socket { self.model_of(Comp::Cpu.into()) } else { self.model_of(t) }
    }

    /// Tallet i listen. Like brikker får ikke det samme tallet hver.
    fn row_value(&self, t: Target) -> String {
        if t.sub.is_some() || (t.comp == Comp::Ram && self.units(Comp::Ram) > 1) { String::new() } else { self.short(t) }
    }

    /// Det korte tallet i listen og verktøytipset.
    fn short(&self, t: Target) -> String {
        let data = self.app.data.borrow();
        if let Some(d) = self.disk_of(t) {
            let temp = sample_of(&data, &d).and_then(|x| x.temp).map(|v| F::temp(Some(v), 0));
            return temp.or_else(|| d.size.map(disk::disk_bytes)).unwrap_or_default();
        }
        let c = t.comp;
        let (sys, gpu) = (sys_of(&data), gpu_of(&data));
        let cfg = self.cfg.borrow();
        let t = match c {
            Comp::Cpu | Comp::Pump => F::temp(sys.and_then(|s| s.cpu.temp), 0),
            Comp::Gpu => F::temp(gpu.and_then(|s| s.temp), 0),
            Comp::Ram => sys.and_then(|s| s.mem.used_kb.zip(s.mem.total_kb)).map(|(u, t)| F::pct(Some(u / t * 100.0), 0)).unwrap_or_default(),
            Comp::Psu => F::watt(Some(f64::from(self.labels.borrow().psu_w)), 0),
            Comp::Radiator => format!("{}\u{202f}mm", cfg.radiator),
            _ => String::new(),
        };
        if t == F::DASH { String::new() } else { t }
    }

    fn part_w(&self, p: Part, r: &mut Rows, name: &str) {
        let m = self.app.watt.borrow();
        if let Some(row) = m.last.as_ref().map(|b| b.row(p)) {
            let src = if row.source == Source::Measured { Src::Measured } else { Src::Computed };
            r.add(src, name, row.w.map(|w| F::watt(Some(w), if w < 10.0 { 1 } else { 0 })));
        }
    }

    /// Alt appen vet om en del, etter hvor det kommer fra.
    fn facts_of(&self, t: Target) -> Facts {
        if t.sub.is_some() {
            return self.sub_facts(t);
        }
        let c = t.comp;
        use Src::{Computed, Measured, Setup as Own, System};
        let mut r = Rows::default();
        let data = self.app.data.borrow();
        let (sys, g) = (sys_of(&data), gpu_of(&data));
        let system = self.system.borrow();
        let (cpu, board) = (&system["cpu"], &system["board"]);
        let s = self.setup();
        let cfg = self.cfg.borrow();
        let n = |v: f64| F::num(Some(v), 0);
        let cpu_temp = || sys.as_ref().and_then(|s| s.cpu.temp).map(|t| F::temp(Some(t), 1));
        let fans = |k: usize, mm: f64| format!("{k} × {}\u{202f}mm", n(mm));
        match c {
            Comp::Cpu => {
                if let Some(x) = &sys {
                    r.add(Measured, tr!("Temperatur"), cpu_temp());
                    r.add(Measured, tr!("Last"), Some(F::pct(x.cpu.load, 0)));
                    let top = x.cpu.core_mhz.iter().flatten().copied().fold(0.0, f64::max);
                    r.add(Measured, tr!("Raskeste kjerne"), (top > 0.0).then(|| F::mhz(Some(top))));
                }
                self.part_w(Part::Cpu, &mut r, tr!("Effekt"));
                let count = cpu["cores"].as_i64().zip(cpu["threads"].as_i64());
                r.add(System, tr!("Kjerner og tråder"), count.map(|(k, t)| format!("{} · {}", trn!(k, "{antall} kjerne", "{antall} kjerner", antall = n(k as f64)), trn!(t, "{antall} tråd", "{antall} tråder", antall = n(t as f64)))));
                r.add(System, tr!("Kodenavn"), join([st(&cpu["codename"]["name"]), st(&cpu["codename"]["process"])]));
            }
            Comp::Socket => {
                r.add(System, tr!("Sokkel"), st(&cpu["codename"]["socket"]));
                r.add(System, tr!("Prosessor"), self.model_of(Comp::Cpu.into()));
            }
            Comp::Gpu | Comp::Pcie => {
                if let Some(x) = &g {
                    if c == Comp::Gpu {
                        r.add(Measured, tr!("Temperatur"), Some(F::temp(x.temp, 0)));
                        r.add(Measured, tr!("Last"), Some(F::pct(x.gpu_util, 0)));
                        r.add(Measured, tr!("Effekt"), x.power.map(|p| match x.power_limit {
                            Some(l) => trf!("{brukt} av {totalt}", brukt = F::watt(Some(p), 0), totalt = F::watt(Some(l), 0)),
                            None => F::watt(Some(p), 0),
                        }));
                        r.add(Measured, tr!("Kjerneklokke"), Some(F::mhz(x.core_clock)));
                        r.add(Measured, tr!("Minneklokke"), Some(F::mhz(x.mem_clock)));
                        let rpm = x.fan_rpm.iter().flatten().copied().fold(None::<f64>, |a, b| Some(a.map_or(b, |a| a.max(b))));
                        r.add(Measured, tr!("Vifter"), join([Some(F::pct(x.fan, 0)), rpm.map(|v| F::rpm(Some(v)))]));
                        r.add(Measured, tr!("Videominne"), x.vram_used.zip(x.vram_total).map(|(u, t)| trf!("{brukt} av {totalt}", brukt = F::mib(Some(u), Some(1), None), totalt = F::mib(Some(t), Some(1), None))));
                    } else {
                        r.add(Measured, tr!("PCIe-forbindelse nå"), x.pcie_gen.zip(x.pcie_width).map(|(a, b)| format!("{} x{}", n(a), n(b))));
                    }
                }
                let max = self.app.statics().and_then(|s| s.pcie_gen_max.zip(s.pcie_width_max));
                if c == Comp::Pcie {
                    r.add(System, tr!("Skjermkort"), self.model_of(Comp::Gpu.into()));
                }
                r.add(System, tr!("PCIe på det meste"), max.map(|(a, b)| format!("{} x{}", n(a), n(b))));
                if c == Comp::Gpu {
                    r.add(Own, tr!("Vifter i modellen"), Some(if s.gpu == "auto" { trf!("Auto ({antall})", antall = cfg.gpu_fans) } else { cfg.gpu_fans.to_string() }));
                }
            }
            Comp::Ram | Comp::DimmSlots => {
                if c == Comp::Ram && let Some(m) = sys.as_ref().map(|s| &s.mem) {
                    r.add(Measured, tr!("Brukt"), m.used_kb.zip(m.total_kb).map(|(u, t)| format!("{} · {}", F::kb(Some(u), 1), F::pct(Some(u / t * 100.0), 0))));
                    r.add(Measured, tr!("Tilgjengelig"), m.available_kb.map(|v| F::kb(Some(v), 1)));
                }
                let total = sys.as_ref().and_then(|s| s.mem.total_kb).or_else(|| system["memTotalKB"].as_f64());
                r.add(System, tr!("Totalt"), total.map(|t| F::kb(Some(t), 1)));
                r.add(System, tr!("Brikker funnet"), board["spd"]["chips"].as_u64().filter(|v| *v > 0).map(|v| v.to_string()));
                if c == Comp::Ram {
                    self.part_w(Part::Ram, &mut r, tr!("Effekt"));
                }
                r.add(Own, tr!("Brikker i modellen"), Some(cfg.ram.to_string()));
            }
            Comp::Board | Comp::Bios | Comp::Chipset | Comp::Io | Comp::Battery | Comp::Headers | Comp::Audio => {
                if matches!(c, Comp::Board | Comp::Io) {
                    r.add(System, tr!("Produsent"), st(&board["board_vendor"]));
                    r.add(System, tr!("Modell"), st(&board["board_name"]));
                }
                if c == Comp::Board {
                    r.add(System, tr!("Versjon"), st(&board["board_version"]));
                }
                if matches!(c, Comp::Board | Comp::Chipset) {
                    r.add(System, tr!("Brikkesett"), st(&system["pci"]["chipset"]));
                }
                if matches!(c, Comp::Board | Comp::Bios) {
                    r.add(System, "BIOS", join([st(&board["bios_vendor"]), st(&board["bios_version"])]));
                    r.add(System, tr!("BIOS-dato"), st(&board["bios_date"]));
                }
                if c == Comp::Board {
                    self.part_w(Part::Board, &mut r, tr!("Hovedkort og vifter"));
                    r.add(Own, tr!("Format"), Some(form_name(&s.form).into()));
                    r.add(Own, tr!("Kretskort (PCB)"), Some(pcb_name(&s.pcb).into()));
                }
            }
            Comp::Vrm | Comp::Power | Comp::Eps => self.part_w(Part::Cpu, &mut r, tr!("Prosessoren trekker")),
            Comp::Psu | Comp::Cables | Comp::Atx24 => {
                let m = self.app.watt.borrow();
                if let Some(b) = &m.last {
                    r.add(Measured, tr!("Målt effekt i komponentene"), b.measured_w.map(|w| F::watt(Some(w), 0)));
                    r.add(Computed, tr!("Ut til komponentene"), Some(F::watt(Some(b.dc_w), 0)));
                    if c == Comp::Psu {
                        r.add(Computed, tr!("Fra vegguttaket"), Some(F::watt(Some(b.wall_w), 0)));
                        r.add(Computed, tr!("Belastning"), Some(F::pct(Some(b.dc_w / f64::from(s.psu_w.max(1)) * 100.0), 0)));
                    }
                }
                if c == Comp::Psu {
                    r.add(Own, tr!("Modell"), Some(s.psu_name.clone()));
                    r.add(Own, tr!("Nominell effekt"), Some(F::watt(Some(f64::from(s.psu_w)), 0)));
                }
            }
            Comp::Nvme | Comp::Ssd | Comp::Hdd => {
                if let Some(d) = self.disk_of(t) {
                    self.disk_facts(&d, &mut r, |_| true);
                }
                if s.disks == "manual" {
                    r.add(Own, tr!("Antall i modellen"), Some(cfg.units(c).to_string()));
                }
            }
            Comp::M2 | Comp::Sata => {
                let slots: &[usize] = if c == Comp::M2 { &[0] } else { &[1, 2] };
                let list = system["disks"]["disks"].as_array().cloned().unwrap_or_default();
                for d in list.iter().filter(|d| pc3d::internal(d) && slots.contains(&pc3d::disk_slot(d))) {
                    let dev = st(&d["name"]).or_else(|| st(&d["dev"])).or_else(|| st(&d["id"])).unwrap_or_default();
                    r.add(System, &dev, join([st(&d["model"]), d["size"].as_f64().map(|b| F::bytes(Some(b), 0))]));
                    let live = sys.as_ref().and_then(|s| s.disks.iter().find(|x| Some(x.id.as_str()) == d["id"].as_str() || x.name == dev));
                    if let Some(x) = live {
                        r.add(Measured, &dev, join([x.temp.map(|t| F::temp(Some(t), 0)), x.busy.map(|b| trf!("{prosent} aktiv", prosent = F::pct(Some(b), 0)))]));
                    }
                }
            }
            Comp::Pump | Comp::Hoses | Comp::Radiator | Comp::Push | Comp::Pull | Comp::AirCooler => {
                r.add(Measured, tr!("Prosessortemperatur"), cpu_temp());
                self.part_w(Part::Cpu, &mut r, tr!("Prosessoren trekker"));
                r.add(Own, tr!("Kjøler"), Some(cooler_name(&s.cooler).into()));
                if cfg.aio {
                    let rad = pc3d::layout::radiator(cfg.radiator);
                    if matches!(c, Comp::Push | Comp::Pull) {
                        r.add(Own, tr!("Vifter"), Some(fans(rad.fans, rad.fan)));
                    } else {
                        r.add(Own, tr!("Radiator"), Some(format!("{}\u{202f}mm", cfg.radiator)));
                    }
                    r.add(Own, tr!("Plassering"), Some(place_name(&s.placement).into()));
                }
            }
            Comp::Fans => {
                // Viftene hovedkortet oppgir. Hvilken som sitter hvor, vet ikke appen.
                if let Some(x) = &sys {
                    for v in x.hwmon.iter().flat_map(|d| &d.sensors).filter(|v| v.kind == "fan" && v.value.is_some_and(|n| n > 0.0)).take(6) {
                        r.add(Measured, if v.label.is_empty() { &v.key } else { &v.label }, Some(F::rpm(v.value)));
                    }
                }
            }
            Comp::Case | Comp::Glass | Comp::Front | Comp::Top | Comp::Shroud => {
                r.add(Own, tr!("Format"), Some(form_name(&s.form).into()));
                r.add(Own, tr!("Kabinettfarge"), Some(color_name(&s.color).into()));
                r.add(Own, tr!("Aksentlys"), Some(light_name(&s.light).into()));
            }
        }
        r.done()
    }

    /// Alt appen vet om én disk. `want` velger radene (en smådel viser bare
    /// det som gjelder den).
    fn disk_facts(&self, d: &Disk, r: &mut Rows, want: impl Fn(Row) -> bool) {
        use Src::{Measured, System};
        let mut add = |k: Row, src: Src, name: &str, v: Option<String>| {
            if want(k) {
                r.add(src, name, v);
            }
        };
        let data = self.app.data.borrow();
        if let Some(x) = sample_of(&data, d) {
            add(Row::Temp, Measured, tr!("Temperatur"), x.temp.map(|t| F::temp(Some(t), 0)));
            add(Row::Speed, Measured, tr!("Leser nå"), x.read.map(|v| super::disker::mbps(Some(v))));
            add(Row::Speed, Measured, tr!("Skriver nå"), x.write.map(|v| super::disker::mbps(Some(v))));
            add(Row::Speed, Measured, tr!("Aktiv"), x.busy.map(|v| F::pct(Some(v), 0)));
        }
        add(Row::Name, System, tr!("Enhet"), Some(d.name.clone()));
        add(Row::Size, System, tr!("Kapasitet"), d.size.map(disk::disk_bytes));
        add(Row::Link, System, tr!("Grensesnitt"), iface(d));
        add(Row::Spin, System, tr!("Turtall"), d.rpm.filter(|v| *v > 0).map(|v| F::rpm(Some(f64::from(v)))));
        add(Row::Health, System, tr!("Helse (SMART)"), Some(health(d)));
        add(Row::Health, System, tr!("Driftstid"), d.smart.power_on_hours.map(|h| trf!("{antall} t", antall = F::num(Some(h), 0))));
        add(Row::Wear, System, tr!("Gjenværende levetid"), d.smart.life_left.map(|v| F::pct(Some(v), 0)));
        add(Row::Wear, System, tr!("Skrevet totalt"), d.smart.written.map(disk::disk_bytes));
    }

    /// Tallene som gjelder en smådel inni det som er åpnet. De er de samme
    /// som for hele delen; finnes det ingen, står bare forklaringen.
    fn sub_facts(&self, t: Target) -> Facts {
        use Src::{Computed, Measured, System};
        let Some(sub) = t.sub else { return vec![] };
        // Deler som også finnes i den ytre listen, har alt samlet der.
        let whole = match sub {
            Sub::BrdCpu => Some(Comp::Cpu),
            Sub::BrdSocket => Some(Comp::Socket),
            Sub::BrdRam => Some(Comp::Ram),
            Sub::BrdDimm => Some(Comp::DimmSlots),
            Sub::BrdX16 | Sub::GpuEdge => Some(Comp::Pcie),
            Sub::BrdM2 | Sub::BrdNvme => Some(Comp::M2),
            Sub::BrdSata => Some(Comp::Sata),
            Sub::BrdBios => Some(Comp::Bios),
            Sub::PchDie | Sub::PchSink => Some(Comp::Chipset),
            Sub::BrdIo => Some(Comp::Io),
            Sub::BrdAtx24 => Some(Comp::Atx24),
            Sub::SuperIo => Some(Comp::Fans),
            Sub::VrmCaps | Sub::VrmChokes | Sub::VrmFets | Sub::VrmPwm | Sub::VrmSink | Sub::BrdEps => Some(Comp::Vrm),
            Sub::RadPush => Some(Comp::Push),
            Sub::RadPull => Some(Comp::Pull),
            _ => None,
        };
        if let Some(c) = whole {
            return self.facts_of(c.into());
        }
        let mut r = Rows::default();
        if let Some(d) = self.disk_of(t) {
            let rows: &[Row] = match sub {
                Sub::HddPlatters => &[Row::Size, Row::Spin],
                Sub::HddSpindle => &[Row::Spin],
                Sub::HddArm | Sub::HddHead | Sub::HddCoil => &[Row::Speed],
                Sub::HddCtrl | Sub::FlashCtrl => &[Row::Temp, Row::Speed, Row::Health],
                Sub::Nand => &[Row::Size, Row::Wear],
                Sub::DriveConn | Sub::M2Edge => &[Row::Name, Row::Link],
                Sub::HddBody | Sub::M2Shield => &[Row::Temp],
                _ => &[],
            };
            self.disk_facts(&d, &mut r, |k| rows.contains(&k));
            return r.done();
        }
        let data = self.app.data.borrow();
        let (sys, g) = (sys_of(&data), gpu_of(&data));
        let system = self.system.borrow();
        match sub {
            Sub::CpuCcd | Sub::CpuDie => {
                let cpu = &system["cpu"];
                if let Some(x) = &sys {
                    r.add(Measured, tr!("Temperatur"), x.cpu.temp.map(|t| F::temp(Some(t), 1)));
                    r.add(Measured, tr!("Last"), Some(F::pct(x.cpu.load, 0)));
                    let top = x.cpu.core_mhz.iter().flatten().copied().fold(0.0, f64::max);
                    r.add(Measured, tr!("Raskeste kjerne"), (top > 0.0).then(|| F::mhz(Some(top))));
                }
                r.add(System, tr!("Kodenavn"), join([st(&cpu["codename"]["name"]), st(&cpu["codename"]["process"])]));
                r.add(System, tr!("Grupper med felles L3"), cpu["l3Groups"].as_array().filter(|g| !g.is_empty()).map(|g| g.len().to_string()));
            }
            Sub::CpuIhs | Sub::CpuTim | Sub::PumpPlate | Sub::PumpFins | Sub::PumpTop | Sub::PumpWheel | Sub::PumpMotor | Sub::AirBase | Sub::AirFan | Sub::RadFins | Sub::RadTubes | Sub::RadTanks => {
                r.add(Measured, tr!("Prosessortemperatur"), sys.as_ref().and_then(|s| s.cpu.temp).map(|t| F::temp(Some(t), 1)));
                self.part_w(Part::Cpu, &mut r, tr!("Prosessoren trekker"));
            }
            Sub::Fins | Sub::Pipes if t.comp == Comp::AirCooler => {
                r.add(Measured, tr!("Prosessortemperatur"), sys.as_ref().and_then(|s| s.cpu.temp).map(|t| F::temp(Some(t), 1)));
                self.part_w(Part::Cpu, &mut r, tr!("Prosessoren trekker"));
            }
            Sub::RamDram => {
                if let Some(m) = sys.as_ref().map(|s| &s.mem) {
                    r.add(Measured, tr!("Brukt i alt"), m.used_kb.zip(m.total_kb).map(|(u, t)| trf!("{brukt} av {totalt}", brukt = F::kb(Some(u), 1), totalt = F::kb(Some(t), 1))));
                }
            }
            Sub::RamSpd => r.add(System, tr!("Brikker funnet"), system["board"]["spd"]["chips"].as_u64().filter(|v| *v > 0).map(|v| v.to_string())),
            Sub::GpuDie | Sub::Fins | Sub::Pipes => {
                if let Some(x) = &g {
                    r.add(Measured, tr!("Temperatur"), Some(F::temp(x.temp, 0)));
                    r.add(Measured, tr!("Last"), Some(F::pct(x.gpu_util, 0)));
                    if sub == Sub::GpuDie {
                        r.add(Measured, tr!("Kjerneklokke"), Some(F::mhz(x.core_clock)));
                    }
                    r.add(Measured, tr!("Effekt"), Some(F::watt(x.power, 0)));
                }
            }
            Sub::GpuMem => {
                if let Some(x) = &g {
                    r.add(Measured, tr!("Videominne"), x.vram_used.zip(x.vram_total).map(|(u, t)| trf!("{brukt} av {totalt}", brukt = F::mib(Some(u), Some(1), None), totalt = F::mib(Some(t), Some(1), None))));
                    r.add(Measured, tr!("Minneklokke"), Some(F::mhz(x.mem_clock)));
                }
            }
            Sub::GpuFets | Sub::GpuCoils | Sub::GpuCaps | Sub::GpuPower => {
                if let Some(x) = &g {
                    r.add(Measured, tr!("Effekt"), Some(F::watt(x.power, 0)));
                }
            }
            Sub::GpuFans => {
                if let Some(x) = &g {
                    let rpm = x.fan_rpm.iter().flatten().copied().reduce(f64::max);
                    r.add(Measured, tr!("Vifter"), join([Some(F::pct(x.fan, 0)), rpm.map(|v| F::rpm(Some(v)))]));
                }
            }
            Sub::PsuInlet | Sub::PsuEmi | Sub::PsuPfc | Sub::PsuBulk | Sub::PsuPrimSink => {
                r.add(Computed, tr!("Fra vegguttaket"), self.app.watt.borrow().last.as_ref().map(|b| F::watt(Some(b.wall_w), 0)));
            }
            Sub::PsuTrafo | Sub::PsuSecSink | Sub::PsuCaps | Sub::PsuModular => {
                r.add(Computed, tr!("Ut til komponentene"), self.app.watt.borrow().last.as_ref().map(|b| F::watt(Some(b.dc_w), 0)));
            }
            _ => {}
        }
        r.done()
    }

    /// Hele maskinen, når ingen del er valgt.
    fn overview(&self) -> Facts {
        use Src::{Computed, Measured, Setup as Own, System};
        let mut r = Rows::default();
        let l = self.labels.borrow();
        let s = self.setup();
        let data = self.app.data.borrow();
        r.add(Measured, tr!("Prosessor"), sys_of(&data).and_then(|s| join([Some(F::temp(s.cpu.temp, 0)), Some(F::pct(s.cpu.load, 0))])));
        r.add(Measured, tr!("Skjermkort"), gpu_of(&data).and_then(|g| join([Some(F::temp(g.temp, 0)), Some(F::watt(g.power, 0))])));
        r.add(System, tr!("Hovedkort"), Some(l.board.clone()));
        r.add(System, tr!("Prosessor"), Some(l.cpu.clone()));
        r.add(System, tr!("Skjermkort"), Some(l.gpu.clone()));
        r.add(System, tr!("Minne"), sys_of(&data).and_then(|s| s.mem.total_kb).map(|t| F::kb(Some(t), 1)));
        r.add(Computed, tr!("Fra vegguttaket"), self.app.watt.borrow().last.as_ref().map(|b| F::watt(Some(b.wall_w), 0)));
        r.add(Own, tr!("Strømforsyning"), join([Some(s.psu_name.clone()), Some(F::watt(Some(f64::from(s.psu_w)), 0))]));
        r.done()
    }

    fn render_detail(&self) {
        let ui = &self.ui;
        let sel = self.selected.get();
        let open = self.opened();
        let at = self.shown();
        ui.d_close.set_visible(sel.is_some());
        let way = self.way_in();
        set_text(&ui.d_inside_text, if way.is_some() { tr!("Åpne innsiden") } else { tr!("Lukk innsiden") });
        for (b, on) in [
            (&ui.d_inside, way.is_some() || (open.is_some() && sel.is_none())),
            (&ui.d_zoom, self.guide.solo().is_none() && sel.is_some_and(|t| t.sub.is_some() || self.in_model(t))),
            (&ui.d_open, at.is_some()),
        ] {
            b.set_visible(on);
            if let Some(slot) = b.parent() {
                slot.set_visible(on);
            }
        }
        class(&ui.d_inside, "suggested", way.is_some());
        match at {
            Some(t) => {
                ui.d_icon.set_icon(t.icon());
                set_text(&ui.d_name, t.sub.map_or(t.comp.name(), |s| s.name()));
                let group = if t.sub.is_some() {
                    join([Some(t.comp.name().to_string()), self.model_of(t.outer())])
                } else {
                    let nr = self.units(t.comp);
                    let which = (nr > 1).then(|| trf!("{nr} av {antall}", nr = usize::from(t.unit) + 1, antall = nr));
                    join([Some(t.comp.group().title().to_string()), self.disk_of(t).map(|d| d.name.clone()), which])
                };
                set_text(&ui.d_group, &group.unwrap_or_default());
                set_text(&ui.d_desc, t.desc());
                set_text(&ui.d_open_text, t.comp.page().1);
            }
            None => {
                ui.d_icon.set_icon("pc-case");
                set_text(&ui.d_name, tr!("Hele PC-en"));
                set_text(&ui.d_group, tr!("Ingen del valgt"));
                set_text(&ui.d_desc, tr!("Klikk på en del i visningen eller i listen for å se hva den gjør og hva appen vet om den. Dobbeltklikk for å åpne den og se delene inni."));
            }
        }
        ui.d_why.set_visible(at.is_some());
        // Navnet kan mangle; da vises linja ikke.
        let model = at.filter(|t| t.sub.is_none() && t.comp != Comp::Socket).and_then(|t| self.model_of(t));
        ui.d_model.set_visible(model.is_some());
        set_text(&ui.d_model, &model.unwrap_or_default());
        self.render_hint();
        self.render_facts();
    }

    fn render_hint(&self) {
        let sel = self.selected.get();
        let fan = sel.filter(|t| t.sub.is_none() || matches!(t.sub, Some(Sub::GpuFans | Sub::PsuFan | Sub::AirFan | Sub::RadPush | Sub::RadPull)));
        let three = self.three().is_some();
        let full = self.motion() == Level::Full;
        let fan = fan.filter(|_| full && (three || self.opened().is_some())).and_then(|t| fan_hint(t.comp, &self.fans.get(), &self.cfg.borrow(), three));
        let t = match sel {
            Some(t) if t.sub.is_some() && fan.is_some() => fan,
            _ if self.opened().is_some() => Some(tr!("Innmaten er en skjematisk modell. Antall, plassering og utforming varierer fra modell til modell.")),
            Some(t) if !self.in_model(t) => Some(tr!("Modellen har ikke plass til flere disker av denne typen, så denne står bare i listen. Den kan likevel åpnes.")),
            Some(t) if self.covered(t.comp) => Some(tr!("Delen ligger under kjølingen. Zoom inn, eller dra glideren mot høyre, så kommer den fram.")),
            None if full && three => Some(estimate_hint()),
            _ => fan,
        };
        self.ui.d_hint.set_visible(t.is_some());
        set_text(&self.ui.d_hint, t.unwrap_or_default());
    }

    fn render_facts(&self) {
        let facts = match self.shown() {
            Some(c) => self.facts_of(c),
            None => self.overview(),
        };
        let mut st = self.facts.borrow_mut();
        // De samme radene som sist: bare tallene som er endret, skrives.
        let same = st.0.len() == facts.len() && st.0.iter().zip(&facts).all(|(a, b)| a.0 == b.0 && a.1.iter().eq(b.1.iter().map(|x| &x.0)));
        if !same {
            let shape = facts.iter().map(|(s, r)| (*s, r.iter().map(|x| x.0.clone()).collect())).collect();
            let list = &self.ui.d_facts;
            clear(list);
            let mut vals = Vec::new();
            for (src, rows) in &facts {
                let h = hbox(0, &["pc-src"]);
                let t = label(src.title(), &["tag", if *src == Src::Measured { "ok" } else { "quiet" }]);
                t.set_tooltip_text(Some(src.tip()));
                h.append(&t);
                list.append(&h);
                for (n, _) in rows {
                    let row = hbox(10, &["pc-kv"]);
                    let k = label(n, &["muted"]);
                    // Navnet deles aldri inne i et ord; det er verdien som brytes.
                    k.set_wrap(true);
                    k.set_wrap_mode(gtk::pango::WrapMode::Word);
                    k.set_valign(gtk::Align::Start);
                    let v = label("", &["num"]);
                    v.set_wrap(true);
                    v.set_wrap_mode(gtk::pango::WrapMode::WordChar);
                    v.set_hexpand(true);
                    v.set_valign(gtk::Align::Start);
                    v.set_halign(gtk::Align::End);
                    v.set_xalign(1.0);
                    v.set_justify(gtk::Justification::Right);
                    v.set_selectable(false);
                    row.append(&k);
                    row.append(&v);
                    list.append(&row);
                    vals.push(v);
                }
            }
            *st = (shape, vals);
        }
        for (l, v) in st.1.iter().zip(facts.iter().flat_map(|(_, r)| r.iter().map(|x| &x.1))) {
            set_text(l, v);
        }
        self.ui.d_facts.set_visible(!facts.is_empty());
    }

    // ---- Listen ----

    /// Radene i listen: smådelene i det som er åpnet, ellers alle delene med
    /// hver disk og minnebrikke for seg.
    fn listed(&self) -> Vec<(String, Vec<Target>)> {
        if let Some(at) = self.opened() {
            let subs = pc3d::inside::plan(at, &self.cfg.borrow(), &self.labels.borrow()).subs();
            return vec![(at.comp.name().to_string(), subs.into_iter().map(|s| at.with(s)).collect())];
        }
        let comps = self.cfg.borrow().comps();
        GROUPS
            .iter()
            .map(|g| {
                let mine = comps.iter().copied().filter(|c| c.group() == *g);
                (g.title().to_string(), mine.flat_map(|c| (0..self.units(c)).map(move |u| Target::new(c, u))).collect::<Vec<_>>())
            })
            .filter(|(_, l)| !l.is_empty())
            .collect()
    }

    fn rebuild_list(self: &Rc<Self>) {
        let list = &self.ui.list;
        clear(list);
        let mut rows = Vec::new();
        for (title, mine) in self.listed() {
            heading(list, &title);
            for t in mine {
                let b = gtk::ToggleButton::new();
                b.add_css_class("part");
                b.add_css_class("flat");
                let r = hbox(8, &[]);
                r.append(&Icon::new(t.icon(), 15));
                let name = self.name_of(t);
                let n = label(&name, &["n"]);
                n.set_hexpand(true);
                n.set_ellipsize(gtk::pango::EllipsizeMode::End);
                r.append(&n);
                if !self.in_model(t) {
                    let out = label(tr!("Ikke i modellen"), &["tag", "quiet"]);
                    out.set_valign(gtk::Align::Center);
                    r.append(&out);
                }
                let v = label(&self.row_value(t), &["muted", "sm", "num"]);
                r.append(&v);
                b.set_child(Some(&r));
                if t.sub.is_none() && pc3d::disk_kind(t.comp).is_some() {
                    b.set_tooltip_text(join([Some(t.comp.name().to_string()), Some(name), self.about(t)]).as_deref());
                }
                b.set_active(self.selected.get() == Some(t));
                let w = Rc::downgrade(self);
                b.connect_clicked(move |_| {
                    if let Some(p) = w.upgrade() {
                        let off = p.selected.get() == Some(t);
                        if off {
                            p.focus_on(None);
                        }
                        p.select(if off { None } else { Some(t) });
                    }
                });
                let m = gtk::EventControllerMotion::new();
                let w = Rc::downgrade(self);
                m.connect_enter(move |_, _, _| {
                    if let Some(p) = w.upgrade() {
                        p.point_from_list(Some(t));
                    }
                });
                let w = Rc::downgrade(self);
                m.connect_leave(move |_| {
                    if let Some(p) = w.upgrade() {
                        p.point_from_list(None);
                    }
                });
                b.add_controller(m);
                list.append(&b);
                rows.push(ListRow { at: t, btn: b, value: v });
            }
        }
        *self.rows.borrow_mut() = rows;
    }

    fn point_from_list(&self, c: Option<Target>) {
        self.hover.set(c);
        self.flat.set_hover(c);
        if let Some(v) = self.view.borrow().clone() {
            v.set_hover(c);
        }
        self.caption();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gruppene_staar_i_fast_rekkefolge_uten_tomme_verdier() {
        let mut r = Rows::default();
        r.add(Src::Setup, "PSU", Some("CS650M".into()));
        r.add(Src::Measured, "Temp", Some(F::temp(None, 0)));
        r.add(Src::System, "Navn", None);
        r.add(Src::Computed, "Last", Some("40".into()));
        let f = r.done();
        assert_eq!(f.iter().map(|x| x.0).collect::<Vec<_>>(), [Src::Computed, Src::Setup], "en strek er ikke et tall");
        assert_eq!(join([Some("a".into()), None, Some(F::DASH.into()), Some("b".into())]).as_deref(), Some("a · b"));
        assert_eq!(join([None, Some(String::new())]), None);
    }

    #[test]
    fn disktemperaturene_staar_som_ett_tall_eller_et_spenn() {
        assert_eq!(span([].into_iter()), None);
        assert_eq!(span([38.0].into_iter()), Some(F::temp(Some(38.0), 0)));
        assert_eq!(span([38.0, 38.0].into_iter()), Some(F::temp(Some(38.0), 0)));
        assert_eq!(span([44.0, 31.0, 38.0].into_iter()), Some(format!("31–{}", F::temp(Some(44.0), 0))));
    }

    #[test]
    fn alle_valg_har_navn() {
        for (list, f) in [
            (&pcview::FORMS[..], form_name as fn(&str) -> &'static str),
            (&pcview::COOLERS[..], cooler_name),
            (&pcview::PLACEMENTS[..], place_name),
            (&pcview::COLORS[..], color_name),
            (&pcview::LIGHTS[..], light_name),
            (&pcview::PCBS[..], pcb_name),
            (&pcview::PRESETS[..], preset_name),
        ] {
            let mut n: Vec<&str> = list.iter().map(|x| f(x)).collect();
            n.sort_unstable();
            n.dedup();
            assert_eq!(n.len(), list.len(), "{list:?}");
        }
    }
}
