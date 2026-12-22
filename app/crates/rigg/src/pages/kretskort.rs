//! Kretskort: kortmodellen og prinsippskjemaet over hverandre, med felles
//! valg. Klikk en komponent i den ene, og den andre viser den samme. Alt er
//! en illustrasjon med typiske verdier; siden leser bare viftefart og
//! lysfarge, og styrer ingenting.
//!
//! Kretskortet tegnes flatt (`board::flat`) eller i 3D (`lys3d`), etter samme
//! regel som RGB-lys. I ro tegnes ingenting. Når ingen ser modellen (en annen
//! side, minimert vindu eller bare prinsippskjemaet framme), stopper løkka, og
//! 3D-ressursene slippes etter noen sekunder (`widgets::lease`).

use super::{Key, Page, lys};
use crate::board::canvas::Canvas;
use crate::board::flat::FlatBoard;
use crate::board::overlay::{self, Overlay};
use crate::board::parts::{self, Comp, Family, Kind, Net};
use crate::board::schematic::{Colors, Marks, Schematic};
use crate::board::sheet;
use crate::board::text;
use crate::board::tours::{self, TOURS};
use crate::lys3d::{CardView, Subject, fans, pcbtex::Mask};
use crate::motion::Level;
use crate::rgb::Engine;
use crate::state::App;
use crate::widgets::lease::{self, Lease};
use crate::widgets::locked::{self, Columns};
use crate::widgets::wrap::Wrap;
use crate::widgets::{Seg, button, class, clear, hbox, label, set_text, tip, vbox};
use gtk::prelude::*;
use gtk::{gdk, glib};
use rigg_core::{tr, trf, trn};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Så skilt er delene i viftemotoren når den åpnes i 3D.
const MOTOR_SPREAD: f64 = 0.55;

/// Hvor et valg ble gjort. Flaten der brukeren klikket, flyttes ikke.
#[derive(Clone, Copy, PartialEq, Eq)]
enum From {
    Board,
    Sheet,
    Panel,
}

struct Ui {
    root: gtk::Box,
    subject: Seg,
    layout: Seg,
    mode: Seg,
    side: Seg,
    side_pair: gtk::Box,
    mask: Seg,
    rotor: gtk::Switch,
    rotor_pair: gtk::Box,
    spread: gtk::Scale,
    spread_pair: gtk::Box,
    glow: gtk::Switch,
    glow_pair: gtk::Box,
    stage: gtk::Overlay,
    stack: gtk::Stack,
    board_chip: gtk::Label,
    fan_chip: gtk::Label,
    loading: gtk::Label,
    flat_canvas: Canvas,
    flat: Rc<FlatBoard>,
    sheet_stage: gtk::Overlay,
    sheet_canvas: Canvas,
    sheet: Rc<Schematic>,
    sheet_chip: gtk::Label,
    search: gtk::SearchEntry,
    info: gtk::Box,
    info_scroll: gtk::ScrolledWindow,
}

struct Board {
    app: Rc<App>,
    ui: Ui,
    view: RefCell<Option<Rc<CardView>>>,
    engine: RefCell<Engine>,
    want_3d: Cell<bool>,
    gl_failed: Cell<bool>,
    subject: Cell<Subject>,
    back: Cell<bool>,
    selected: Cell<Option<usize>>,
    net: Cell<Option<Net>>,
    tour: Cell<Option<(usize, usize)>>,
    visible: Cell<bool>,
    /// Vinduet er minimert, dekket eller på et annet arbeidsområde.
    away: Cell<bool>,
    ticking: Cell<bool>,
    last_us: Cell<i64>,
    lease: Rc<Lease>,
}

thread_local! {
    static CURRENT: RefCell<std::rc::Weak<Board>> = const { RefCell::new(std::rc::Weak::new()) };
}

/// Styrer siden i skjermbildeplanen: `velg=Q4`, `nett=+12V`, `tur=kjerne/4`,
/// `3d=ja`, `kort=motor`, `maske=gronn`, `del=skjema`, `rotor=av`, `side=bak`,
/// `zoom=2`, `lys=ja`.
pub(crate) fn debug(cmd: &str) {
    let Some(p) = CURRENT.with(|c| c.borrow().upgrade()) else { return };
    let (key, value) = cmd.split_once('=').unwrap_or((cmd, ""));
    match key {
        "velg" if value.is_empty() => p.clear_choice(),
        "velg" => p.select(parts::index(value), From::Panel),
        "nett" => p.select_net(parts::all().iter().flat_map(|c| &c.nets).find(|n| n.name() == value).copied(), From::Panel),
        "tur" => {
            let (id, n) = value.split_once('/').unwrap_or((value, "0"));
            p.set_tour(tours::find(id).map(|t| (t, n.parse().unwrap_or(0))));
        }
        "3d" => p.set_mode(value == "ja"),
        "kort" => p.set_subject(if value == "motor" { Subject::Motor } else { Subject::Card }),
        "maske" => p.set_mask(Mask::from_id(value)),
        "del" => {
            p.ui.layout.set(value);
            p.set_layout(value);
        }
        "rotor" => p.ui.rotor.set_active(value != "av"),
        "side" => p.set_back(value == "bak"),
        "lys" => p.ui.glow.set_active(value == "ja"),
        "sok" => p.ui.search.set_text(value),
        "vifter" => lys::debug_fans(match value {
            "av" => None,
            "ingen" => Some([fans::Fan::Unknown; 2]),
            v => {
                let one = |t: &str| t.strip_prefix('p').map_or_else(|| fans::Fan::Rpm(t.parse().unwrap_or(0.0)), |p| fans::Fan::Percent(p.parse().unwrap_or(0.0)));
                let (a, b) = v.split_once(',').unwrap_or((v, v));
                Some([one(a), one(b)])
            }
        }),
        "tell" => {
            let t = p.view.borrow().as_ref().map(|v| v.timing.get()).unwrap_or_default();
            let mean = if t.frames > 0 { t.draw_ms_sum / t.frames as f64 } else { 0.0 };
            eprintln!("KRETSKORT_MAAL {value}: 2d {} · skjema {} · 3d {} ({mean:.2}/{:.1} ms, bygd {:.0} ms) · {}", p.ui.flat_canvas.draws(), p.ui.sheet_canvas.draws(), t.frames, t.draw_ms_max, t.build_ms, lys::debug_state());
        }
        "zoom" => p.zoom(value.parse().unwrap_or(1.0)),
        _ => eprintln!("ukjent: {cmd}"),
    }
}

pub(crate) fn debug_view() -> Option<(String, bool)> {
    let p = CURRENT.with(|c| c.borrow().upgrade())?;
    p.view.borrow().as_ref().map(|v| v.debug_state())
}

struct Wrapper(Rc<Board>);

impl Page for Wrapper {
    fn widget(&self) -> gtk::Widget {
        self.0.ui.root.clone().upcast()
    }
    fn scrolls(&self) -> bool {
        false
    }
    fn show(&self, query: Option<&str>) {
        self.0.show();
        if let Some(id) = query.and_then(|q| q.strip_prefix("velg=")) {
            self.0.select(parts::index(id), From::Panel);
        }
    }
    fn hide(&self) {
        self.0.hide();
    }
    fn window_hidden(&self, hidden: bool) {
        self.0.away.set(hidden);
        self.0.sync_awake();
        self.0.sync_fans();
    }
    fn on_key(&self, k: &Key) -> bool {
        self.0.key(k)
    }
}

fn chip(text: &str) -> gtk::Label {
    let l = label(text, &["stage-chip"]);
    l.set_halign(gtk::Align::Start);
    l.set_valign(gtk::Align::End);
    l.set_can_target(false);
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    l
}

/// Samme høyde som parene med tekst, så linjen står rett.
fn boxed(w: &impl IsA<gtk::Widget>) -> gtk::Box {
    let b = hbox(0, &["pair"]);
    b.append(w);
    b
}

fn pair(name: &str, w: &impl IsA<gtk::Widget>) -> gtk::Box {
    let b = hbox(6, &["pair"]);
    b.set_valign(gtk::Align::Center);
    b.append(&label(name, &["muted", "sm"]));
    b.append(w);
    b
}

fn switch(name: &str, on: bool) -> gtk::Switch {
    let s = gtk::Switch::new();
    s.set_active(on);
    s.set_valign(gtk::Align::Center);
    s.update_property(&[gtk::accessible::Property::Label(name)]);
    s
}

pub fn build(app: &Rc<App>) -> Box<dyn Page> {
    let root = vbox(8, &["page", "kretskort", "fill"]);

    let bar = Wrap::new();
    bar.add_css_class("kk-bar");
    bar.set_gap(16);
    let subject = Seg::new(&[("kort", tr!("Kretskort")), ("motor", tr!("Viftemotor"))], "kort", tr!("Modell")).small();
    bar.append(&boxed(&subject.root));
    let layout = Seg::new(&[("delt", tr!("Begge")), ("kort", tr!("Modell")), ("skjema", tr!("Skjema"))], "delt", tr!("Visning")).small();
    bar.append(&pair(tr!("Vis"), &layout.root));
    let mode = Seg::new(&[("2d", tr!("2D")), ("3d", tr!("3D"))], "2d", tr!("Tegnemåte")).small();
    bar.append(&boxed(&mode.root));
    let side = Seg::new(&[("foran", tr!("Forside")), ("bak", tr!("Bakside"))], "foran", tr!("Side")).small();
    let side_pair = boxed(&side.root);
    bar.append(&side_pair);
    let mask = Seg::new(&[("svart", tr!("Sort")), ("gronn", tr!("Grønt"))], "svart", tr!("Farge på kretskortet")).small();
    bar.append(&boxed(&mask.root));
    let rotor = switch(tr!("Rotor"), true);
    let rotor_pair = pair(tr!("Rotor"), &rotor);
    bar.append(&rotor_pair);
    let spread = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
    spread.set_value(MOTOR_SPREAD * 100.0);
    spread.set_draw_value(false);
    spread.set_size_request(110, -1);
    spread.add_css_class("ctl-scale");
    spread.update_property(&[gtk::accessible::Property::Label(tr!("Skill delene"))]);
    let spread_pair = pair(tr!("Skill delene"), &spread);
    bar.append(&spread_pair);
    let glow = switch(tr!("Lys fra kortet"), false);
    let glow_pair = pair(tr!("Lys fra kortet"), &glow);
    bar.append(&glow_pair);
    root.append(&bar);

    // Modellen.
    let stage = gtk::Overlay::new();
    stage.add_css_class("kk-stage");
    stage.set_hexpand(true);
    stage.set_vexpand(true);
    let stack = gtk::Stack::new();
    let flat_canvas = Canvas::new(tr!("Kretskortet"));
    let flat = FlatBoard::new(&flat_canvas);
    stack.add_named(&flat_canvas, Some("2d"));
    stage.set_child(Some(&stack));
    let board_chip = chip("");
    stage.add_overlay(&board_chip);
    let fan_chip = chip("");
    fan_chip.set_halign(gtk::Align::End);
    stage.add_overlay(&fan_chip);
    let loading = chip(tr!("Tegner kretskortet …"));
    loading.set_halign(gtk::Align::Center);
    loading.set_valign(gtk::Align::Center);
    loading.set_visible(false);
    stage.add_overlay(&loading);

    // Skjemaet.
    let sheet_stage = gtk::Overlay::new();
    sheet_stage.add_css_class("kk-sheet");
    sheet_stage.set_hexpand(true);
    sheet_stage.set_vexpand(true);
    let sheet_canvas = Canvas::new(tr!("Prinsippskjema for skjermkortet"));
    let sheet = Rc::new(Schematic::new());
    sheet_canvas.set_scene(sheet.clone());
    sheet_stage.set_child(Some(&sheet_canvas));
    let sheet_chip = chip("");
    sheet_stage.add_overlay(&sheet_chip);

    let main = gtk::Box::new(gtk::Orientation::Vertical, 8);
    main.set_homogeneous(true);
    main.append(&stage);
    main.append(&sheet_stage);

    // Forklaringen.
    let aside = vbox(8, &["group", "kk-side"]);
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some(tr!("Søk: spole, Q4, +12V …")));
    search.update_property(&[gtk::accessible::Property::Label(tr!("Søk etter komponent"))]);
    aside.append(&search);
    let info = vbox(8, &["kk-info"]);
    let info_scroll = gtk::ScrolledWindow::new();
    info_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    info_scroll.set_vexpand(true);
    info_scroll.set_min_content_height(190);
    info_scroll.set_child(Some(&info));
    aside.append(&info_scroll);
    let note = label(tr!("Illustrert modell og prinsippskjema. Plassering, verdier og ledere er typiske, ikke målt på kortet ditt."), &["sm", "dim", "kk-note"]);
    note.set_wrap(true);
    note.set_xalign(0.0);
    aside.append(&note);
    let columns = Columns::new(&main, &aside, 300, 860);
    columns.set_fill(true);
    columns.set_vexpand(true);
    // Smalt vindu: modellen, skjemaet og forklaringen under hverandre i én rull.
    let scroll = info_scroll.clone();
    columns.connect_narrow(move |stacked, _| {
        scroll.set_vscrollbar_policy(if stacked { gtk::PolicyType::Never } else { gtk::PolicyType::Automatic });
    });
    let port = gtk::Viewport::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
    port.set_vscroll_policy(gtk::ScrollablePolicy::Natural);
    port.set_scroll_to_focus(true);
    port.set_child(Some(&columns));
    let outer = gtk::ScrolledWindow::new();
    outer.set_hscrollbar_policy(gtk::PolicyType::Never);
    outer.set_vexpand(true);
    outer.set_child(Some(&port));
    root.append(&outer);

    let stored = locked::stored(app).lys;
    let want_3d = lys::initial_view(&app.settings().lys3d, stored["boardView"].as_str()) == "3d";
    let page = Rc::new_cyclic(|me: &std::rc::Weak<Board>| Board {
        app: app.clone(),
        ui: Ui { root, subject, layout, mode, side, side_pair, mask, rotor, rotor_pair, spread, spread_pair, glow, glow_pair, stage, stack, board_chip, fan_chip, loading, flat_canvas, flat, sheet_stage, sheet_canvas, sheet, sheet_chip, search, info, info_scroll },
        view: RefCell::new(None),
        engine: RefCell::new(Engine::new()),
        want_3d: Cell::new(want_3d),
        gl_failed: Cell::new(false),
        subject: Cell::new(Subject::Card),
        back: Cell::new(false),
        selected: Cell::new(None),
        net: Cell::new(None),
        tour: Cell::new(None),
        visible: Cell::new(false),
        away: Cell::new(false),
        ticking: Cell::new(false),
        last_us: Cell::new(0),
        lease: {
            let w = me.clone();
            Lease::new(move || {
                if let Some(p) = w.upgrade() {
                    p.release();
                }
            })
        },
    });
    CURRENT.with(|c| *c.borrow_mut() = Rc::downgrade(&page));
    page.zoom_buttons(&page.ui.stage, false);
    page.zoom_buttons(&page.ui.sheet_stage, true);
    page.wire();
    page.sync_controls();
    page.render_info();
    page.name_hovered(&page.ui.board_chip, None);
    page.name_hovered(&page.ui.sheet_chip, None);
    Box::new(Wrapper(page))
}

/// En prikk i nettets farge og navnet.
fn dot_markup(app: &App, f: Family, text: &str) -> String {
    let [r, g, b] = overlay::color(f, crate::theme::resolved_dark(app)).map(|v| (v * 255.0).round() as u8);
    format!("<span foreground=\"#{r:02x}{g:02x}{b:02x}\">●</span> {}", glib::markup_escape_text(text))
}

/// Rammen rundt alle rammene.
fn around(rects: impl Iterator<Item = [f64; 4]>) -> [f64; 4] {
    rects.fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |a, r| [a[0].min(r[0]), a[1].min(r[1]), a[2].max(r[2]), a[3].max(r[3])])
}

/// Treffene på et søk: referansen først, så type, verdi og nett.
fn find(query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u8, usize)> = parts::all()
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let id = c.id.to_lowercase();
            let rank = if id == q {
                0
            } else if text::name(c).to_lowercase().contains(&q) {
                1
            } else if id.starts_with(&q) {
                2
            } else if c.nets.iter().any(|n| n.name().to_lowercase().starts_with(&q)) {
                3
            } else if c.value.to_lowercase().contains(&q) {
                4
            } else {
                return None;
            };
            Some((rank, i))
        })
        .collect();
    hits.sort();
    hits.into_iter().map(|h| h.1).collect()
}

impl Board {
    fn motion(&self) -> Level {
        crate::motion::level(&self.app)
    }

    fn three(&self) -> bool {
        self.view.borrow().is_some()
    }

    fn mask(&self) -> Mask {
        Mask::from_id(locked::stored(&self.app).lys["mask"].as_str().unwrap_or(""))
    }

    fn store(&self, key: &str, value: &str) {
        locked::update(&self.app, "lys", |s| {
            if !s.lys.is_object() {
                s.lys = json!({});
            }
            s.lys[key] = json!(value);
        });
    }

    fn zoom_buttons(self: &Rc<Self>, over: &gtk::Overlay, sheet: bool) {
        let b = vbox(2, &["kk-zoom"]);
        b.set_halign(gtk::Align::End);
        b.set_valign(gtk::Align::Start);
        for (icon, name, key, f) in [("minus", tr!("Zoom ut"), "−", 1.0 / 1.4), ("plus", tr!("Zoom inn"), "+", 1.4), ("rotate-ccw", tr!("Vis alt"), "0", 0.0)] {
            let btn = button(Some(icon), None, &["flat", "sm"]);
            tip(&btn, name, Some(key));
            btn.update_property(&[gtk::accessible::Property::Label(name)]);
            let w = Rc::downgrade(self);
            btn.connect_clicked(move |_| {
                let Some(p) = w.upgrade() else { return };
                match (sheet, f > 0.0) {
                    (true, true) => p.ui.sheet_canvas.zoom_by(f),
                    (true, false) => p.ui.sheet_canvas.show_all(),
                    (false, true) => p.zoom(f),
                    (false, false) => p.home(),
                }
            });
            b.append(&btn);
        }
        over.add_overlay(&b);
    }

    fn zoom(self: &Rc<Self>, f: f64) {
        if let Some(v) = self.view.borrow().as_ref() {
            v.zoom_by(f as f32);
        } else {
            self.ui.flat_canvas.zoom_by(f);
        }
        self.kick();
    }

    /// Hele modellen.
    fn home(self: &Rc<Self>) {
        if let Some(v) = self.view.borrow().as_ref() {
            v.set_view(self.home_view());
        } else {
            self.ui.flat_canvas.show_all();
        }
        self.kick();
    }

    /// Begge flatene tilbake til hele modellen; med motoren valgt viser skjemaet blokken dens.
    fn overview(self: &Rc<Self>) {
        self.home();
        let block = parts::index("U20").and_then(sheet::symbol_of).map(|s| sheet::sheet().symbols[s.0].rect).and_then(|r| sheet::block_at([r[0], r[1]]));
        match block.filter(|_| self.subject.get() == Subject::Motor) {
            Some(b) => self.ui.sheet_canvas.show_rect(sheet::sheet().blocks[b].rect, 2.0),
            None => self.ui.sheet_canvas.show_all(),
        }
    }

    fn home_view(&self) -> &'static str {
        match (self.subject.get(), self.back.get()) {
            (Subject::Motor, _) => "skraatt",
            (Subject::Card, true) => "bakfra",
            (Subject::Card, false) => "ovenfra",
        }
    }

    fn wire(self: &Rc<Self>) {
        let ui = &self.ui;
        /// Kaller `f` med siden når brukeren endrer noe.
        macro_rules! on {
            ($p:ident, $v:ident, $body:expr) => {{
                let w = Rc::downgrade(self);
                move |$v: &str| {
                    if let Some($p) = w.upgrade() {
                        $body;
                    }
                }
            }};
        }
        ui.subject.connect(on!(p, v, {
            p.selected.set(None);
            p.net.set(None);
            p.tour.set(None);
            let motor = v == "motor";
            p.set_subject(if motor { Subject::Motor } else { Subject::Card });
            p.ui.rotor.set_active(true);
            p.apply(From::Board);
            p.overview();
        }));
        ui.layout.connect(on!(p, v, p.set_layout(v)));
        ui.mode.connect(on!(p, v, {
            p.gl_failed.set(false);
            p.store("boardView", v);
            p.set_mode(v == "3d");
        }));
        ui.side.connect(on!(p, v, p.set_back(v == "bak")));
        ui.mask.connect(on!(p, v, p.set_mask(Mask::from_id(v))));
        let w = Rc::downgrade(self);
        ui.rotor.connect_active_notify(move |_| {
            if let Some(p) = w.upgrade() {
                p.sync_rotor();
            }
        });
        let w = Rc::downgrade(self);
        ui.spread.connect_value_changed(move |s| {
            if let Some(p) = w.upgrade()
                && let Some(v) = p.view.borrow().as_ref()
            {
                v.set_explode(s.value() / 100.0, true);
            }
        });
        let w = Rc::downgrade(self);
        ui.glow.connect_active_notify(move |_| {
            if let Some(p) = w.upgrade() {
                p.sync_glow();
            }
        });

        let w = Rc::downgrade(self);
        *ui.flat.on_comp.borrow_mut() = Some(Box::new(move |c| {
            if let Some(p) = w.upgrade() {
                p.select(c, From::Board);
            }
        }));
        let w = Rc::downgrade(self);
        *ui.flat.on_hover.borrow_mut() = Some(Box::new(move |c, _| {
            if let Some(p) = w.upgrade() {
                p.name_hovered(&p.ui.board_chip, c);
            }
        }));
        let w = Rc::downgrade(self);
        *ui.sheet.on_comp.borrow_mut() = Some(Box::new(move |c| {
            if let Some(p) = w.upgrade() {
                p.select(c, From::Sheet);
            }
        }));
        let w = Rc::downgrade(self);
        *ui.sheet.on_hover.borrow_mut() = Some(Box::new(move |c, _| {
            if let Some(p) = w.upgrade() {
                p.name_hovered(&p.ui.sheet_chip, c);
            }
        }));
        let w = Rc::downgrade(self);
        *ui.sheet.on_net.borrow_mut() = Some(Box::new(move |n| {
            if let Some(p) = w.upgrade() {
                p.select_net(Some(n), From::Sheet);
            }
        }));
        let w = Rc::downgrade(self);
        *ui.sheet.on_block.borrow_mut() = Some(Box::new(move |r| {
            if let Some(p) = w.upgrade() {
                p.ui.sheet_canvas.show_rect(r, 2.0);
            }
        }));

        let w = Rc::downgrade(self);
        ui.search.connect_search_changed(move |_| {
            if let Some(p) = w.upgrade() {
                p.render_info();
            }
        });
        let w = Rc::downgrade(self);
        ui.search.connect_activate(move |e| {
            if let Some(p) = w.upgrade()
                && let Some(i) = find(&e.text()).first()
            {
                p.choose(*i);
            }
        });
        let w = Rc::downgrade(self);
        ui.search.connect_stop_search(move |e| {
            e.set_text("");
            if let Some(p) = w.upgrade() {
                p.ui.sheet_canvas.grab_focus();
            }
        });

        let w = Rc::downgrade(self);
        self.app.on_telemetry.connect(move |_| {
            if let Some(p) = w.upgrade() {
                p.sync_fans();
            }
        });
        let w = Rc::downgrade(self);
        self.app.on_devices.connect(move |_| {
            if let Some(p) = w.upgrade() {
                p.sync_fans();
            }
        });
        let w = Rc::downgrade(self);
        self.app.on_conn.connect(move |_| {
            if let Some(p) = w.upgrade() {
                p.sync_fans();
            }
        });
        let w = Rc::downgrade(self);
        self.app.on_theme.connect(move |_| {
            if let Some(p) = w.upgrade() {
                p.sync_colors();
                p.render_info();
            }
        });
        let w = Rc::downgrade(self);
        self.app.on_settings.connect(move |_| {
            if let Some(p) = w.upgrade() {
                p.sync_motion();
                p.kick();
            }
        });
    }

    // ------------------------------------------------------------ valgene

    fn select(self: &Rc<Self>, comp: Option<usize>, from: From) {
        // Et steg i turen: gå dit. Ellers er turen over.
        let step = self.tour.get().and_then(|(t, _)| comp.and_then(|c| TOURS[t].steps.iter().position(|s| parts::index(s.id) == Some(c))).map(|n| (t, n)));
        if step.is_some() {
            return self.set_tour(step);
        }
        self.tour.set(None);
        self.net.set(None);
        self.selected.set(comp);
        self.apply(from);
    }

    /// Valgt i søket eller en liste: søket er ferdig.
    fn choose(self: &Rc<Self>, comp: usize) {
        self.ui.search.set_text("");
        self.select(Some(comp), From::Panel);
    }

    fn select_net(self: &Rc<Self>, net: Option<Net>, from: From) {
        self.tour.set(None);
        self.net.set(net);
        if net.is_none_or(|n| self.selected.get().is_none_or(|c| !parts::all()[c].nets.contains(&n))) {
            self.selected.set(None);
        }
        self.apply(from);
    }

    fn set_tour(self: &Rc<Self>, tour: Option<(usize, usize)>) {
        self.net.set(None);
        let tour = tour.map(|(t, n)| (t, n.min(TOURS[t].steps.len() - 1)));
        self.tour.set(tour);
        self.selected.set(tour.and_then(|(t, n)| parts::index(TOURS[t].steps[n].id)));
        self.apply(From::Panel);
    }

    fn step_tour(self: &Rc<Self>, by: i32) {
        if let Some((t, n)) = self.tour.get() {
            let next = n as i32 + by;
            if next >= 0 && (next as usize) < TOURS[t].steps.len() {
                self.set_tour(Some((t, next as usize)));
            }
        }
    }

    /// Viser valget i begge flatene og i forklaringen.
    fn apply(self: &Rc<Self>, from: From) {
        let comps = parts::all();
        let selected = self.selected.get();
        if let Some(c) = selected.map(|i| &comps[i]) {
            self.set_subject(if c.motor { Subject::Motor } else { Subject::Card });
            if !c.motor {
                self.set_back(c.back);
            } else {
                // Rotoren dekker det som ligger under den.
                self.ui.rotor.set_active(c.kind == Kind::Rotor);
                self.sync_rotor();
            }
        }
        let path: Vec<usize> = match (self.tour.get(), self.net.get()) {
            (Some((t, n)), _) => TOURS[t].steps[..=n].iter().filter_map(|s| parts::index(s.id)).collect(),
            (None, Some(net)) => parts::on_net(net).collect(),
            _ => Vec::new(),
        };
        let mut over = Overlay::default();
        if let Some((t, n)) = self.tour.get() {
            over.routes = TOURS[t].routes(n);
        } else if let Some(net) = self.net.get() {
            over.frames = path.iter().filter(|i| Some(**i) != selected).map(|i| (*i, net.family())).collect();
        }
        *self.ui.sheet.marks.borrow_mut() = Marks { selected, path: if self.tour.get().is_some() { path.clone() } else { Vec::new() }, net: self.net.get() };
        self.ui.sheet_canvas.queue_draw();
        let quiet = !path.is_empty();
        self.ui.flat.set_marks(selected, path.clone(), if quiet { 0.55 } else { 0.0 }, over.clone());
        if let Some(v) = self.view.borrow().as_ref() {
            v.set_marks(selected, path.clone(), if quiet { 0.6 } else { 0.0 }, over.meshes());
        }
        if from != From::Board {
            self.show_on_board(&over);
        }
        if from != From::Sheet {
            self.show_on_sheet();
        }
        self.sync_controls();
        self.render_info();
        self.name_hovered(&self.ui.board_chip, None);
        self.name_hovered(&self.ui.sheet_chip, None);
        self.kick();
    }

    fn show_on_board(&self, over: &Overlay) {
        if let Some(net) = self.net.get() {
            return self.show_net_on_board(net);
        }
        let Some(i) = self.selected.get() else { return };
        let c = &parts::all()[i];
        // I en tur vises banen fram til komponenten sammen med den.
        let last = self.tour.get().filter(|(_, n)| *n > 0).and_then(|(t, n)| {
            let before = TOURS[t].routes(n - 1).len();
            over.routes.get(before)
        });
        if let Some(v) = self.view.borrow().as_ref() {
            match last {
                Some(r) => {
                    let mut pts = r.pts.clone();
                    pts.extend([[c.x - c.w / 2.0, c.y - c.h / 2.0], [c.x + c.w / 2.0, c.y + c.h / 2.0]]);
                    v.fly_over(&pts);
                }
                None => v.fly_to(i),
            }
            return;
        }
        let r = self.ui.flat.rect_of(i);
        let pad = ((r[2] - r[0]).max(r[3] - r[1]) * 0.9).max(if last.is_some() { 9.0 } else { 3.0 });
        let mut show = [r[0] - pad, r[1] - pad, r[2] + pad, r[3] + pad];
        for p in last.iter().flat_map(|r| &r.pts) {
            show = [show[0].min(p[0] - 2.0), show[1].min(-p[1] - 2.0), show[2].max(p[0] + 2.0), show[3].max(-p[1] + 2.0)];
        }
        if c.kind == Kind::Rotor || c.kind == Kind::Magnet {
            self.ui.flat_canvas.show_all();
        } else {
            self.ui.flat_canvas.show_rect(show, 40.0);
        }
    }

    /// Alle delene på nettet i ett utsnitt.
    fn show_net_on_board(&self, net: Net) {
        let motor = self.subject.get() == Subject::Motor;
        let on: Vec<usize> = parts::on_net(net).filter(|i| parts::all()[*i].motor == motor && (motor || parts::all()[*i].back == self.back.get())).collect();
        if on.is_empty() {
            return;
        }
        if let Some(v) = self.view.borrow().as_ref() {
            if !motor {
                v.fly_over(&on.iter().map(|i| &parts::all()[*i]).flat_map(|c| [[c.x - c.w / 2.0, c.y - c.h / 2.0], [c.x + c.w / 2.0, c.y + c.h / 2.0]]).collect::<Vec<_>>());
            }
            return;
        }
        let r = around(on.iter().map(|i| self.ui.flat.rect_of(*i)));
        self.ui.flat_canvas.show_rect([r[0] - 4.0, r[1] - 4.0, r[2] + 4.0, r[3] + 4.0], 40.0);
    }

    fn show_on_sheet(&self) {
        if let Some(net) = self.net.get() {
            let s = sheet::sheet();
            let on = s.symbols.iter().filter(|x| parts::all()[x.comp].nets.contains(&net)).map(|x| x.rect);
            return self.ui.sheet_canvas.show_rect(around(on), 1.8);
        }
        let Some((i, _)) = self.selected.get().and_then(sheet::symbol_of) else { return };
        let r = sheet::sheet().symbols[i].rect;
        // Symbolet med det nærmeste rundt, men innenfor blokken.
        let mid = [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
        let half = [((r[2] - r[0]) * 0.9).max(330.0), ((r[3] - r[1]) * 0.75).max(150.0)];
        self.ui.sheet_canvas.show_rect([mid[0] - half[0], mid[1] - half[1], mid[0] + half[0], mid[1] + half[1]], 1.8);
    }

    fn name_hovered(&self, chip: &gtk::Label, comp: Option<usize>) {
        let sheet = chip == &self.ui.sheet_chip;
        let shown = match comp {
            Some(i) => {
                let c = &parts::all()[i];
                [c.id.as_str(), text::name(c), c.value].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
            }
            None if sheet => tr!("Prinsippskjema · ikke målt · klikk en blokk, et symbol eller en ledning").into(),
            None if self.three() => tr!("Illustrert modell · dra for å vri, høyre knapp flytter, rull for å zoome").into(),
            None => tr!("Illustrert modell · dra for å flytte, rull for å zoome").into(),
        };
        set_text(chip, &shown);
        class(chip, "stage-hint", comp.is_none());
    }

    // ------------------------------------------------------------ flatene

    fn set_layout(self: &Rc<Self>, v: &str) {
        self.ui.stage.set_visible(v != "skjema");
        self.ui.sheet_stage.set_visible(v != "kort");
        self.sync_awake();
    }

    fn set_subject(self: &Rc<Self>, s: Subject) {
        if self.subject.replace(s) == s {
            return;
        }
        if self.three() {
            self.drop_3d();
            self.create_3d();
        }
        self.sync_look();
        self.sync_rotor();
        self.sync_controls();
        self.sync_awake();
    }

    fn set_back(self: &Rc<Self>, back: bool) {
        if self.back.replace(back) == back {
            return;
        }
        self.sync_look();
        if let Some(v) = self.view.borrow().as_ref()
            && self.subject.get() == Subject::Card
        {
            v.set_view(self.home_view());
        }
        self.sync_controls();
        self.kick();
    }

    fn set_mask(self: &Rc<Self>, m: Mask) {
        self.store("mask", m.id());
        self.ui.mask.set(m.id());
        self.sync_look();
        if let Some(v) = self.view.borrow().as_ref() {
            v.set_mask(m);
        }
        self.kick();
    }

    fn set_mode(self: &Rc<Self>, three: bool) {
        self.want_3d.set(three);
        if self.visible.get() {
            self.ensure_mode();
        }
    }

    fn ensure_mode(self: &Rc<Self>) {
        let want = self.want_3d.get() && !self.gl_failed.get();
        if want && !self.three() {
            self.create_3d();
        } else if !want && self.three() {
            self.drop_3d();
        }
        self.ui.stack.set_visible_child_name(if want { "3d" } else { "2d" });
        self.sync_controls();
        self.name_hovered(&self.ui.board_chip, None);
        self.sync_awake();
    }

    /// Kan noen se modellen nå?
    fn active(&self) -> bool {
        self.visible.get() && !self.away.get() && self.ui.stage.get_visible()
    }

    /// Starter eller stopper tegningen, og henter eller slipper ressursene.
    fn sync_awake(self: &Rc<Self>) {
        let on = self.active();
        let view = self.view.borrow().clone();
        self.ui.flat.set_awake(on && view.is_none());
        if !on {
            if let Some(v) = &view {
                v.set_running(false);
            }
            let wait = match &view {
                None => lease::FLAT,
                Some(_) if self.visible.get() && self.away.get() => lease::WINDOW,
                Some(_) => lease::PAGE,
            };
            self.lease.later(wait, view.is_some());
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

    /// Slipper det som bare trengs når modellen er synlig. Valget, kameraet og
    /// lagene står.
    fn release(&self) {
        if self.active() {
            return;
        }
        if let Some(v) = self.view.borrow().as_ref() {
            v.park();
        }
        self.ui.loading.set_visible(false);
        self.ui.flat.release();
        glib::idle_add_local_once(crate::widgets::trim_memory);
    }

    fn create_3d(self: &Rc<Self>) {
        let v = CardView::with_subject(self.subject.get());
        v.set_motion(self.motion());
        let w = Rc::downgrade(self);
        *v.on_wake.borrow_mut() = Some(Box::new(move || {
            if let Some(p) = w.upgrade() {
                p.kick();
            }
        }));
        let w = Rc::downgrade(self);
        *v.on_hover.borrow_mut() = Some(Box::new(move |info, _, _| {
            if let Some(p) = w.upgrade() {
                p.name_hovered(&p.ui.board_chip, info.and_then(|i| i.comp));
            }
        }));
        let w = Rc::downgrade(self);
        *v.on_part.borrow_mut() = Some(Box::new(move |info| {
            if let Some(p) = w.upgrade() {
                p.select(info.and_then(|i| i.comp), From::Board);
            }
        }));
        let w = Rc::downgrade(self);
        *v.on_ready.borrow_mut() = Some(Box::new(move |first| {
            let w = w.clone();
            glib::idle_add_local_once(move || {
                let Some(p) = w.upgrade() else { return };
                p.ui.loading.set_visible(false);
                // Etter en hvile står kameraet og lagene slik de var.
                if first {
                    p.sync_view();
                }
            });
        }));
        let w = Rc::downgrade(self);
        *v.on_fail.borrow_mut() = Some(Box::new(move |_| {
            let w = w.clone();
            glib::idle_add_local_once(move || {
                if let Some(p) = w.upgrade() {
                    p.gl_failed.set(true);
                    p.ensure_mode();
                    p.app.toast(crate::toast::Toast::new(tr!("Kretskortet vises i 2D")).body(tr!("3D kunne ikke tegnes med grafikken her.")));
                }
            });
        }));
        // Den andre 3D-siden slipper grafikkminnet før denne tar sitt.
        self.lease.hold(true);
        v.set_running(self.active());
        self.ui.stack.add_named(&v.dock.root, Some("3d"));
        self.ui.stack.set_visible_child_name("3d");
        self.ui.loading.set_visible(true);
        *self.view.borrow_mut() = Some(v);
        self.sync_colors();
    }

    /// Alt 3D-modellen skal vise, når den er bygd.
    fn sync_view(self: &Rc<Self>) {
        let Some(v) = self.view.borrow().clone() else { return };
        v.set_mask(self.mask());
        v.spin_like(lys::readings(&self.app));
        if self.subject.get() == Subject::Motor {
            v.set_explode(self.ui.spread.value() / 100.0, true);
        } else {
            v.set_step(3);
        }
        v.set_view(self.home_view());
        self.sync_colors();
        self.sync_rotor();
        self.sync_glow();
        self.apply(From::Panel);
    }

    fn drop_3d(&self) {
        let Some(v) = self.view.borrow_mut().take() else { return };
        v.set_running(false);
        self.ui.stack.remove(&v.dock.root);
        self.ui.loading.set_visible(false);
        glib::idle_add_local_once(crate::widgets::trim_memory);
    }

    fn sync_look(&self) {
        self.ui.flat.set_look(self.subject.get(), self.back.get(), self.mask());
    }

    fn sync_rotor(self: &Rc<Self>) {
        let on = self.ui.rotor.is_active();
        self.ui.flat.set_rotor(on);
        if let Some(v) = self.view.borrow().as_ref()
            && self.subject.get() == Subject::Motor
        {
            // Magnetringen kan ses alene når den er valgt.
            let magnet = self.selected.get().is_some_and(|i| parts::all()[i].kind == Kind::Magnet);
            v.set_step(if on { 0 } else if magnet { 1 } else { 2 });
        }
        self.kick();
    }

    /// Kortets lys på det bare kretskortet: samme farge som RGB-lys viser.
    fn sync_glow(self: &Rc<Self>) {
        let on = self.ui.glow.is_active();
        if let Some(v) = self.view.borrow().as_ref() {
            v.set_wash(on);
        }
        if on && let Some(target) = lys::shown_light() {
            let animate = self.motion() == Level::Full;
            let mut e = self.engine.borrow_mut();
            e.set_target(target, animate);
            e.tick(0.0, animate);
            if let Some(v) = self.view.borrow().as_ref() {
                v.set_lights(&e);
            }
        }
        self.kick();
    }

    fn sync_fans(self: &Rc<Self>) {
        if !self.visible.get() || self.away.get() {
            return;
        }
        let now = lys::readings(&self.app);
        self.ui.flat.spin_like(now[0]);
        if let Some(v) = self.view.borrow().as_ref() {
            v.spin_like(now);
        }
        let line = match now[0] {
            fans::Fan::Unknown => tr!("Vifte 1: ingen data").to_string(),
            f @ fans::Fan::Percent(_) => trf!("Vifte 1: {fart} (illustrert fart)", fart = f.text()),
            f => trf!("Vifte 1: {fart}", fart = f.text()),
        };
        set_text(&self.ui.fan_chip, &line);
        if self.subject.get() == Subject::Motor && now[0].rate() > 0.0 {
            self.kick();
        }
    }

    fn sync_colors(&self) {
        let c = |t: &str| crate::theme::rgba(&self.app, t);
        let dark = crate::theme::resolved_dark(&self.app);
        self.ui.sheet.colors.set(Some(Colors { paper: c("--card"), line: c("--text"), text: c("--text"), muted: c("--muted"), frame: c("--border"), accent: c("--accent"), soft: c("--hover"), dark }));
        self.ui.sheet_canvas.queue_draw();
        self.ui.flat.set_colors(c("--stage"), c("--stage-focus"));
        if let Some(v) = self.view.borrow().as_ref() {
            v.set_colors(c("--stage"), c("--stage-focus"));
        }
    }

    fn sync_motion(&self) {
        let m = self.motion();
        self.ui.flat_canvas.set_motion(m);
        self.ui.sheet_canvas.set_motion(m);
        if let Some(v) = self.view.borrow().as_ref() {
            v.set_motion(m);
        }
    }

    fn sync_controls(&self) {
        let (motor, three) = (self.subject.get() == Subject::Motor, self.three());
        self.ui.subject.set(if motor { "motor" } else { "kort" });
        self.ui.mode.set(if three { "3d" } else { "2d" });
        self.ui.side.set(if self.back.get() { "bak" } else { "foran" });
        self.ui.side_pair.set_visible(!motor);
        self.ui.rotor_pair.set_visible(motor);
        self.ui.spread_pair.set_visible(motor && three);
        self.ui.fan_chip.set_visible(motor);
        let lit = lys::shown_light().is_some();
        self.ui.glow_pair.set_visible(three && !motor);
        self.ui.glow_pair.set_sensitive(lit);
        self.ui.glow_pair.set_tooltip_text(Some(if lit { tr!("Fargen er den som vises på RGB-lys. Her endres ingenting på kortet.") } else { tr!("Åpne RGB-lys først, så brukes fargen derfra.") }));
    }

    // ------------------------------------------------------------ forklaringen

    fn render_info(self: &Rc<Self>) {
        let b = &self.ui.info;
        clear(b);
        let query = self.ui.search.text();
        if !query.trim().is_empty() {
            self.render_hits(b, &query);
        } else if self.tour.get().is_some() {
            self.render_tour(b);
        } else if let Some(net) = self.net.get() {
            self.render_net(b, net);
        } else if let Some(i) = self.selected.get() {
            self.render_comp(b, i);
        } else {
            self.render_start(b);
        }
        self.ui.info_scroll.vadjustment().set_value(0.0);
    }

    fn para(b: &gtk::Box, t: &str, classes: &[&str]) {
        let l = label(t, classes);
        l.set_wrap(true);
        l.set_xalign(0.0);
        b.append(&l);
    }

    fn heading(b: &gtk::Box, t: &str) {
        let l = label(t, &["kk-h"]);
        l.set_xalign(0.0);
        l.set_wrap(true);
        l.set_accessible_role(gtk::AccessibleRole::Heading);
        b.append(&l);
    }

    fn row(self: &Rc<Self>, comp: usize) -> gtk::Button {
        let c = &parts::all()[comp];
        let r = hbox(8, &[]);
        let id = label(&c.id, &["mono", "bold"]);
        id.set_width_chars(5);
        id.set_xalign(0.0);
        r.append(&id);
        let n = label(text::name(c), &[]);
        n.set_hexpand(true);
        n.set_xalign(0.0);
        n.set_ellipsize(gtk::pango::EllipsizeMode::End);
        r.append(&n);
        r.append(&label(c.value, &["mono", "muted", "sm"]));
        let btn = gtk::Button::new();
        btn.add_css_class("flat");
        btn.add_css_class("kk-row");
        btn.set_child(Some(&r));
        let w = Rc::downgrade(self);
        btn.connect_clicked(move |_| {
            if let Some(p) = w.upgrade() {
                p.choose(comp);
            }
        });
        btn
    }

    fn render_hits(self: &Rc<Self>, b: &gtk::Box, query: &str) {
        const SHOWN: usize = 40;
        let hits = find(query);
        if hits.is_empty() {
            Self::para(b, tr!("Ingen treff. Prøv en type, en referanse som L3, eller et nett som VCORE."), &["muted"]);
            return;
        }
        Self::para(b, &trn!(hits.len(), "{n} treff", "{n} treff", n = hits.len()), &["muted", "sm"]);
        let list = vbox(0, &["kk-list"]);
        for i in hits.iter().take(SHOWN) {
            list.append(&self.row(*i));
        }
        b.append(&list);
        if hits.len() > SHOWN {
            Self::para(b, tr!("Skriv mer for å snevre inn."), &["muted", "sm"]);
        }
    }

    fn render_start(self: &Rc<Self>, b: &gtk::Box) {
        Self::heading(b, tr!("Utforsk skjermkortet"));
        Self::para(b, tr!("Klikk en komponent på kretskortet eller i skjemaet. Den samme delen vises begge steder, med forklaring her."), &[]);
        Self::heading(b, tr!("Følg veien"));
        let list = vbox(0, &["kk-list"]);
        for (t, tour) in TOURS.iter().enumerate() {
            let btn = button(Some("play"), Some((tour.name)()), &["flat", "kk-row"]);
            btn.set_halign(gtk::Align::Fill);
            if let Some(c) = btn.child() {
                c.set_halign(gtk::Align::Start);
            }
            let w = Rc::downgrade(self);
            btn.connect_clicked(move |_| {
                if let Some(p) = w.upgrade() {
                    p.set_tour(Some((t, 0)));
                }
            });
            list.append(&btn);
        }
        b.append(&list);
        Self::heading(b, tr!("Finn en komponent"));
        for motor in [false, true] {
            if motor {
                Self::para(b, tr!("I viftemotoren"), &["muted", "sm"]);
            }
            let kinds = Wrap::new();
            for kind in Kind::ALL {
                let mut of = parts::all().iter().enumerate().filter(|(_, c)| c.kind == kind && c.motor == motor);
                let Some((first, _)) = of.next() else { continue };
                let n = 1 + of.count();
                let name = text::kind_name(kind);
                let btn = button(None, Some(&if n > 1 { format!("{name} {n}") } else { name.to_owned() }), &["sm", "kk-kind"]);
                let w = Rc::downgrade(self);
                btn.connect_clicked(move |_| {
                    if let Some(p) = w.upgrade() {
                        p.choose(first);
                    }
                });
                kinds.append(&btn);
            }
            b.append(&kinds);
        }
        Self::heading(b, tr!("Fargene"));
        let legend = Wrap::new();
        legend.set_gap(14);
        for f in [Family::Input, Family::Core, Family::Memory, Family::Aux, Family::Data, Family::Control, Family::Ground] {
            let l = label("", &["sm"]);
            l.set_markup(&dot_markup(&self.app, f, text::family_name(f)));
            legend.append(&l);
        }
        b.append(&legend);
    }

    fn net_chips(self: &Rc<Self>, b: &gtk::Box, c: &Comp) {
        if c.nets.is_empty() {
            return;
        }
        Self::heading(b, tr!("Koblet til"));
        let nets = Wrap::new();
        let shown = 14;
        for net in c.nets.iter().take(shown) {
            let l = label("", &["mono", "sm"]);
            l.set_markup(&dot_markup(&self.app, net.family(), &net.name()));
            let btn = gtk::Button::new();
            btn.set_child(Some(&l));
            btn.add_css_class("sm");
            btn.add_css_class("kk-net");
            btn.set_tooltip_text(Some(text::family_name(net.family())));
            let (w, net) = (Rc::downgrade(self), *net);
            btn.connect_clicked(move |_| {
                if let Some(p) = w.upgrade() {
                    p.select_net(Some(net), From::Panel);
                }
            });
            nets.append(&btn);
        }
        if c.nets.len() > shown {
            nets.append(&label(&trf!("+ {n} til", n = c.nets.len() - shown), &["muted", "sm"]));
        }
        b.append(&nets);
    }

    fn render_comp(self: &Rc<Self>, b: &gtk::Box, i: usize) {
        let c = &parts::all()[i];
        let head = hbox(8, &[]);
        let title = label(&c.id, &["kk-id", "mono"]);
        title.set_hexpand(true);
        title.set_xalign(0.0);
        head.append(&title);
        // Bla mellom delene av samme type.
        let same: Vec<usize> = parts::all().iter().enumerate().filter(|(_, o)| o.kind == c.kind && o.motor == c.motor).map(|(k, _)| k).collect();
        let at = same.iter().position(|k| *k == i).unwrap_or(0);
        if same.len() > 1 {
            head.append(&label(&trf!("{nr} av {antall}", nr = at + 1, antall = same.len()), &["muted", "sm"]));
            for (icon, name, to) in [("chevron-left", tr!("Forrige av samme type"), same[(at + same.len() - 1) % same.len()]), ("chevron-right", tr!("Neste av samme type"), same[(at + 1) % same.len()])] {
                let btn = button(Some(icon), None, &["flat", "sm"]);
                tip(&btn, name, None);
                btn.update_property(&[gtk::accessible::Property::Label(name)]);
                let w = Rc::downgrade(self);
                btn.connect_clicked(move |_| {
                    if let Some(p) = w.upgrade() {
                        p.select(Some(to), From::Panel);
                    }
                });
                head.append(&btn);
            }
        }
        head.append(&self.close_button());
        b.append(&head);
        Self::para(b, text::name(c), &["bold"]);
        if matches!(c.kind, Kind::Memory | Kind::Coil | Kind::PowerStage | Kind::PolyCap | Kind::Mlcc | Kind::Resistor | Kind::Shunt | Kind::Fuse | Kind::Crystal | Kind::Regulator) {
            Self::para(b, &trf!("Typisk verdi: {verdi}", verdi = c.value), &["muted", "sm"]);
        }
        Self::para(b, &text::purpose(c), &[]);
        Self::heading(b, tr!("Slik kjenner du den igjen"));
        Self::para(b, text::looks(c), &[]);
        if c.back {
            Self::para(b, tr!("Sitter på baksiden av kortet."), &["muted", "sm"]);
        }
        self.net_chips(b, c);
        if let Some((s, false)) = sheet::symbol_of(i) {
            Self::para(b, &trf!("Skjemaet tegner {id} for alle delene med samme oppgave.", id = parts::all()[sheet::sheet().symbols[s].comp].id), &["muted", "sm"]);
        }
    }

    fn close_button(self: &Rc<Self>) -> gtk::Button {
        let btn = button(Some("x"), None, &["flat", "sm"]);
        tip(&btn, tr!("Lukk"), Some("Esc"));
        btn.update_property(&[gtk::accessible::Property::Label(tr!("Lukk"))]);
        let w = Rc::downgrade(self);
        btn.connect_clicked(move |_| {
            if let Some(p) = w.upgrade() {
                p.clear_choice();
            }
        });
        btn
    }

    fn clear_choice(self: &Rc<Self>) {
        self.selected.set(None);
        self.net.set(None);
        self.tour.set(None);
        self.apply(From::Board);
        self.overview();
    }

    fn render_net(self: &Rc<Self>, b: &gtk::Box, net: Net) {
        let head = hbox(8, &[]);
        let title = label("", &["kk-id", "mono"]);
        title.set_markup(&dot_markup(&self.app, net.family(), &net.name()));
        title.set_hexpand(true);
        title.set_xalign(0.0);
        head.append(&title);
        head.append(&self.close_button());
        b.append(&head);
        Self::para(b, text::family_name(net.family()), &["bold"]);
        let on: Vec<usize> = parts::on_net(net).collect();
        Self::para(b, &trn!(on.len(), "{n} del er koblet til dette nettet.", "{n} deler er koblet til dette nettet.", n = on.len()), &[]);
        if net == Net::Gnd {
            Self::para(b, tr!("Jord er den felles returveien. Nesten alle delene er koblet til den gjennom hele kobberlag i kortet."), &[]);
        }
        let list = vbox(0, &["kk-list"]);
        for i in on.iter().take(40) {
            list.append(&self.row(*i));
        }
        b.append(&list);
        if on.len() > 40 {
            Self::para(b, &trf!("+ {n} til", n = on.len() - 40), &["muted", "sm"]);
        }
    }

    fn render_tour(self: &Rc<Self>, b: &gtk::Box) {
        let Some((t, n)) = self.tour.get() else { return };
        let tour = &TOURS[t];
        let head = hbox(8, &[]);
        let title = label((tour.name)(), &["kk-h"]);
        title.set_hexpand(true);
        title.set_xalign(0.0);
        title.set_wrap(true);
        head.append(&title);
        head.append(&self.close_button());
        b.append(&head);
        let nav = hbox(6, &[]);
        let back = button(Some("chevron-left"), Some(tr!("Forrige")), &["sm"]);
        back.set_sensitive(n > 0);
        let next = button(Some("chevron-right"), Some(tr!("Neste")), &["sm", "suggested"]);
        next.set_sensitive(n + 1 < tour.steps.len());
        for (btn, by) in [(&back, -1), (&next, 1)] {
            let w = Rc::downgrade(self);
            btn.connect_clicked(move |_| {
                if let Some(p) = w.upgrade() {
                    p.step_tour(by);
                }
            });
            nav.append(btn);
        }
        let count = label(&trf!("Steg {nr} av {antall}", nr = n + 1, antall = tour.steps.len()), &["muted", "sm"]);
        count.set_hexpand(true);
        count.set_halign(gtk::Align::End);
        nav.append(&count);
        b.append(&nav);
        let list = vbox(0, &["kk-list", "kk-steps"]);
        for (k, s) in tour.steps.iter().enumerate() {
            let Some(c) = parts::get(s.id) else { continue };
            let r = vbox(2, &[]);
            let line = hbox(8, &[]);
            let nr = label(&(k + 1).to_string(), &["mono", "muted", "sm"]);
            nr.set_width_chars(2);
            line.append(&nr);
            line.append(&label(&c.id, &["mono", "bold"]));
            line.append(&label(text::name(c), &[]));
            r.append(&line);
            if k == n {
                let l = label((s.text)(), &[]);
                l.set_wrap(true);
                l.set_xalign(0.0);
                r.append(&l);
            }
            let btn = gtk::Button::new();
            btn.set_child(Some(&r));
            btn.add_css_class("flat");
            btn.add_css_class("kk-row");
            class(&btn, "on", k == n);
            class(&btn, "later", k > n);
            let w = Rc::downgrade(self);
            btn.connect_clicked(move |_| {
                if let Some(p) = w.upgrade() {
                    p.set_tour(Some((t, k)));
                }
            });
            list.append(&btn);
        }
        b.append(&list);
        if let Some(c) = parts::get(tour.steps[n].id) {
            Self::heading(b, tr!("Slik kjenner du den igjen"));
            Self::para(b, text::looks(c), &[]);
            self.net_chips(b, c);
        }
    }

    // ------------------------------------------------------------ livsløp

    fn show(self: &Rc<Self>) {
        self.visible.set(true);
        self.sync_motion();
        self.sync_colors();
        self.ui.mask.set(self.mask().id());
        self.sync_look();
        self.ensure_mode();
        if let Some(v) = self.view.borrow().as_ref() {
            v.set_mask(self.mask());
        }
        self.sync_glow();
        self.sync_fans();
        self.kick();
    }

    fn hide(self: &Rc<Self>) {
        self.visible.set(false);
        self.sync_awake();
    }

    fn key(self: &Rc<Self>, k: &Key) -> bool {
        if k.ctrl || k.alt {
            return false;
        }
        if k.typing {
            return false;
        }
        match k.key {
            gdk::Key::Escape if self.selected.get().is_some() || self.net.get().is_some() || self.tour.get().is_some() => self.clear_choice(),
            gdk::Key::Page_Down if self.tour.get().is_some() => self.step_tour(1),
            gdk::Key::Page_Up if self.tour.get().is_some() => self.step_tour(-1),
            key => {
                let Some(v) = self.view.borrow().clone().filter(|v| v.area.has_focus()) else { return false };
                let step = if k.shift { 15.0 } else { 5.0 };
                match key {
                    gdk::Key::Left => v.rotate_by(-step, 0.0),
                    gdk::Key::Right => v.rotate_by(step, 0.0),
                    gdk::Key::Up => v.rotate_by(0.0, step),
                    gdk::Key::Down => v.rotate_by(0.0, -step),
                    gdk::Key::plus | gdk::Key::equal | gdk::Key::KP_Add => v.zoom_by(1.2),
                    gdk::Key::minus | gdk::Key::KP_Subtract => v.zoom_by(1.0 / 1.2),
                    gdk::Key::_0 | gdk::Key::KP_0 => self.home(),
                    _ => return false,
                }
            }
        }
        self.kick();
        true
    }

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

    fn step(self: &Rc<Self>, now: i64) -> bool {
        if !self.active() {
            return false;
        }
        crate::maal::count("lokke-kretskort");
        let last = self.last_us.replace(now);
        let dt = if last > 0 { ((now - last) as f64 / 1e6).min(0.5) } else { 1.0 / 60.0 };
        let full = self.motion() == Level::Full;
        let Some(v) = self.view.borrow().clone() else {
            return self.ui.flat.advance(dt as f32, full);
        };
        let mut busy = !v.ready();
        if self.ui.glow.is_active() && self.subject.get() == Subject::Card {
            let mut e = self.engine.borrow_mut();
            busy |= e.tick(dt, full && !v.slow());
            if std::mem::take(&mut e.changed) {
                v.set_lights(&e);
            }
        }
        busy | v.advance()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soket_finner_referanse_type_og_nett() {
        let ids = |q: &str| find(q).into_iter().map(|i| parts::all()[i].id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids("q4")[0], "Q4");
        assert_eq!(ids("L1")[0], "L1");
        assert!(ids("vcore").contains(&"L1"));
        assert!(ids("27 MHz").contains(&"Y1"));
        assert!(ids("  ").is_empty() && ids("finnesikke").is_empty());
    }
}
