//! Byggeveiledningen og «én del alene» på siden.
//!
//! - **Bygg PC-en:** knappen over scenen. Trinnene settes sammen av
//!   `pc3d::guide` etter oppsettet ditt. Stripen over scenen viser hvor langt
//!   du har kommet, og hvert felt i den hopper til sitt trinn. Listen til
//!   høyre gjør det samme med navn, for tastatur og skjermleser.
//! - **Alene:** den valgte delen (også en smådel inni en komponent) uten noe
//!   rundt. I 3D kan den vris hele veien rundt. Tilbake er trinnet, valget og
//!   vinkelen de samme.
//!
//! Den frie visningen er urørt: lagene, glideren og kameraet er der de var når
//! veiledningen lukkes.

use super::{F, Icon, Key, Pc, Panel, Seg, Target, button, class, clear, hbox, label, set_text, tip, vbox};
use crate::pc3d::guide::{self, Id, Step};
use crate::pc3d::solo::SIDES;
use crate::pc3d::{Comp, Hide, Saved};
use gtk::prelude::*;
use gtk::{gdk, glib};
use rigg_core::{tr, trf, trn};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// Delene av siden som hører til veiledningen.
pub(super) struct Ui {
    /// Knappen over scenen som starter og lukker veiledningen.
    pub start: gtk::ToggleButton,
    /// Kortet over fremdriften: nummeret, navnet og antallet.
    card: gtk::Box,
    number: gtk::Label,
    name: gtk::Label,
    count: gtk::Label,
    /// Knappene over scenen til høyre.
    pub tools: gtk::Box,
    pub solo_btn: gtk::Button,
    solo_icon: Icon,
    solo_text: gtk::Label,
    /// Linja over scenen: fremdriften og knappene rundt.
    pub nav: gtk::Box,
    prev: gtk::Button,
    next: gtk::Button,
    track: gtk::Box,
    /// Feltene i kontrollinja.
    pub way: Seg,
    pub play: gtk::Box,
    slide: gtk::Scale,
    slide_out: gtk::Label,
    replay: gtk::Button,
    again: gtk::Button,
    pub sides: gtk::Box,
    side_seg: Seg,
    side_reset: gtk::Button,
    /// Panelet om trinnet, og listen med alle.
    pub panel: Panel,
    close: gtk::Button,
    parts: gtk::Box,
    place: gtk::Label,
    dir: gtk::Label,
    text: gtk::Label,
    pub list_panel: Panel,
    list: gtk::Box,
    pub scroll: gtk::ScrolledWindow,
}

struct Row {
    btn: gtk::ToggleButton,
    nr: gtk::Label,
    /// Hvor i byggerekkefølgen trinnet er.
    step: usize,
}

/// Tilstanden til veiledningen.
#[derive(Default)]
pub(super) struct State {
    on: Cell<bool>,
    /// Trinnet i byggerekkefølgen (også når maskinen tas fra hverandre).
    at: Cell<usize>,
    apart: Cell<bool>,
    steps: RefCell<Vec<Step>>,
    rows: RefCell<Vec<Row>>,
    solo: Cell<Option<Target>>,
    /// Den frie visningen før veiledningen startet.
    before: Cell<Option<(f64, Hide, Option<Saved>)>>,
}

impl State {
    pub fn on(&self) -> bool {
        self.on.get()
    }

    pub fn solo(&self) -> Option<Target> {
        self.solo.get()
    }

    fn len(&self) -> usize {
        self.steps.borrow().len()
    }

    /// Nummeret et trinn vises med, fra 0. Demontering teller fra den andre enden.
    fn shown(&self, i: usize) -> usize {
        if self.apart.get() { self.len().saturating_sub(1) - i } else { i }
    }

    fn step(&self) -> Option<Step> {
        self.steps.borrow().get(self.at.get()).cloned()
    }
}

/// Tastene og musa, nederst i scenen: når en del er alene, i trinnene, og
/// inni en komponent.
pub(super) fn keys(three: bool, solo: bool, step: bool) -> &'static str {
    match (three, solo, step) {
        (true, true, _) => tr!("Dra for å se delen hele veien rundt · rull for zoom · Esc går tilbake"),
        (false, true, _) => tr!("2D viser delen fra én side · velg 3D for å vri den · Esc går tilbake"),
        (true, _, true) => tr!("Dra for å vri · klikk på en del · PgUp og PgDn blar"),
        (false, _, true) => tr!("Dra for å flytte · klikk på en del · PgUp og PgDn blar"),
        (true, ..) => tr!("Dra for å vri · dobbeltklikk for å se delen alene · Esc går tilbake"),
        (false, ..) => tr!("Dra for å flytte · dobbeltklikk for å se delen alene · Esc går tilbake"),
    }
}

/// Raden der oppsettet fortsetter når det er endret: samme trinn, ellers det
/// nærmeste før.
fn keep(steps: &[Step], id: Id) -> usize {
    steps.iter().rposition(|s| s.id <= id).unwrap_or(0)
}

/// «4 deler» for et trinn.
fn total(s: &Step) -> String {
    let n: usize = s.parts.iter().map(|p| p.1).sum();
    if s.parts[0].0 == Comp::Cables {
        return trn!(n, "{antall} plugg", "{antall} plugger", antall = F::num(Some(n as f64), 0));
    }
    trn!(n, "{antall} del", "{antall} deler", antall = F::num(Some(n as f64), 0))
}

/// Antallet foran en del: «4×».
fn times(n: usize) -> String {
    F::num(Some(n as f64), 0) + "×"
}

fn kv(name: &str) -> (gtk::Box, gtk::Label) {
    let r = hbox(10, &["pc-kv"]);
    let k = label(name, &["muted"]);
    k.set_valign(gtk::Align::Start);
    let v = label("", &[]);
    v.set_wrap(true);
    v.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    v.set_hexpand(true);
    v.set_halign(gtk::Align::End);
    v.set_xalign(1.0);
    v.set_justify(gtk::Justification::Right);
    r.append(&k);
    r.append(&v);
    (r, v)
}

fn named(b: &impl IsA<gtk::Accessible>, name: &str) {
    b.update_property(&[gtk::accessible::Property::Label(name)]);
}

impl Ui {
    /// Valget mellom å bygge og å ta fra hverandre, som et felt i kontrollinja.
    pub fn way_box(&self) -> gtk::Box {
        let b = hbox(0, &["pair"]);
        b.set_valign(gtk::Align::Center);
        b.append(&self.way.root);
        b
    }

    pub fn new() -> Ui {
        let start = gtk::ToggleButton::new();
        let r = hbox(6, &[]);
        r.append(&Icon::new("play", 15));
        r.append(&label(tr!("Bygg PC-en"), &[]));
        start.set_child(Some(&r));
        start.add_css_class("sm");
        tip(&start, tr!("Sett sammen PC-en trinn for trinn, eller ta den fra hverandre"), None);

        let card = hbox(10, &["pc-step"]);
        card.set_halign(gtk::Align::Center);
        card.set_can_target(false);
        let number = label("", &["nr", "num"]);
        number.set_valign(gtk::Align::Center);
        number.set_xalign(0.5);
        let name = label("", &["n"]);
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let count = label("", &["of", "num"]);
        card.append(&number);
        card.append(&name);
        card.append(&count);

        let tools = vbox(0, &[]);
        tools.set_halign(gtk::Align::End);
        tools.set_valign(gtk::Align::Start);
        let solo_btn = gtk::Button::new();
        solo_btn.set_css_classes(&["sm", "stage-back"]);
        solo_btn.set_halign(gtk::Align::End);
        let r = hbox(6, &[]);
        let solo_icon = Icon::new("rotate-cw", 14);
        r.append(&solo_icon);
        let solo_text = label("", &[]);
        r.append(&solo_text);
        solo_btn.set_child(Some(&r));
        solo_btn.set_visible(false);
        tools.append(&solo_btn);

        let nav = hbox(8, &["pc-nav"]);
        let prev = button(Some("arrow-left"), Some(tr!("Forrige")), &["sm"]);
        tip(&prev, tr!("Forrige trinn"), Some("PgUp"));
        let next = gtk::Button::new();
        next.set_css_classes(&["sm", "suggested"]);
        let r = hbox(6, &[]);
        r.append(&label(tr!("Neste"), &[]));
        r.append(&Icon::new("arrow-right", 14));
        next.set_child(Some(&r));
        tip(&next, tr!("Neste trinn"), Some("PgDn"));
        named(&next, tr!("Neste trinn"));
        let track = hbox(3, &["pc-track"]);
        track.set_homogeneous(true);
        track.set_hexpand(true);
        track.set_valign(gtk::Align::Center);
        // Hold teksten unna modellen, også med stor skrift og lange navn.
        let progress = vbox(0, &[]);
        progress.append(&card);
        progress.append(&track);
        prev.set_valign(gtk::Align::Center);
        next.set_valign(gtk::Align::Center);
        nav.append(&prev);
        nav.append(&progress);
        nav.append(&next);
        nav.set_visible(false);

        let way = Seg::new(&[("bygg", tr!("Bygg opp")), ("ta", tr!("Ta fra hverandre"))], "bygg", tr!("Retning")).small();
        let play = hbox(6, &["pair"]);
        play.set_valign(gtk::Align::Center);
        play.append(&label(tr!("På plass"), &["muted", "sm"]));
        let slide = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
        slide.set_draw_value(false);
        slide.set_size_request(120, -1);
        slide.add_css_class("ctl-scale");
        named(&slide, tr!("Hvor langt delen er på plass"));
        let slide_out = label("", &["mono", "muted", "sm"]);
        slide_out.set_width_chars(5);
        let replay = button(Some("play"), None, &["flat", "sm"]);
        tip(&replay, tr!("Vis bevegelsen igjen"), None);
        named(&replay, tr!("Vis bevegelsen igjen"));
        let again = button(Some("rotate-ccw"), None, &["flat", "sm"]);
        tip(&again, tr!("Tilbake til vinkelen for trinnet"), Some("0"));
        named(&again, tr!("Tilbake til vinkelen for trinnet"));
        play.append(&slide);
        play.append(&slide_out);
        play.append(&replay);
        play.append(&again);

        let names: Vec<(&str, &str)> = SIDES.iter().map(|s| (s.0, (s.1)())).collect();
        let side_seg = Seg::new(&names, "foran", tr!("Side av delen")).small();
        let side_reset = button(Some("rotate-ccw"), None, &["flat", "sm"]);
        tip(&side_reset, tr!("Tilbake til vinkelen du startet med"), Some("0"));
        named(&side_reset, tr!("Tilbake til vinkelen du startet med"));
        let sides = hbox(6, &["pair"]);
        sides.set_valign(gtk::Align::Center);
        sides.append(&label(tr!("Se fra"), &["muted", "sm"]));
        sides.append(&side_seg.root);
        sides.append(&side_reset);

        let panel = Panel::new(tr!("Bygg PC-en"));
        let close = button(Some("x"), None, &["flat", "sm"]);
        tip(&close, tr!("Lukk veiledningen"), None);
        named(&close, tr!("Lukk veiledningen"));
        panel.aside.append(&close);
        let parts = vbox(0, &["pc-step-parts"]);
        panel.body.append(&parts);
        let (r1, place) = kv(tr!("Plass"));
        let (r2, dir) = kv(tr!("Retning"));
        panel.body.append(&r1);
        panel.body.append(&r2);
        let text = label("", &["pc-step-text"]);
        text.set_wrap(true);
        text.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        panel.body.append(&text);
        let note = label(tr!("Illustrert modell. Håndbøkene til dine egne deler gjelder for skruer, kabler og rekkefølge."), &["group-note"]);
        note.set_wrap(true);
        panel.body.append(&note);
        panel.root.set_visible(false);

        let list_panel = Panel::new(tr!("Alle trinnene"));
        list_panel.root.set_vexpand(true);
        list_panel.body.add_css_class("flush");
        list_panel.body.set_vexpand(true);
        let list = vbox(0, &["pc-list", "pc-steps"]);
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
        scroll.set_min_content_height(super::STEP_LIST_MIN);
        scroll.set_vexpand(true);
        scroll.set_child(Some(&list));
        list_panel.body.append(&scroll);
        list_panel.root.set_visible(false);
        Ui { start, card, number, name, count, tools, solo_btn, solo_icon, solo_text, nav, prev, next, track, way, play, slide, slide_out, replay, again, sides, side_seg, side_reset, panel, close, parts, place, dir, text, list_panel, list, scroll }
    }
}

/// Kobler en knapp til siden uten å holde på den.
fn on_click(b: &gtk::Button, w: &Weak<Pc>, f: impl Fn(&Rc<Pc>) + 'static) {
    let w = w.clone();
    b.connect_clicked(move |_| {
        if let Some(p) = w.upgrade() {
            f(&p);
        }
    });
}

impl Pc {
    pub(super) fn wire_guide(self: &Rc<Self>) {
        let g = &self.ui.guide;
        let w = Rc::downgrade(self);
        let w2 = w.clone();
        self.ui.guide.start.connect_toggled(move |b| {
            if let Some(p) = w2.upgrade()
                && !p.quiet.get()
            {
                if b.is_active() { p.start_guide() } else { p.stop_guide() }
            }
        });
        on_click(&g.close, &w, |p| p.stop_guide());
        on_click(&g.prev, &w, |p| p.turn_page(-1));
        on_click(&g.next, &w, |p| p.turn_page(1));
        on_click(&g.replay, &w, |p| p.replay());
        on_click(&g.again, &w, |p| p.reset());
        on_click(&g.side_reset, &w, |p| p.reset());
        for b in [&g.solo_btn, &self.ui.d_solo] {
            on_click(b, &w, |p| p.toggle_solo());
        }
        let w2 = w.clone();
        g.way.connect(move |v| {
            if let Some(p) = w2.upgrade() {
                p.guide.apart.set(v == "ta");
                p.go_step(p.guide.at.get());
            }
        });
        let w2 = w.clone();
        g.slide.connect_value_changed(move |s| {
            if let Some(p) = w2.upgrade()
                && !p.quiet.get()
            {
                let t = s.value() / 100.0;
                p.flat.put_guide(t);
                if let Some(v) = p.view.borrow().clone() {
                    v.put_guide(t);
                }
                p.sync_play();
            }
        });
        let w2 = w.clone();
        g.side_seg.connect(move |s| {
            if let Some(v) = w2.upgrade().and_then(|p| p.three()) {
                v.set_side(s);
            }
        });
    }

    // ---- Trinnene ----

    pub(super) fn start_guide(self: &Rc<Self>) {
        if self.guide.on() {
            return;
        }
        self.set_solo(None);
        self.close_to(0);
        self.focus_on(None);
        self.ui.custom_btn.set_active(false);
        self.guide.before.set(Some((self.explode.get(), self.hide.get(), self.view.borrow().as_ref().map(|v| v.saved()))));
        self.set_layer(0.0, Hide::None, true);
        *self.guide.steps.borrow_mut() = guide::plan(&self.cfg.borrow());
        self.guide.on.set(true);
        self.guide.apart.set(false);
        self.ui.guide.way.set("bygg");
        self.rebuild_steps();
        self.go_step(0);
    }

    pub(super) fn stop_guide(self: &Rc<Self>) {
        if !self.guide.on.replace(false) {
            return;
        }
        self.set_solo(None);
        self.close_to(0);
        self.flat.set_guide(None);
        let view = self.view.borrow().clone();
        if let Some(v) = &view {
            v.set_guide(None);
        }
        if let Some((e, hide, cam)) = self.guide.before.take() {
            self.set_layer(e, hide, true);
            if let (Some(v), Some(s)) = (&view, cam) {
                v.restore(s);
            }
        }
        self.select(None);
        self.render_guide();
        self.sync_view_state();
    }

    /// Går til et trinn i byggerekkefølgen og viser det fra starten.
    pub(super) fn go_step(self: &Rc<Self>, i: usize) {
        let g = &self.guide;
        if !g.on() || g.len() == 0 {
            return;
        }
        g.at.set(i.min(g.len() - 1));
        self.set_solo(None);
        self.close_to(0);
        self.replay();
        let step = g.step();
        self.select(step.as_ref().map(|s| Target::from(s.parts[0].0)));
        self.render_guide();
        self.sync_view_state();
        if let Some(s) = step {
            self.ui.stage.announce(&format!("{}. {}. {}", self.step_of(), guide::title(s.id), self.step_text(s.id)), gtk::AccessibleAnnouncementPriority::Medium);
        }
    }

    /// Viser trinnet fra starten igjen.
    fn replay(&self) {
        let Some(s) = self.guide.step() else { return };
        let to = Some((s.id, self.guide.apart.get()));
        self.flat.set_guide(to);
        if let Some(v) = self.view.borrow().clone() {
            v.set_guide(to);
        }
        self.sync_play();
    }

    /// Neste eller forrige trinn slik de vises.
    pub(super) fn turn_page(self: &Rc<Self>, d: i32) {
        let g = &self.guide;
        let d = if g.apart.get() { -d } else { d };
        let to = g.at.get() as i32 + d;
        if (0..g.len() as i32).contains(&to) {
            self.go_step(to as usize);
        }
    }

    /// Oppsettet er endret: samme trinn i den nye rekkefølgen.
    pub(super) fn guide_setup(self: &Rc<Self>) {
        let g = &self.guide;
        if !g.on() {
            return;
        }
        let id = g.step().map_or(Id::Board, |s| s.id);
        let next = guide::plan(&self.cfg.borrow());
        let same = *g.steps.borrow() == next;
        let at = keep(&next, id);
        *g.steps.borrow_mut() = next;
        if !same {
            self.rebuild_steps();
            self.go_step(at);
        }
    }

    /// Setter en ny 3D-visning i trinnet som vises.
    pub(super) fn guide_into(&self, v: &crate::pc3d::PcView) {
        if self.guide.on()
            && let Some(s) = self.guide.step()
        {
            v.set_guide(Some((s.id, self.guide.apart.get())));
        }
    }

    fn step_of(&self) -> String {
        let g = &self.guide;
        trf!("Trinn {nr} av {antall}", nr = g.shown(g.at.get()) + 1, antall = g.len())
    }

    fn step_text(&self, id: Id) -> &'static str {
        if self.guide.apart.get() { guide::off(id) } else { guide::how(id, &self.cfg.borrow()) }
    }

    fn step_tip(&self, i: usize, s: &Step) -> String {
        format!("{}. {}", self.guide.shown(i) + 1, guide::title(s.id))
    }

    /// Stripen og listen for oppsettet og retningen.
    fn rebuild_steps(self: &Rc<Self>) {
        let ui = &self.ui.guide;
        clear(&ui.track);
        clear(&ui.list);
        let steps = self.guide.steps.borrow().clone();
        let mut rows = Vec::new();
        let mut order: Vec<usize> = (0..steps.len()).collect();
        if self.guide.apart.get() {
            order.reverse();
        }
        for i in order {
            let s = &steps[i];
            let cell = gtk::Button::new();
            cell.set_focusable(false);
            cell.add_css_class("flat");
            let bar = hbox(0, &["bar"]);
            bar.set_valign(gtk::Align::Center);
            cell.set_child(Some(&bar));
            cell.set_tooltip_text(Some(&self.step_tip(i, s)));
            named(&cell, &self.step_tip(i, s));
            let w = Rc::downgrade(self);
            on_click(&cell, &w, move |p| p.go_step(i));
            ui.track.append(&cell);

            let b = gtk::ToggleButton::new();
            b.set_css_classes(&["part", "flat"]);
            let r = hbox(8, &[]);
            let nr = label(&(self.guide.shown(i) + 1).to_string(), &["step-nr", "num"]);
            nr.set_xalign(0.5);
            r.append(&nr);
            let n = label(guide::title(s.id), &["n"]);
            n.set_hexpand(true);
            n.set_ellipsize(gtk::pango::EllipsizeMode::End);
            r.append(&n);
            let many: usize = s.parts.iter().map(|p| p.1).sum();
            if many > 1 {
                r.append(&label(&times(many), &["muted", "sm", "num"]));
            }
            b.set_child(Some(&r));
            let w = Rc::downgrade(self);
            b.connect_clicked(move |b| {
                if let Some(p) = w.upgrade() {
                    // Raden viser trinnet, ikke klikket.
                    b.set_active(p.guide.at.get() == i);
                    p.go_step(i);
                }
            });
            ui.list.append(&b);
            rows.push(Row { btn: b, nr, step: i });
        }
        *self.guide.rows.borrow_mut() = rows;
    }

    /// Alt på siden som følger trinnet. Er en komponent åpnet, er det smådelene
    /// i den som står i listen.
    pub(super) fn render_guide(self: &Rc<Self>) {
        let (g, ui) = (&self.guide, &self.ui.guide);
        let on = g.on();
        let open = self.opened().is_some();
        let was = self.quiet.replace(true);
        self.ui.guide.start.set_active(on);
        self.quiet.set(was);
        self.sync_layers();
        ui.nav.set_visible(on);
        ui.panel.root.set_visible(on && !open);
        ui.list_panel.root.set_visible(on && !open);
        self.ui.parts_panel.set_visible(!on || open);
        ui.card.set_visible(on && !open && g.solo().is_none());
        self.sync_solo();
        let Some(s) = g.step().filter(|_| on) else {
            return;
        };
        // Retningen kan være snudd siden listen ble laget.
        if g.rows.borrow().first().is_some_and(|r| g.shown(r.step) != 0) {
            self.rebuild_steps();
        }
        let nr = g.shown(g.at.get());
        let cfg = self.cfg.borrow();
        set_text(&ui.number, &(nr + 1).to_string());
        set_text(&ui.name, guide::title(s.id));
        set_text(&ui.count, &format!("{} · {}", trf!("av {antall}", antall = g.len()), total(&s)));
        set_text(&ui.panel.title, &self.step_of());
        ui.prev.set_sensitive(nr > 0);
        ui.next.set_sensitive(nr + 1 < g.len());
        set_text(&ui.place, guide::place(s.id, &cfg));
        set_text(&ui.dir, if g.apart.get() { guide::way_out(s.id, &cfg) } else { guide::way(s.id, &cfg) });
        drop(cfg);
        set_text(&ui.text, self.step_text(s.id));
        let mut cell = ui.track.first_child();
        for (i, r) in g.rows.borrow().iter().enumerate() {
            let now = r.step == g.at.get();
            r.btn.set_active(now);
            class(&r.btn, "later", i > nr);
            class(&r.nr, "done", i < nr);
            class(&r.nr, "now", now);
            if let Some(c) = cell.take() {
                class(&c, "done", i < nr);
                class(&c, "now", now);
                cell = c.next_sibling();
            }
            if now {
                self.reveal_step(&r.btn);
            }
        }
        self.render_step_parts(&s);
    }

    /// Delene i trinnet: antallet og navnet. Et klikk velger delen, og nye
    /// klikk går videre til neste av samme slag.
    fn render_step_parts(self: &Rc<Self>, s: &Step) {
        let list = &self.ui.guide.parts;
        clear(list);
        for (c, n) in s.parts.iter().copied() {
            let b = gtk::Button::new();
            b.set_css_classes(&["part", "flat"]);
            let r = hbox(8, &[]);
            r.append(&Icon::new(c.icon(), 16));
            r.append(&label(&times(n), &["step-n", "num"]));
            let name = label(guide::part_name(s.id, c), &["n"]);
            name.set_hexpand(true);
            name.set_ellipsize(gtk::pango::EllipsizeMode::End);
            r.append(&name);
            b.set_child(Some(&r));
            let w = Rc::downgrade(self);
            on_click(&b, &w, move |p| {
                let units = p.cfg.borrow().units(c).max(1);
                let unit = p.selected.get().filter(|t| t.comp == c && t.sub.is_none()).map_or(0, |t| (t.unit + 1) % units);
                p.select(Some(Target::new(c, unit)));
            });
            list.append(&b);
        }
    }

    fn reveal_step(&self, b: &gtk::ToggleButton) {
        let (b, list, a) = (b.clone(), self.ui.guide.list.clone(), self.ui.guide.scroll.vadjustment());
        // Plassen er kjent først når listen er lagt ut.
        glib::idle_add_local_once(move || {
            if let Some(r) = b.compute_bounds(&list) {
                let (y, h) = (f64::from(r.y()), f64::from(r.height()));
                if y < a.value() || y + h > a.value() + a.page_size() {
                    a.set_value(y - (a.page_size() - h) / 2.0);
                }
            }
        });
    }

    /// Glideren følger delene i visningen.
    pub(super) fn sync_play(&self) {
        if !self.guide.on() {
            return;
        }
        let p = match self.three() {
            Some(v) => v.guide(),
            None => self.flat.guide(),
        };
        let Some(p) = p else { return };
        let ui = &self.ui.guide;
        let pct = (p.t * 100.0).round();
        let was = self.quiet.replace(true);
        if (ui.slide.value() - pct).abs() > 0.5 {
            ui.slide.set_value(pct);
        }
        self.quiet.set(was);
        set_text(&ui.slide_out, &F::pct(Some(pct), 0));
        // Hovedkortet ligger klart fra start, så det er ingenting å flytte.
        for w in [ui.slide.upcast_ref::<gtk::Widget>(), ui.replay.upcast_ref()] {
            w.set_sensitive(p.id != Id::Board);
        }
    }

    // ---- Én del alene ----

    /// Delen som kan vises alene nå.
    fn solo_target(&self) -> Option<Target> {
        self.selected.get().filter(|t| t.sub.is_some() || self.in_model(*t))
    }

    pub(super) fn toggle_solo(self: &Rc<Self>) {
        let to = if self.guide.solo().is_some() { None } else { self.solo_target() };
        self.set_solo(to);
    }

    /// Viser en del alene, eller går tilbake til det som var.
    pub(super) fn set_solo(self: &Rc<Self>, t: Option<Target>) {
        if self.guide.solo.replace(t) == t {
            return;
        }
        self.hovered(None, 0.0, 0.0);
        self.flat.set_solo(t);
        if let Some(v) = self.view.borrow().clone() {
            v.set_solo(t);
        }
        self.render_guide();
        self.sync_play();
        self.sync_view_state();
        self.render_detail();
    }

    /// Knappene for den ene delen, og hva som ellers er framme.
    pub(super) fn sync_solo(&self) {
        let (ui, g) = (&self.ui.guide, &self.guide);
        let solo = g.solo();
        let three = self.three();
        let out = if g.on() { tr!("Tilbake til trinnet") } else { tr!("Tilbake") };
        let look = if three.is_some() { tr!("Se delen alene · 360°") } else { tr!("Se delen alene") };
        let text = if solo.is_some() { out } else { look };
        set_text(&ui.solo_text, text);
        for i in [&ui.solo_icon, &self.ui.d_solo_icon] {
            i.set_icon(if solo.is_some() { "arrow-left" } else { "rotate-cw" });
        }
        set_text(&self.ui.d_solo_text, text);
        let on = solo.is_some() || self.solo_target().is_some();
        ui.solo_btn.set_visible(on);
        self.ui.d_solo.set_visible(on);
        if let Some(slot) = self.ui.d_solo.parent() {
            slot.set_visible(on);
        }
        for b in [&ui.solo_btn, &self.ui.d_solo] {
            tip(b, if solo.is_some() { tr!("Tilbake til alle delene, i samme vinkel som før") } else { tr!("Vis bare denne delen, og se den fra alle sider") }, Some("F"));
        }
        show_slot(&ui.sides, solo.is_some() && three.is_some());
        show_slot(&ui.play, g.on() && solo.is_none() && self.opened().is_none());
        show_slot(&ui.way.root, g.on() && solo.is_none());
        if let Some(v) = three.filter(|_| solo.is_some()) {
            let cur = v.side();
            for (id, ..) in SIDES {
                if let Some(b) = ui.side_seg.button(id) {
                    class(&b, "pc-off", cur != Some(id));
                }
            }
            if let Some(c) = cur {
                ui.side_seg.set(c);
            }
        }
    }

    /// Tastene som hører til veiledningen og delen alene.
    pub(super) fn guide_key(self: &Rc<Self>, k: &Key) -> bool {
        let g = &self.guide;
        if k.key == gdk::Key::Escape && g.solo().is_some() {
            self.set_solo(None);
            return true;
        }
        if matches!(k.key, gdk::Key::f | gdk::Key::F) && (g.solo().is_some() || self.solo_target().is_some()) {
            self.toggle_solo();
            return true;
        }
        if !g.on() {
            return false;
        }
        match k.key {
            gdk::Key::Page_Down | gdk::Key::KP_Page_Down => self.turn_page(1),
            gdk::Key::Page_Up | gdk::Key::KP_Page_Up => self.turn_page(-1),
            gdk::Key::Home | gdk::Key::KP_Home => self.go_step(if g.apart.get() { g.len() - 1 } else { 0 }),
            gdk::Key::End | gdk::Key::KP_End => self.go_step(if g.apart.get() { 0 } else { g.len() - 1 }),
            _ => return false,
        }
        true
    }
}

/// Går til et trinn, med delene satt et bestemt sted (skjermbilder). `None`
/// lukker veiledningen.
pub(crate) fn debug_guide(step: Option<&str>, apart: bool, t: Option<f64>) {
    let Some(p) = super::current() else { return };
    let Some(id) = step.and_then(Id::from_key) else {
        p.stop_guide();
        return;
    };
    p.start_guide();
    p.guide.apart.set(apart);
    p.ui.guide.way.set(if apart { "ta" } else { "bygg" });
    let at = keep(&p.guide.steps.borrow(), id);
    p.go_step(at);
    if let Some(t) = t {
        p.flat.put_guide(t);
        if let Some(v) = p.view.borrow().clone() {
            v.put_guide(t);
        }
        p.sync_play();
    }
}

/// Viser det som er valgt alene, fra en av sidene (skjermbilder).
pub(crate) fn debug_solo(on: bool, side: Option<&str>, turn: (f32, f32)) {
    let Some(p) = super::current() else { return };
    let to = p.solo_target().filter(|_| on);
    p.set_solo(to);
    if let Some(v) = p.three() {
        if let Some(s) = side {
            v.set_side(s);
        }
        v.rotate_by(turn.0, turn.1);
    }
}

/// Viser eller skjuler et felt i kontrollinja, med plassen det står i.
pub(super) fn show_slot(w: &impl IsA<gtk::Widget>, on: bool) {
    let mut at: Option<gtk::Widget> = Some(w.clone().upcast());
    while let Some(x) = at {
        if x.is::<gtk::FlowBoxChild>() {
            x.set_visible(on);
            return;
        }
        at = x.parent();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc3d::{Config, Found};
    use rigg_core::pcview::PcView as Setup;

    fn plan(s: &Setup, disks: [usize; 3]) -> Vec<Step> {
        guide::plan(&Config::resolve(s, &Found { gpu: Some(String::new()), gpu_fans: Some(3), disks: Some(disks) }))
    }

    #[test]
    fn et_nytt_oppsett_beholder_trinnet_eller_det_naermeste_for() {
        let aio = plan(&Setup::default(), [1, 1, 1]);
        let air = plan(&Setup { cooler: "air".into(), ..Default::default() }, [1, 0, 1]);
        assert_eq!(aio[keep(&aio, Id::Gpu)].id, Id::Gpu);
        assert_eq!(air[keep(&air, Id::Gpu)].id, Id::Gpu);
        assert_eq!(air[keep(&air, Id::Ssd)].id, Id::Hdd, "disken er tatt ut");
        assert_eq!(air[keep(&air, Id::Pump)].id, Id::Fans, "pumpen finnes ikke med luftkjøler");
        assert_eq!(aio[keep(&aio, Id::Board)].id, Id::Board);
    }

    #[test]
    fn demontering_teller_fra_den_andre_enden() {
        let s = State::default();
        *s.steps.borrow_mut() = plan(&Setup::default(), [1, 1, 1]);
        let n = s.len();
        assert_eq!((s.shown(0), s.shown(n - 1)), (0, n - 1));
        s.apart.set(true);
        assert_eq!((s.shown(0), s.shown(n - 1)), (n - 1, 0), "glasset er det første som tas av");
    }

    #[test]
    fn kablene_telles_som_plugger() {
        let p = plan(&Setup::default(), [1, 1, 1]);
        let of = |id: Id| total(p.iter().find(|s| s.id == id).unwrap());
        assert_eq!(of(Id::Cables), "4 plugger");
        assert_eq!((of(Id::Ram).as_str(), of(Id::Cpu).as_str()), ("4 deler", "1 del"));
    }
}
