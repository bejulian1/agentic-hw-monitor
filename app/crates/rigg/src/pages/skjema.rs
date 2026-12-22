//! Skjema: hele PC-en som et teknisk blokkskjema, i sanntid eller spolt
//! tilbake i historikken (inntil 48 timer).
//!
//! - **Lagene:** Alt, Strømvei, Databusser og Termisk. Skjemaet kan dras og
//!   zoomes, og hver blokk og buss kan velges.
//! - **Detaljene:** et panel til høyre med de målte verdiene for det som er
//!   valgt, en forklaring og en knapp til fagsiden.
//! - **Tidslinja:** med Historikk viser hele skjemaet verdiene fra det valgte
//!   tidspunktet, og toppene i vinduet kan hoppes rett til.
//!
//! Alt innhold kommer fra `schematic/`; her kobles det til prøvene,
//! `get_system`, `get_network` og `get_history`. Siden leser bare.

use super::{Key, Page};
use crate::schematic::canvas::{Canvas, Scene};
use crate::schematic::model::{Machine, Moment};
use crate::schematic::replay::{self, Track};
use crate::schematic::text::{self, Ctx, Details};
use crate::schematic::timeline::{Timeline, stamp};
use crate::schematic::topology::{BusKind, Hit, LAYERS, Layer, build as layout};
use crate::state::{App, Conn};
use crate::widgets::chart::Cols;
use crate::widgets::rows::KvList;
use crate::widgets::{Seg, button, class, hbox, label, set_text, tip, vbox};
use gtk::prelude::*;
use rigg_core::fmt as F;
use rigg_core::net::NetInfo;
use rigg_core::{tr, trf};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Bredden på detaljpanelet (px).
const DETAILS_W: i32 = 300;
/// Hvor ofte historikken hentes på nytt mens den vises (s).
const HISTORY_POLL_S: u32 = 60;
/// Hvor ofte nettverket (aktiv tilkobling) hentes mens siden vises (s).
const NET_POLL_S: i64 = 30;
const DEFAULT_WINDOW: i64 = 86_400;

struct DetailPanel {
    root: gtk::Box,
    title: gtk::Label,
    sub: gtk::Label,
    slot: gtk::Box,
    text: gtk::Label,
    open: gtk::Button,
    close: gtk::Button,
    /// Navnene i lista som er bygd, og verdi-etikettene.
    keys: RefCell<Vec<String>>,
    values: RefCell<Vec<gtk::Label>>,
    page: Cell<Option<&'static str>>,
}

struct State {
    app: Rc<App>,
    visible: Cell<bool>,
    hidden: Cell<bool>,
    layer: Cell<Layer>,
    window: Cell<i64>,
    system: RefCell<Value>,
    system_loading: Cell<bool>,
    net: RefCell<Option<NetInfo>>,
    net_at: Cell<i64>,
    machine: RefCell<Machine>,
    canvas: Canvas,
    timeline: Rc<Timeline>,
    badge: gtk::Box,
    badge_text: gtk::Label,
    zoom: gtk::Label,
    detail: DetailPanel,
    /// Teller forespørslene, så et gammelt svar ikke vinner.
    seq: Cell<u64>,
    /// Sensorene som tidslinjen og forespørslene underveis gjelder.
    history_keys: RefCell<replay::Keys>,
    poll: RefCell<Option<gtk::glib::SourceId>>,
}

pub struct Skjema {
    root: gtk::Box,
    st: Rc<State>,
}

impl State {
    fn live(&self) -> bool {
        self.visible.get() && !self.hidden.get()
    }

    // ------------------------------------------------------------ Data

    /// `force`: les alt på nytt (F5). Det som vises, står til svaret kommer.
    fn load_machine(self: &Rc<Self>, force: bool) {
        if !self.app.client.is_connected() {
            return;
        }
        if !self.app.watt.borrow().facts_done {
            crate::watt::load_facts(&self.app);
        }
        // Diskene kan mangle i det første svaret etter oppstart.
        let done = self.system.borrow()["disks"]["disks"].is_array();
        if (force || !done) && !self.system_loading.replace(true) {
            let w = Rc::downgrade(self);
            self.app.client.request("get_system", json!({}), move |res| {
                let Some(s) = w.upgrade() else { return };
                s.system_loading.set(false);
                if let Ok(v) = res {
                    *s.system.borrow_mut() = v;
                    s.refresh();
                    // Diskene avgjør hvilke nøkler historikken må hente.
                    if s.live() {
                        s.load_history();
                    }
                }
            });
        }
        let now = rigg_core::now_ms();
        if force || now - self.net_at.get() >= NET_POLL_S * 1000 {
            self.net_at.set(now);
            let w = Rc::downgrade(self);
            self.app.client.request("get_network", json!({}), move |res| {
                let Some(s) = w.upgrade() else { return };
                if let Ok(v) = res
                    && let Ok(n) = serde_json::from_value::<NetInfo>(v)
                {
                    *s.net.borrow_mut() = Some(n);
                    s.refresh();
                }
            });
        }
    }

    fn load_history(self: &Rc<Self>) {
        if !self.timeline.replaying() {
            return;
        }
        let seq = self.seq.get() + 1;
        self.seq.set(seq);
        let keys = replay::keys(&self.app);
        if self.history_keys.borrow().gpu != keys.gpu {
            // Behold aldri toppene fra forrige kort ved frakobling eller feil.
            self.timeline.set_track(None, None);
        }
        if !self.app.client.is_connected() {
            *self.history_keys.borrow_mut() = keys;
            self.timeline.set_note(tr!("Ikke koblet til tjenesten. Historikken hentes når den svarer."));
            return;
        }
        if self.timeline.track().is_none() {
            self.timeline.set_note(tr!("Henter historikken …"));
        }
        self.rebuild_machine();
        let requests = replay::requests(self.window.get(), &keys, &self.machine.borrow());
        let gpu = keys.gpu.clone();
        *self.history_keys.borrow_mut() = keys;
        let n = requests.len();
        let parts: Rc<RefCell<Vec<Result<Value, String>>>> = Rc::default();
        for q in requests {
            let (w, parts, gpu) = (Rc::downgrade(self), parts.clone(), gpu.clone());
            self.app.client.request("get_history", q, move |res| {
                let Some(s) = w.upgrade() else { return };
                if s.seq.get() != seq || !s.live() || !s.timeline.replaying() {
                    return;
                }
                parts.borrow_mut().push(res.map_err(|e| e.message));
                if parts.borrow().len() == n {
                    s.adopt_history(parts.take(), gpu.as_deref());
                }
            });
        }
    }

    fn adopt_history(&self, parts: Vec<Result<Value, String>>, gpu: Option<&str>) {
        // Flytt de store JSON-svarene direkte inn i flettingen.
        let mut error = None;
        let mut ok = Vec::with_capacity(parts.len());
        for part in parts {
            match part {
                Ok(data) => ok.push(data),
                Err(e) if error.is_none() => error = Some(e),
                Err(_) => {}
            }
        }
        let track = Track::merge(&ok).filter(|t| !t.is_empty());
        drop(ok);
        let note = match (&track, &error) {
            (None, Some(e)) => trf!("Kunne ikke hente historikken: {grunn}", grunn = e),
            (None, None) => tr!("Ingen lagret historikk i dette vinduet ennå.").to_string(),
            (Some(_), Some(_)) => tr!("Noen sensorer mangler i historikken nå. De vises som «–».").to_string(),
            _ => String::new(),
        };
        self.timeline.set_note(&note);
        // En mislykket oppfriskning tar ikke bort det som alt er hentet.
        if track.is_some() || error.is_none() {
            self.timeline.set_track(track, gpu);
        }
        self.refresh();
    }

    fn rebuild_machine(&self) {
        let app = &self.app;
        let info = app.gpu_info().filter(|g| !g.id.is_empty());
        let name = info.as_ref().map(|g| (g.id.as_str(), g.name.as_str()));
        let t = app.telemetry();
        let m = Machine::build(&self.system.borrow(), self.net.borrow().as_ref(), t.as_deref(), app.statics().as_ref(), name);
        *self.machine.borrow_mut() = m;
    }

    /// Verdiene som skal vises: siste prøve, eller bøtta i historikken.
    fn moment(&self) -> Option<Moment> {
        let app = &self.app;
        let m = self.machine.borrow();
        let t = app.telemetry();
        let settings = app.settings().power.clone();
        let facts = t.as_ref().map(|t| app.watt.borrow().facts(t)).unwrap_or_default();
        if self.timeline.replaying() {
            return self.timeline.track()?.moment(self.timeline.cursor(), &replay::keys(app), &m, &facts, &settings);
        }
        if !app.client.is_connected() {
            return None;
        }
        Some(Moment::live(&*t?, app.gpu_sample().as_ref(), &m, &facts, &settings))
    }

    // ------------------------------------------------------------ Visning

    fn refresh(&self) {
        if !self.live() {
            return;
        }
        self.rebuild_machine();
        self.refresh_scene();
    }

    /// Under avspilling endres målingene, mens maskinbeskrivelsen ligger fast.
    fn refresh_scene(&self) {
        let now = self.moment();
        let replaying = self.timeline.replaying();
        let settings = self.app.settings().power.clone();
        let layer = self.layer.get();
        {
            let m = self.machine.borrow();
            let c = Ctx { m: &m, now: now.as_ref(), replay: replaying, settings: &settings };
            let diagram = layout(&m, layer);
            let blocks = || diagram.blocks.iter().map(|b| b.id);
            let buses = || diagram.buses.iter().map(|b| b.id);
            let thermal = matches!(layer, Layer::Thermal | Layer::All);
            let kinds: &[BusKind] = match layer {
                Layer::All => &[BusKind::Power, BusKind::Memory, BusKind::Pcie, BusKind::Io],
                Layer::Power => &[BusKind::Power],
                Layer::Data => &[BusKind::Memory, BusKind::Pcie, BusKind::Io],
                Layer::Thermal => &[BusKind::AirIn, BusKind::AirOut],
            };
            let scene = Scene {
                layer: Some(layer),
                texts: blocks().map(|b| (b, text::block(b, layer, &c))).collect(),
                labels: buses().map(|b| (b, text::bus_label(b, &c))).collect(),
                activity: buses().filter_map(|b| Some((b, text::activity(b, &c)?))).collect(),
                temps: if thermal { blocks().filter_map(|b| Some((b, text::temperature(b, &m, now.as_ref())?))).collect() } else { Default::default() },
                hot: if thermal { blocks().filter(|b| text::over_limit(*b, &m, now.as_ref())).collect() } else { vec![] },
                legend: kinds.iter().map(|k| (*k, text::kind_name(*k).to_string())).collect(),
                notes: match layer {
                    Layer::Thermal => tr!("Grått: ingen temperatursensor").into(),
                    Layer::Data => tr!("Tykkere linje: mer trafikk").into(),
                    _ => tr!("≈ estimat · tykkere linje: mer strøm eller trafikk").into(),
                },
                diagram,
            };
            if self.canvas.set_scene(scene) {
                self.detail.root.set_visible(false);
                self.canvas.set_inset(0.0);
            }
            let spoken = [text::layer_name(layer).to_string(), text::spoken(&c)].join(". ");
            self.canvas.update_property(&[gtk::accessible::Property::Description(&spoken)]);
            if let Some(h) = self.canvas.selected() {
                self.show_details(&text::details(h, &c));
            }
        }
        self.sync_badge(now.is_some());
    }

    fn sync_badge(&self, data: bool) {
        let replaying = self.timeline.replaying();
        let text = if replaying {
            let at = self.timeline.track().map(|t| stamp(self.timeline.cursor(), t.to));
            match (at, data) {
                (Some(at), true) => trf!("Historikk · {tidspunkt}", tidspunkt = at),
                (Some(at), false) => trf!("Historikk · {tidspunkt} · ingen data", tidspunkt = at),
                (None, _) => tr!("Historikk").into(),
            }
        } else if data {
            tr!("Sanntid").into()
        } else {
            tr!("Ingen data").into()
        };
        set_text(&self.badge_text, &text);
        class(&self.badge, "sk-replay", replaying);
        class(&self.badge, "ok", !replaying && data);
        class(&self.badge, "quiet", !replaying && !data);
        class(&self.canvas, "sk-replay", replaying);
    }

    fn select(&self, h: Option<Hit>) {
        self.detail.root.set_visible(h.is_some());
        self.canvas.set_inset(if h.is_some() { DETAILS_W as f32 } else { 0.0 });
        self.canvas.reveal_selected();
        self.refresh();
    }

    fn show_details(&self, d: &Details) {
        let p = &self.detail;
        set_text(&p.title, &d.title);
        set_text(&p.sub, &d.sub);
        p.sub.set_visible(!d.sub.is_empty());
        let keys: Vec<String> = d.rows.iter().map(|r| r.0.clone()).collect();
        if *p.keys.borrow() != keys {
            crate::widgets::clear(&p.slot);
            let list = KvList::new();
            let values = d.rows.iter().map(|(k, v)| list.add(k, v)).collect();
            if !d.rows.is_empty() {
                p.slot.append(&list.grid);
            }
            *p.values.borrow_mut() = values;
            *p.keys.borrow_mut() = keys;
        }
        for (l, (_, v)) in p.values.borrow().iter().zip(&d.rows) {
            set_text(l, v);
            class(l, "na", v == F::DASH);
        }
        set_text(&p.text, &d.text);
        p.page.set(d.page.map(|x| x.0));
        p.open.set_visible(d.page.is_some());
        if let Some((_, title)) = d.page {
            let t = trf!("Åpne {side}", side = title);
            if p.open.label().as_deref() != Some(t.as_str()) {
                p.open.set_label(&t);
            }
        }
    }

    // ------------------------------------------------------------ Av og på

    fn resume(self: &Rc<Self>) {
        self.load_machine(false);
        self.load_history();
        self.refresh();
        if self.poll.borrow().is_none() {
            let w = Rc::downgrade(self);
            *self.poll.borrow_mut() = Some(gtk::glib::timeout_add_seconds_local(HISTORY_POLL_S, move || {
                let Some(s) = w.upgrade() else { return gtk::glib::ControlFlow::Break };
                s.load_machine(false);
                // Et vindu som spilles av, byttes ikke ut underveis.
                if !s.timeline.playing() {
                    s.load_history();
                }
                gtk::glib::ControlFlow::Continue
            }));
        }
    }

    fn pause(&self) {
        self.timeline.stop();
        if let Some(t) = self.poll.borrow_mut().take() {
            t.remove();
        }
    }
}

impl Page for Skjema {
    fn widget(&self) -> gtk::Widget {
        self.root.clone().upcast()
    }
    fn scrolls(&self) -> bool {
        false
    }
    fn show(&self, _q: Option<&str>) {
        self.st.visible.set(true);
        self.st.hidden.set(false);
        self.st.resume();
    }
    fn hide(&self) {
        self.st.visible.set(false);
        self.st.pause();
    }
    fn window_hidden(&self, hidden: bool) {
        self.st.hidden.set(hidden);
        if hidden {
            self.st.pause();
        } else if self.st.visible.get() {
            self.st.resume();
        }
    }
    fn on_key(&self, k: &Key) -> bool {
        use gtk::gdk::Key as K;
        if k.typing || k.ctrl || k.alt {
            return false;
        }
        let st = &self.st;
        let on_canvas = st.canvas.has_focus();
        match k.key {
            K::_0 | K::KP_0 => st.canvas.reset_view(),
            K::plus | K::KP_Add => st.canvas.zoom_by(1.25),
            K::minus | K::KP_Subtract => st.canvas.zoom_by(0.8),
            K::Escape if st.canvas.selected().is_some() => st.canvas.select(None),
            K::Left if on_canvas => st.canvas.step(-1.0, 0.0),
            K::Right if on_canvas => st.canvas.step(1.0, 0.0),
            K::Up if on_canvas => st.canvas.step(0.0, -1.0),
            K::Down if on_canvas => st.canvas.step(0.0, 1.0),
            K::space if (on_canvas || st.timeline.has_focus()) && st.timeline.replaying() => st.timeline.toggle(),
            K::F5 => {
                st.load_machine(true);
                st.load_history();
            }
            _ => return false,
        }
        true
    }
}

fn detail_panel() -> DetailPanel {
    let root = vbox(0, &["sk-detail"]);
    root.set_halign(gtk::Align::End);
    root.set_valign(gtk::Align::Fill);
    root.set_size_request(DETAILS_W, -1);
    let head = hbox(8, &["sk-detail-head"]);
    let names = vbox(0, &[]);
    names.set_hexpand(true);
    names.set_valign(gtk::Align::Center);
    let title = label("", &["sk-detail-title"]);
    title.set_wrap(true);
    title.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    title.set_accessible_role(gtk::AccessibleRole::Heading);
    let sub = label("", &["muted", "sk-detail-sub"]);
    sub.set_wrap(true);
    sub.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    names.append(&title);
    names.append(&sub);
    head.append(&names);
    let close = button(Some("x"), None, &["flat", "sm", "sk-close"]);
    close.set_valign(gtk::Align::Start);
    tip(&close, tr!("Lukk detaljene"), Some("Esc"));
    close.update_property(&[gtk::accessible::Property::Label(tr!("Lukk detaljene"))]);
    head.append(&close);
    root.append(&head);
    let body = vbox(10, &["sk-detail-body"]);
    let slot = vbox(0, &[]);
    body.append(&slot);
    let text = label("", &["muted", "sk-detail-text"]);
    text.set_wrap(true);
    text.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    body.append(&text);
    let open = gtk::Button::new();
    open.set_halign(gtk::Align::Start);
    body.append(&open);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    scroll.set_vexpand(true);
    scroll.set_child(Some(&body));
    root.append(&scroll);
    root.set_visible(false);
    DetailPanel { root, title, sub, slot, text, open, close, keys: Default::default(), values: Default::default(), page: Cell::new(None) }
}

pub fn build(app: &Rc<App>) -> Box<dyn Page> {
    let root = vbox(8, &["page", "sk-page"]);

    // ---- Verktøylinja ----
    let bar = Cols::new(&[1.0, 1.0], 8, 0);
    bar.set_fit_natural(1);
    bar.set_row_gap(6);
    let names: Vec<(&str, &str)> = LAYERS.iter().map(|(l, id)| (*id, text::layer_name(*l))).collect();
    let layers = Seg::new(&names, "alt", tr!("Lag i skjemaet"));
    bar.append(&layers.root);
    let right = hbox(6, &[]);
    right.set_halign(gtk::Align::End);
    right.set_valign(gtk::Align::Center);
    let badge = hbox(5, &["tag", "sk-badge"]);
    badge.set_valign(gtk::Align::Center);
    let badge_text = label("", &["num"]);
    badge.append(&badge_text);
    right.append(&badge);
    let icon_button = |icon: &str, name: &str, key: &str| {
        let b = button(Some(icon), None, &["flat", "sm"]);
        tip(&b, name, Some(key));
        b.update_property(&[gtk::accessible::Property::Label(name)]);
        right.append(&b);
        b
    };
    let minus = icon_button("minus", tr!("Zoom ut"), "−");
    let zoom = label("", &["num", "muted", "sk-zoom"]);
    zoom.set_xalign(0.5);
    right.append(&zoom);
    let plus = icon_button("plus", tr!("Zoom inn"), "+");
    let reset = icon_button("rotate-ccw", tr!("Vis hele skjemaet"), "0");
    // Rekkefølgen er −, prosent, +, tilbakestill.
    right.reorder_child_after(&zoom, Some(&minus));
    bar.append(&right);
    root.append(&bar);

    // ---- Skjemaet med detaljpanelet over til høyre ----
    let canvas = Canvas::new(app);
    canvas.update_property(&[gtk::accessible::Property::Label(tr!("Blokkskjema over PC-en"))]);
    let detail = detail_panel();
    let stage = gtk::Overlay::new();
    stage.add_css_class("sk-stage");
    stage.set_vexpand(true);
    stage.set_overflow(gtk::Overflow::Hidden);
    stage.set_child(Some(&canvas));
    stage.add_overlay(&detail.root);
    root.append(&stage);

    let timeline = Timeline::new(app, DEFAULT_WINDOW);
    root.append(&timeline.root);

    let st = Rc::new(State {
        app: app.clone(),
        visible: Cell::new(false),
        hidden: Cell::new(false),
        layer: Cell::new(Layer::All),
        window: Cell::new(DEFAULT_WINDOW),
        system: RefCell::new(Value::Null),
        system_loading: Cell::new(false),
        net: RefCell::new(None),
        net_at: Cell::new(0),
        machine: RefCell::new(Machine::default()),
        canvas,
        timeline,
        badge,
        badge_text,
        zoom,
        detail,
        seq: Cell::new(0),
        history_keys: RefCell::default(),
        poll: RefCell::new(None),
    });

    let on = |f: fn(&Rc<State>)| {
        let w = Rc::downgrade(&st);
        move || {
            if let Some(s) = w.upgrade() {
                f(&s);
            }
        }
    };
    let f = on(|s| s.canvas.zoom_by(0.8));
    minus.connect_clicked(move |_| f());
    let f = on(|s| s.canvas.zoom_by(1.25));
    plus.connect_clicked(move |_| f());
    let f = on(|s| s.canvas.reset_view());
    reset.connect_clicked(move |_| f());
    let f = on(|s| s.canvas.select(None));
    st.detail.close.connect_clicked(move |_| f());
    let f = on(|s| {
        if let Some(p) = s.detail.page.get() {
            s.app.go(p);
        }
    });
    st.detail.open.connect_clicked(move |_| f());
    st.canvas.connect_view(on(|s| set_text(&s.zoom, &F::pct(Some(s.canvas.zoom_percent()), 0))));
    let w = Rc::downgrade(&st);
    st.canvas.connect_select(move |h| {
        if let Some(s) = w.upgrade() {
            s.select(h);
        }
    });
    let w = Rc::downgrade(&st);
    layers.connect(move |v| {
        if let Some(s) = w.upgrade() {
            s.layer.set(Layer::from_id(v));
            s.refresh();
        }
    });

    // ---- Tidslinja ----
    let w = Rc::downgrade(&st);
    *st.timeline.events.mode.borrow_mut() = Some(Box::new(move |_| {
        if let Some(s) = w.upgrade() {
            s.load_history();
            s.refresh();
        }
    }));
    let w = Rc::downgrade(&st);
    *st.timeline.events.window.borrow_mut() = Some(Box::new(move |sec| {
        if let Some(s) = w.upgrade() {
            s.window.set(sec);
            s.timeline.set_track(None, None);
            s.refresh();
            s.load_history();
        }
    }));
    let w = Rc::downgrade(&st);
    *st.timeline.events.cursor.borrow_mut() = Some(Box::new(move |previous| {
        if let Some(s) = w.upgrade()
            && s.live()
            && let Some(track) = s.timeline.track()
        {
            let i = track.index_at(s.timeline.cursor());
            if i == track.index_at(previous) {
                s.sync_badge(i.is_some());
            } else {
                s.refresh_scene();
            }
        }
    }));

    // ---- Appen ----
    let w = Rc::downgrade(&st);
    app.on_telemetry.connect(move |_| {
        if let Some(s) = w.upgrade()
            && s.live()
        {
            if s.timeline.replaying() {
                // Første prøve kan velge kort før enhetslista er klar.
                if s.history_keys.borrow().gpu == s.app.gpu_id() {
                    return;
                }
                s.load_history();
            } else {
                s.load_machine(false);
            }
            s.refresh();
        }
    });
    let w = Rc::downgrade(&st);
    app.on_devices.connect(move |_| {
        if let Some(s) = w.upgrade()
            && s.live()
        {
            // Flere oppdateringer av faste kortdata kan komme under samme henting.
            if s.timeline.replaying() && *s.history_keys.borrow() != replay::keys(&s.app) {
                s.load_history();
            }
            s.refresh();
        }
    });
    let w = Rc::downgrade(&st);
    app.on_settings.connect(move |_| {
        if let Some(s) = w.upgrade() {
            s.refresh();
        }
    });
    let w = Rc::downgrade(&st);
    app.on_theme.connect(move |_| {
        if let Some(s) = w.upgrade() {
            s.canvas.retheme(&s.app);
            s.timeline.retheme(&s.app);
        }
    });
    let w = Rc::downgrade(&st);
    app.on_conn.connect(move |c| {
        if let Some(s) = w.upgrade()
            && s.live()
        {
            if *c == Conn::Connected {
                s.load_machine(true);
                s.load_history();
            }
            s.refresh();
        }
    });
    Box::new(Skjema { root, st })
}
