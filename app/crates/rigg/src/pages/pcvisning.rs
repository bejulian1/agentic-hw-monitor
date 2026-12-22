//! PC-visning: hele maskinen i 3D eller 2D. Den kan eksploderes, vris og
//! klikkes på, og oppsettet tilpasses av brukeren.
//!
//! - **Scenen:** `pc3d::PcView` (3D) eller `pc3d::flat::FlatPc` (2D). 3D er
//!   førstevalget; 2D overtar av seg selv når grafikken ikke kan tegne den.
//! - **Detaljer:** delen som er valgt, med tall fra den samme prøven som
//!   resten av appen. Hver gruppe er merket «Målt», «Systeminfo», «Beregnet»
//!   eller «Brukeroppsett», så det alltid er klart hvor tallet kommer fra.
//! - **Deler:** den samme utvelgelsen som liste, for tastatur og skjermleser.
//! - **Tilpass:** oppsettet i `ui.json › pcView` (`rigg_core::pcview`).
//!
//! 3D-visningen stopper når siden er skjult eller vinduet minimert, og
//! ressursene frigjøres etter 30 s.

use super::{Key, Page};
use crate::motion::Level;
use crate::pc3d::flat::{FlatPc, Look};
use crate::pc3d::parts::GROUPS;
use crate::pc3d::{self, Comp, Config, Found, Hide, LAYERS, Labels, PcView, Saved, VIEWS};
use crate::state::App;
use crate::widgets::chart::Cols;
use crate::widgets::setrow::SetRow;
use crate::widgets::{Icon, Panel, Seg, button, class, clear, hbox, label, popover, set_text, tip, vbox};
use gtk::prelude::*;
use gtk::{gdk, glib};
use rigg_core::fmt as F;
use rigg_core::pcview::{self, PcView as Setup};
use rigg_core::power::{Part, Source};
use rigg_core::{tr, trf, trn};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// 3D-ressursene frigjøres når du har vært borte fra siden så lenge.
const RELEASE_S: u32 = 30;
/// Under denne bredden står detaljene under scenen.
const STACK_BELOW: i32 = 900;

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

fn st(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn join(parts: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let v: Vec<String> = parts.into_iter().flatten().filter(|s| !s.is_empty() && s != F::DASH).collect();
    (!v.is_empty()).then(|| v.join(" · "))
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
    if id == "front" { tr!("Front") } else { tr!("Topp") }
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
    let radiator = Seg::new(&[("240", "240"), ("280", "280"), ("360", "360")], "360", tr!("Radiator (mm)")).small();
    let radiator_row = field(&root, tr!("Radiator (mm)"), &radiator.root);
    let place = Seg::new(&[("top", place_name("top")), ("front", place_name("front"))], "top", tr!("Plassering")).small();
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

struct Ui {
    root: gtk::Box,
    outer: gtk::ScrolledWindow,
    stage: gtk::Overlay,
    stack: gtk::Stack,
    mode_seg: Seg,
    layer_seg: Seg,
    angle_seg: Seg,
    angle_slot: gtk::Widget,
    reset_btn: gtk::Button,
    explode: gtk::Scale,
    explode_out: gtk::Label,
    pcb: Seg,
    caption: gtk::Label,
    keys: gtk::Label,
    loading: gtk::Label,
    note: gtk::Label,
    back: gtk::Button,
    tip_box: gtk::Box,
    tip_name: gtk::Label,
    tip_value: gtk::Label,
    custom_btn: gtk::ToggleButton,
    side: gtk::Stack,
    // Detaljer
    d_icon: Icon,
    d_name: gtk::Label,
    d_group: gtk::Label,
    d_model: gtk::Label,
    d_desc: gtk::Label,
    d_facts: gtk::Box,
    d_hint: gtk::Label,
    d_zoom: gtk::Button,
    d_zoom_text: gtk::Label,
    d_open: gtk::Button,
    d_open_text: gtk::Label,
    d_close: gtk::Button,
    // Deler
    list: gtk::Box,
    list_scroll: gtk::ScrolledWindow,
    form_scroll: gtk::ScrolledWindow,
    form: Form,
}

struct ListRow {
    comp: Comp,
    btn: gtk::ToggleButton,
    value: gtk::Label,
}

/// Radene som står i detaljpanelet: gruppene med navnene, og verdiene.
type FactRows = (Vec<(Src, Vec<String>)>, Vec<gtk::Label>);

struct Pc {
    app: Rc<App>,
    ui: Ui,
    flat: Rc<FlatPc>,
    view: RefCell<Option<Rc<PcView>>>,
    system: RefCell<Value>,
    loading_system: Cell<bool>,
    cfg: RefCell<Config>,
    labels: RefCell<Labels>,
    found: RefCell<Found>,
    rows: RefCell<Vec<ListRow>>,
    /// Formen på radene som står i detaljpanelet, og verdiene.
    facts: RefCell<FactRows>,
    selected: Cell<Option<Comp>>,
    hover: Cell<Option<Comp>>,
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
    release: RefCell<Option<glib::SourceId>>,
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
    p.set_layer(explode, hide, true);
    if let Some(v) = p.view.borrow().clone() {
        v.set_view(view);
    }
    let c = part.and_then(Comp::from_id);
    p.select(c);
    p.focus_on(c.filter(|_| focus));
}

pub(crate) fn debug_custom(on: bool) {
    if let Some(p) = current() {
        p.ui.custom_btn.set_active(on);
    }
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
        self.0.away.set(hidden);
        self.0.set_running();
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
    main.aside.append(&mode_seg.root);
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
    let back = button(Some("rotate-ccw"), Some(tr!("Vis hele PC-en")), &["sm", "stage-back"]);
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
    for w in [&loading, &note] {
        stage.add_overlay(w);
    }
    stage.add_overlay(&back);
    stage.add_overlay(&tip_box);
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
    slot(&pair(None, &[layer_seg.root.upcast_ref()]));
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
    slot(&pair(Some(tr!("Eksploder")), &[explode.upcast_ref(), explode_out.upcast_ref(), reset_btn.upcast_ref()]));
    let angles: Vec<(&str, &str)> = VIEWS.iter().map(|v| (v.0, (v.1)())).collect();
    let angle_seg = Seg::new(&angles, "skraatt", tr!("Vinkel")).small();
    let angle_slot = slot(&pair(None, &[angle_seg.root.upcast_ref()]));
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
        r.append(&Icon::new(icon, 15));
        let l = label("", &[]);
        r.append(&l);
        b.set_child(Some(&r));
        let c = gtk::FlowBoxChild::new();
        c.set_focusable(false);
        c.set_child(Some(&b));
        acts.insert(&c, -1);
        (b, l)
    };
    let (d_open, d_open_text) = act("arrow-right", &["sm", "suggested"]);
    let (d_zoom, d_zoom_text) = act("crosshair", &["sm"]);
    for w in [head.upcast_ref::<gtk::Widget>(), d_model.upcast_ref(), d_desc.upcast_ref(), d_facts.upcast_ref(), d_hint.upcast_ref(), acts.upcast_ref()] {
        detail.body.append(w);
    }

    // ---- Deler ----
    let parts = Panel::new(tr!("Deler"));
    parts.root.set_vexpand(true);
    parts.body.add_css_class("flush");
    parts.body.set_vexpand(true);
    let list = vbox(0, &["pc-list"]);
    let list_scroll = gtk::ScrolledWindow::new();
    list_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    list_scroll.set_min_content_height(230);
    list_scroll.set_vexpand(true);
    list_scroll.set_child(Some(&list));
    parts.body.append(&list_scroll);
    let info = vbox(8, &[]);
    info.append(&detail.root);
    info.append(&parts.root);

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
        reset_btn,
        explode,
        explode_out,
        pcb,
        caption,
        keys,
        loading,
        note,
        back,
        tip_box,
        tip_name,
        tip_value,
        custom_btn,
        side,
        d_icon,
        d_name,
        d_group,
        d_model,
        d_desc,
        d_facts,
        d_hint,
        d_zoom,
        d_zoom_text,
        d_open,
        d_open_text,
        d_close,
        list,
        list_scroll,
        form_scroll,
        form,
    }
}

pub fn build(app: &Rc<App>) -> Box<dyn Page> {
    let flat = FlatPc::new();
    let ui = build_ui(&flat);
    let page = Rc::new(Pc {
        app: app.clone(),
        ui,
        flat,
        view: RefCell::new(None),
        system: RefCell::new(Value::Null),
        loading_system: Cell::new(false),
        cfg: RefCell::new(Config::resolve(&Setup::default(), &Found::default())),
        labels: RefCell::new(Labels::default()),
        found: RefCell::new(Found::default()),
        rows: RefCell::new(vec![]),
        facts: RefCell::new((vec![], vec![])),
        selected: Cell::new(None),
        hover: Cell::new(None),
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
        release: RefCell::new(None),
        name_save: RefCell::new(None),
    });
    CURRENT.with(|c| *c.borrow_mut() = Rc::downgrade(&page));
    page.wire();
    page.wire_form();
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
        ui.d_zoom.connect_clicked(move |_| {
            if let Some(p) = w.upgrade() {
                let c = p.selected.get();
                p.focus_on(if p.focused().is_some() { None } else { c });
            }
        });
        let w = Rc::downgrade(self);
        ui.d_open.connect_clicked(move |_| {
            if let Some(p) = w.upgrade()
                && let Some(c) = p.selected.get()
            {
                p.app.go(c.page().0);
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
        self.ui.list_scroll.set_min_content_height(if narrow { 300 } else { 230 });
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
                // Valgt visning (2D/3D) hører ikke til oppsettet.
                let view = p.setup().view;
                p.save(Setup { view, ..Setup::default() }.to_value());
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
                    *p.system.borrow_mut() = v;
                    p.sync_setup();
                    p.render_detail();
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
            disks: pc3d::count_disks(&self.system.borrow()),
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
            }
        };
        *self.found.borrow_mut() = found;
        self.flat.set_setup(&cfg, &labels);
        if let Some(v) = self.view.borrow().clone() {
            v.set_setup(cfg.clone(), labels.clone());
        }
        let changed = *self.cfg.borrow() != cfg;
        *self.cfg.borrow_mut() = cfg;
        *self.labels.borrow_mut() = labels;
        if changed {
            self.rebuild_list();
            if let Some(c) = self.selected.get()
                && !self.cfg.borrow().comps().contains(&c)
            {
                self.focus_on(None);
                self.select(None);
            }
        }
        self.sync_form();
        self.paint();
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
        f.radiator.set(&s.radiator.to_string());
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
        for (i, n) in [s.nvme, s.ssd, s.hdd].into_iter().enumerate() {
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
        if s.aio() && s.radiator_fit() < s.radiator {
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
        if self.setup().view != "2d" && self.gl_error.borrow().is_none() && !self.slow_warned.get() { "3d" } else { "2d" }
    }

    fn mode(&self) -> &'static str {
        if self.three().is_some() { "3d" } else { "2d" }
    }

    fn active(&self) -> bool {
        self.visible.get() && !self.away.get()
    }

    fn show(self: &Rc<Self>) {
        self.visible.set(true);
        if let Some(t) = self.release.borrow_mut().take() {
            t.remove();
        }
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
        if self.view.borrow().is_some() && self.release.borrow().is_none() {
            let w = Rc::downgrade(self);
            *self.release.borrow_mut() = Some(glib::timeout_add_seconds_local_once(RELEASE_S, move || {
                if let Some(p) = w.upgrade() {
                    p.release.borrow_mut().take();
                    if !p.visible.get() {
                        p.drop_3d();
                    }
                }
            }));
        }
    }

    fn set_running(self: &Rc<Self>) {
        let on = self.active();
        if let Some(v) = self.view.borrow().clone() {
            v.set_running(on);
        }
        if on {
            self.kick();
        }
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
        v.select(self.selected.get());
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
        let off = gtk::GraphicsOffload::new(Some(&v.area));
        off.set_hexpand(true);
        off.set_vexpand(true);
        self.ui.stack.add_named(&off, Some("3d"));
        self.ui.loading.set_visible(true);
        v.set_running(self.active());
        *self.view.borrow_mut() = Some(v);
        self.paint();
        self.live();
    }

    fn drop_3d(&self) {
        let Some(v) = self.view.borrow_mut().take() else { return };
        self.saved.set(Some(v.saved()));
        self.hide_tip();
        v.set_running(false);
        let child: gtk::Widget = v.area.parent().filter(|p| p.is::<gtk::GraphicsOffload>()).unwrap_or_else(|| v.area.clone().upcast());
        self.ui.stack.remove(&child);
        self.ui.loading.set_visible(false);
        glib::idle_add_local_once(crate::widgets::trim_memory);
    }

    fn render_mode(&self) {
        let three = self.mode() == "3d";
        self.ui.mode_seg.set(if three || (self.wanted() == "3d" && !self.visible.get()) { "3d" } else { "2d" });
        self.ui.angle_slot.set_visible(three);
        set_text(
            &self.ui.keys,
            if three { tr!("Dra for å vri · rull for zoom · dobbeltklikk for nærbilde") } else { tr!("Dra for å flytte · rull for zoom · dobbeltklikk for nærbilde") },
        );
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
    }

    /// Knappene og bildeteksten etter kameraet og lagene.
    fn sync_view_state(&self) {
        let ui = &self.ui;
        let was = self.quiet.replace(true);
        let e = self.explode.get();
        let layer = pc3d::current_layer(e, self.hide.get());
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
            v.area.update_property(&[gtk::accessible::Property::Description(&v.describe())]);
        }
        self.quiet.set(was);
        let focus = self.focused();
        ui.back.set_visible(focus.is_some());
        set_text(&ui.d_zoom_text, if focus.is_some() { tr!("Vis hele PC-en") } else { tr!("Zoom inn") });
        self.caption();
    }

    fn caption(&self) {
        let c = self.hover.get().or(self.selected.get());
        let t = match c {
            Some(c) => join([Some(c.name().to_string()), self.model_of(c)]).unwrap_or_default(),
            None => {
                let s = self.setup();
                let cfg = self.cfg.borrow();
                let cool = if cfg.aio { format!("{} {}\u{202f}mm", cooler_name(&s.cooler), cfg.radiator) } else { cooler_name("air").to_string() };
                format!("{} · {cool}", form_name(&s.form))
            }
        };
        set_text(&self.ui.caption, &t);
    }

    fn focused(&self) -> Option<Comp> {
        match self.three() {
            Some(v) => v.focused(),
            None => self.flat.focused(),
        }
    }

    fn set_layer(&self, e: f64, hide: Hide, follow: bool) {
        self.explode.set(e);
        self.hide.set(hide);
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
        self.focus_on(None);
        self.set_layer(0.0, Hide::None, false);
        if let Some(v) = self.three() {
            v.reset_view();
        }
    }

    fn focus_on(&self, c: Option<Comp>) {
        if let Some(c) = c {
            // Det som sitter under noe annet, må fram før det er noe å se på.
            if self.hide.get().hides(c) {
                self.set_layer(self.explode.get(), Hide::None, false);
            }
            // I 3D løses det som er i veien, opp av seg selv.
            if self.covered(c) && self.three().is_none() {
                self.set_layer(1.0, self.hide.get(), false);
            }
        }
        self.flat.focus_on(c);
        if let Some(v) = self.view.borrow().clone() {
            v.focus_on(c);
        }
        self.sync_view_state();
    }

    /// Delen ligger under en annen så lenge maskinen er samlet.
    fn covered(&self, c: Comp) -> bool {
        self.explode.get() < 0.6 && matches!(c, Comp::Cpu | Comp::Socket | Comp::Nvme)
    }

    fn select(&self, c: Option<Comp>) {
        let c = c.filter(|c| self.cfg.borrow().comps().contains(c));
        if let Some(x) = c
            && self.hide.get().hides(x)
        {
            self.set_layer(self.explode.get(), Hide::None, false);
        }
        self.selected.set(c);
        self.flat.select(c);
        if let Some(v) = self.view.borrow().clone() {
            v.select(c);
        }
        for r in self.rows.borrow().iter() {
            let on = Some(r.comp) == c;
            if r.btn.is_active() != on {
                r.btn.set_active(on);
            }
            if on {
                self.reveal(&r.btn);
            }
        }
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

    fn clicked(&self, c: Option<Comp>, double: bool) {
        if double {
            match c {
                Some(_) => {
                    self.select(c);
                    self.focus_on(c);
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

    fn hovered(&self, c: Option<Comp>, x: f32, y: f32) {
        if self.hover.replace(c) != c {
            for r in self.rows.borrow().iter() {
                class(&r.btn, "hover", Some(r.comp) == c);
            }
            self.caption();
        }
        let Some(c) = c else {
            self.hide_tip();
            return;
        };
        set_text(&self.ui.tip_name, c.name());
        let v = join([self.model_of(c), Some(self.short(c))]).unwrap_or_default();
        set_text(&self.ui.tip_value, &v);
        self.ui.tip_value.set_visible(!v.is_empty());
        let t = &self.ui.tip_box;
        t.set_visible(true);
        let (_, w, _, _) = t.measure(gtk::Orientation::Horizontal, -1);
        let (_, h, _, _) = t.measure(gtk::Orientation::Vertical, -1);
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
        if k.key == gdk::Key::Escape {
            if self.focused().is_some() {
                self.focus_on(None);
                return true;
            }
            if self.selected.get().is_some() {
                self.select(None);
                return true;
            }
            return false;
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
        let last = self.last_us.get();
        if crate::widgets::cairo_renderer() && last > 0 && now_us - last < 30_000 {
            return true;
        }
        self.last_us.set(now_us);
        let dt = if last > 0 { ((now_us - last) as f64 / 1e6).min(0.1) } else { 1.0 / 60.0 };
        let Some(v) = self.three() else { return self.flat.advance(dt) };
        let busy = v.advance();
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
            set_text(&r.value, &self.short(r.comp));
        }
        self.render_facts();
        let temp = self.app.sys().and_then(|s| s.cpu.temp).map(|t| F::temp(Some(t), 0));
        self.flat.set_lcd(temp.clone());
        if let Some(v) = self.view.borrow().clone() {
            v.set_lcd(temp);
            v.set_gpu_fan(self.app.gpu_sample().and_then(|s| s.fan).unwrap_or(0.0));
        }
    }

    /// Modellnavnet på delen, når det finnes.
    fn model_of(&self, c: Comp) -> Option<String> {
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

    /// Det korte tallet i listen og verktøytipset.
    fn short(&self, c: Comp) -> String {
        let sys = self.app.sys();
        let gpu = self.app.gpu_sample();
        let cfg = self.cfg.borrow();
        let t = match c {
            Comp::Cpu | Comp::Pump => F::temp(sys.and_then(|s| s.cpu.temp), 0),
            Comp::Gpu => F::temp(gpu.and_then(|s| s.temp), 0),
            Comp::Ram => sys.and_then(|s| s.mem.used_kb.zip(s.mem.total_kb)).map(|(u, t)| F::pct(Some(u / t * 100.0), 0)).unwrap_or_default(),
            Comp::Psu => F::watt(Some(f64::from(self.labels.borrow().psu_w)), 0),
            Comp::Nvme => format!("× {}", cfg.nvme),
            Comp::Ssd => format!("× {}", cfg.ssd),
            Comp::Hdd => format!("× {}", cfg.hdd),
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
    fn facts_of(&self, c: Comp) -> Facts {
        use Src::{Computed, Measured, Setup as Own, System};
        let mut r = Rows::default();
        let sys = self.app.sys();
        let g = self.app.gpu_sample();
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
                r.add(System, tr!("Prosessor"), self.model_of(Comp::Cpu));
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
                    r.add(System, tr!("Skjermkort"), self.model_of(Comp::Gpu));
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
            Comp::Nvme | Comp::Ssd | Comp::Hdd | Comp::M2 | Comp::Sata => {
                let slots: &[usize] = match c {
                    Comp::Nvme | Comp::M2 => &[0],
                    Comp::Ssd => &[1],
                    Comp::Hdd => &[2],
                    _ => &[1, 2],
                };
                let list = system["disks"]["disks"].as_array().cloned().unwrap_or_default();
                for d in list.iter().filter(|d| pc3d::internal(d) && slots.contains(&pc3d::disk_slot(d))) {
                    let dev = st(&d["name"]).or_else(|| st(&d["dev"])).or_else(|| st(&d["id"])).unwrap_or_default();
                    r.add(System, &dev, join([st(&d["model"]), d["size"].as_f64().map(|b| F::bytes(Some(b), 0))]));
                    let live = sys.as_ref().and_then(|s| s.disks.iter().find(|x| Some(x.id.as_str()) == d["id"].as_str() || x.name == dev));
                    if let Some(x) = live {
                        r.add(Measured, &dev, join([x.temp.map(|t| F::temp(Some(t), 0)), x.busy.map(|b| trf!("{prosent} aktiv", prosent = F::pct(Some(b), 0)))]));
                    }
                }
                if s.disks == "manual" && let Some(k) = [(Comp::Nvme, cfg.nvme), (Comp::Ssd, cfg.ssd), (Comp::Hdd, cfg.hdd)].iter().find(|x| x.0 == c) {
                    r.add(Own, tr!("Antall i modellen"), Some(k.1.to_string()));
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

    /// Hele maskinen, når ingen del er valgt.
    fn overview(&self) -> Facts {
        use Src::{Computed, Measured, Setup as Own, System};
        let mut r = Rows::default();
        let l = self.labels.borrow();
        let s = self.setup();
        r.add(Measured, tr!("Prosessor"), self.app.sys().and_then(|s| join([Some(F::temp(s.cpu.temp, 0)), Some(F::pct(s.cpu.load, 0))])));
        r.add(Measured, tr!("Skjermkort"), self.app.gpu_sample().and_then(|g| join([Some(F::temp(g.temp, 0)), Some(F::watt(g.power, 0))])));
        r.add(System, tr!("Hovedkort"), Some(l.board.clone()));
        r.add(System, tr!("Prosessor"), Some(l.cpu.clone()));
        r.add(System, tr!("Skjermkort"), Some(l.gpu.clone()));
        r.add(System, tr!("Minne"), self.app.sys().and_then(|s| s.mem.total_kb).map(|t| F::kb(Some(t), 1)));
        r.add(Computed, tr!("Fra vegguttaket"), self.app.watt.borrow().last.as_ref().map(|b| F::watt(Some(b.wall_w), 0)));
        r.add(Own, tr!("Strømforsyning"), join([Some(s.psu_name.clone()), Some(F::watt(Some(f64::from(s.psu_w)), 0))]));
        r.done()
    }

    fn render_detail(&self) {
        let ui = &self.ui;
        let c = self.selected.get();
        ui.d_close.set_visible(c.is_some());
        ui.d_open.set_visible(c.is_some());
        ui.d_zoom.set_visible(c.is_some());
        for b in [&ui.d_open, &ui.d_zoom] {
            if let Some(slot) = b.parent() {
                slot.set_visible(c.is_some());
            }
        }
        match c {
            Some(c) => {
                ui.d_icon.set_icon(c.icon());
                set_text(&ui.d_name, c.name());
                set_text(&ui.d_group, c.group().title());
                set_text(&ui.d_desc, c.desc());
                set_text(&ui.d_open_text, c.page().1);
            }
            None => {
                ui.d_icon.set_icon("pc-case");
                set_text(&ui.d_name, tr!("Hele PC-en"));
                set_text(&ui.d_group, tr!("Ingen del valgt"));
                set_text(&ui.d_desc, tr!("Klikk på en del i visningen eller i listen for å se hva den gjør og hva appen vet om den."));
            }
        }
        // Navnet kan mangle; da vises linja ikke.
        let model = c.filter(|c| !matches!(c, Comp::Socket)).and_then(|c| self.model_of(c));
        ui.d_model.set_visible(model.is_some());
        set_text(&ui.d_model, &model.unwrap_or_default());
        self.render_hint();
        self.render_facts();
    }

    fn render_hint(&self) {
        let c = self.selected.get();
        let hidden = c.is_some_and(|c| self.covered(c));
        self.ui.d_hint.set_visible(hidden);
        if hidden {
            set_text(&self.ui.d_hint, tr!("Delen ligger under kjølingen. Zoom inn, eller dra glideren mot høyre, så kommer den fram."));
        }
    }

    fn render_facts(&self) {
        let facts = match self.selected.get() {
            Some(c) => self.facts_of(c),
            None => self.overview(),
        };
        let shape: Vec<(Src, Vec<String>)> = facts.iter().map(|(s, r)| (*s, r.iter().map(|x| x.0.clone()).collect())).collect();
        let mut st = self.facts.borrow_mut();
        if st.0 != shape {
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

    fn rebuild_list(self: &Rc<Self>) {
        let list = &self.ui.list;
        clear(list);
        let mut rows = Vec::new();
        let comps = self.cfg.borrow().comps();
        for g in GROUPS {
            let mine: Vec<Comp> = comps.iter().copied().filter(|c| c.group() == g).collect();
            if mine.is_empty() {
                continue;
            }
            heading(list, g.title());
            for c in mine {
                let b = gtk::ToggleButton::new();
                b.add_css_class("part");
                b.add_css_class("flat");
                let r = hbox(8, &[]);
                r.append(&Icon::new(c.icon(), 15));
                let n = label(c.name(), &["n"]);
                n.set_hexpand(true);
                n.set_ellipsize(gtk::pango::EllipsizeMode::End);
                r.append(&n);
                let v = label(&self.short(c), &["muted", "sm", "num"]);
                r.append(&v);
                b.set_child(Some(&r));
                b.set_active(self.selected.get() == Some(c));
                let w = Rc::downgrade(self);
                b.connect_clicked(move |_| {
                    if let Some(p) = w.upgrade() {
                        let off = p.selected.get() == Some(c);
                        if off {
                            p.focus_on(None);
                        }
                        p.select(if off { None } else { Some(c) });
                    }
                });
                let m = gtk::EventControllerMotion::new();
                let w = Rc::downgrade(self);
                m.connect_enter(move |_, _, _| {
                    if let Some(p) = w.upgrade() {
                        p.point_from_list(Some(c));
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
                rows.push(ListRow { comp: c, btn: b, value: v });
            }
        }
        *self.rows.borrow_mut() = rows;
    }

    fn point_from_list(&self, c: Option<Comp>) {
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
