//! Private skjermbilder av Skjema (`RIGG_PLAN=skjema-ui`): simulert kort og
//! disker, og syntetisk historikk i 48 timer (`riggd --syntetisk-historikk`).
//! De fire lagene i lyst og mørkt, detaljpanelet for en blokk og en buss,
//! historikken ved den varmeste GPU-en og i hullet, og breddene 640–1920 px.
use super::{Step, find_class, name};
use crate::state::App;
use gtk::prelude::*;
use crate::schematic::{text::layer_name, topology::Layer, timeline::{history_label, live_label}};
use serde_json::json;
use std::rc::Rc;

/// Trykker på knappen med teksten (lagene, Historikk og vinduene).
pub(super) fn press(app: &Rc<App>, text: &str) {
    fn find(w: &gtk::Widget, text: &str) -> Option<gtk::Button> {
        if let Some(b) = w.downcast_ref::<gtk::Button>()
            && b.is_mapped()
            && b.label().as_deref() == Some(text)
        {
            return Some(b.clone());
        }
        let mut c = w.first_child();
        while let Some(x) = c {
            if let Some(b) = find(&x, text) {
                return Some(b);
            }
            c = x.next_sibling();
        }
        None
    }
    let page = page(app);
    match page.and_then(|p| find(&p, text)) {
        Some(b) => match b.downcast::<gtk::ToggleButton>() {
            Ok(t) => t.set_active(true),
            Err(b) => b.emit_clicked(),
        },
        None => eprintln!("RIGG_SKJERMBILDER fant ikke knappen «{text}»"),
    }
}

fn page(app: &Rc<App>) -> Option<gtk::Widget> {
    find_class(app.window()?.upcast_ref(), "sk-page")
}

pub(super) fn canvas(app: &Rc<App>) -> Option<crate::schematic::canvas::Canvas> {
    find_class(&page(app)?, "sk-stage")?.first_child().and_downcast()
}

pub(super) fn select(app: &Rc<App>, h: crate::schematic::topology::Hit) {
    match canvas(app) {
        Some(c) => c.select(Some(h)),
        None => eprintln!("RIGG_SKJERMBILDER fant ikke skjemaet"),
    }
}

/// Hopper til toppen med et nummer (knappene under tidslinja).
pub(super) fn peak(app: &Rc<App>, index: usize) {
    fn all(w: &gtk::Widget, out: &mut Vec<gtk::Button>) {
        if w.has_css_class("sk-peak")
            && let Some(b) = w.downcast_ref::<gtk::Button>()
        {
            out.push(b.clone());
        }
        let mut c = w.first_child();
        while let Some(x) = c {
            all(&x, out);
            c = x.next_sibling();
        }
    }
    let mut v = Vec::new();
    if let Some(p) = page(app) {
        all(&p, &mut v);
    }
    match v.get(index) {
        Some(b) => b.emit_clicked(),
        None => eprintln!("RIGG_SKJERMBILDER fant ikke toppen {index}"),
    }
}

pub fn plan() -> Vec<Step> {
    use crate::schematic::topology::{BlockId, BusId, Hit};
    use Step::*;
    let size = |v: &mut Vec<Step>, w, h| v.extend([Size(w, h), Wait(900), Size(w, h), Wait(900)]);
    let mut v = vec![Set(super::base())];
    size(&mut v, 1440, 900);
    v.extend([Go("skjema"), Wait(6000)]);
    type Press = fn(&Rc<App>);
    let layers: [(Press, &str); 4] = [
        (|a| press(a, layer_name(Layer::All)), "alt"),
        (|a| press(a, layer_name(Layer::Power)), "strom"),
        (|a| press(a, layer_name(Layer::Data)), "data"),
        (|a| press(a, layer_name(Layer::Thermal)), "termisk"),
    ];
    for (theme, tag) in [("light", "lys"), ("dark", "mork")] {
        v.extend([Set(json!({"theme": theme})), Wait(700)]);
        for (press, layer) in layers {
            v.extend([Eval(press), Wait(700), Shot(name(format!("skjema-{layer}-{tag}")))]);
        }
        v.extend([Eval(|a| press(a, layer_name(Layer::All))), Eval(|a| select(a, Hit::Block(BlockId::Gpu))), Wait(700), Shot(name(format!("skjema-detalj-gpu-{tag}")))]);
        v.extend([Eval(|a| select(a, Hit::Bus(BusId::Pcie))), Wait(700), Shot(name(format!("skjema-detalj-pcie-{tag}")))]);
        // PCIe-bussen finnes ikke i det termiske laget: panelet lukkes av seg selv.
        v.extend([Eval(|a| press(a, layer_name(Layer::Thermal))), Wait(500), Eval(|a| assert_eq!(canvas(a).expect("skjemaet").selected(), None)), Eval(|a| press(a, layer_name(Layer::All)))]);
        v.extend([Eval(|a| press(a, history_label())), Wait(2500)]);
        v.extend([Eval(|a| peak(a, 1)), Wait(700), Shot(name(format!("skjema-historikk-alt-{tag}")))]);
        v.extend([Eval(|a| press(a, layer_name(Layer::Thermal))), Eval(|a| select(a, Hit::Block(BlockId::Cpu))), Wait(700), Shot(name(format!("skjema-historikk-termisk-{tag}")))]);
        v.extend([Eval(|a| canvas(a).expect("skjemaet").select(None)), Eval(|a| press(a, live_label())), Eval(|a| press(a, layer_name(Layer::All))), Wait(500)]);
    }
    for (w, h) in [(1920, 1080), (1024, 700), (640, 760)] {
        size(&mut v, w, h);
        v.push(Shot(name(format!("skjema-{w}-alt-mork"))));
        v.extend([Eval(|a| press(a, history_label())), Wait(1500), Eval(|a| peak(a, 0)), Wait(500), Shot(name(format!("skjema-{w}-historikk-mork")))]);
        v.extend([Eval(|a| select(a, Hit::Block(BlockId::Cpu))), Wait(600), Shot(name(format!("skjema-{w}-detalj-mork")))]);
        v.extend([Eval(|a| canvas(a).expect("skjemaet").select(None)), Eval(|a| press(a, live_label())), Wait(500)]);
    }
    v
}

/// Et kortbytte skal fjerne forrige kort sine topper straks, før svar fra tjenesten.
pub fn kortbytte() -> Vec<Step> {
    use Step::*;
    vec![
        Set(super::base()), Size(1440, 900), Go("skjema"), Wait(2500),
        Eval(|a| press(a, history_label())), Wait(2500),
        Eval(|a| {
            let page = page(a).expect("skjemaet");
            assert!(find_class(&page, "sk-peak").is_some());
            let other = a.data.borrow().gpus.iter()
                .find(|g| Some(&g.id) != a.gpu_id().as_ref())
                .expect("to simulerte kort").id.clone();
            a.select_gpu(&other);
            assert!(find_class(&page, "sk-peak").is_none());
        }),
        Wait(2500),
        Eval(|a| assert!(find_class(&page(a).unwrap(), "sk-peak").is_some())),
        Shot("skjema-etter-kortbytte"),
    ]
}
