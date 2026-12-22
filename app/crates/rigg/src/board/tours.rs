//! Turene langs strømveien og signalene: hvert steg er en komponent og
//! banen fram til den.

use super::overlay::Route;
use super::parts::{self, Family};
use rigg_core::tr;

pub struct Step {
    /// Komponenten steget handler om.
    pub id: &'static str,
    pub text: fn() -> &'static str,
    /// Banen fra forrige steg, der den går på eller i kretskortet.
    route: fn() -> Vec<Route>,
}

pub struct Tour {
    pub id: &'static str,
    pub name: fn() -> &'static str,
    pub steps: &'static [Step],
}

fn none() -> Vec<Route> {
    Vec::new()
}

fn route(pts: &[[f64; 2]], width: f64, family: Family) -> Vec<Route> {
    vec![Route { pts: pts.to_vec(), width, family, inner: false }]
}

fn inner(pts: &[[f64; 2]], width: f64, family: Family) -> Vec<Route> {
    vec![Route { pts: pts.to_vec(), width, family, inner: true }]
}

/// Midten av en komponent.
fn at(id: &str) -> [f64; 2] {
    parts::get(id).map_or([0.0; 2], |c| [c.x, c.y])
}

pub const TOURS: [Tour; 4] = [
    Tour {
        id: "kjerne",
        name: || tr!("Strøm til GPU-kjernen"),
        steps: &[
            Step { id: "J2", text: || tr!("12 V kommer inn fra strømforsyningen gjennom 8-pin-kontakten."), route: none },
            Step { id: "F1", text: || tr!("Sikringen er det første strømmen møter."), route: || route(&[[234.7, 101.0], at("F1")], 2.6, Family::Input) },
            Step { id: "RS1", text: || tr!("Målemotstanden viser hvor mye strøm som går."), route: || route(&[at("F1"), at("RS1")], 2.6, Family::Input) },
            Step { id: "C11", text: || tr!("Store kondensatorer lagrer 12 V nær fasene."), route: || route(&[at("RS1"), [234.7, 77.0], [215.0, 77.0], at("C11")], 2.6, Family::Input) },
            Step { id: "U3", text: || tr!("Fasestyringen gir hvert MOSFET-trinn sin tur."), route: none },
            Step {
                id: "Q4",
                text: || tr!("MOSFET-trinnet hakker 12 V opp i korte pulser. Her følger vi fase 4 av 8."),
                route: || {
                    let mut v = route(&[at("C11"), [208.6, 76.6], [208.6, 52.4], [204.4, 48.2], at("Q4")], 2.6, Family::Input);
                    v.push(Route { pts: crate::lys3d::pcbtex::pwm_route(3).into_iter().map(|p| [p.0, p.1]).collect(), width: 0.6, family: Family::Control, inner: false });
                    v
                },
            },
            Step { id: "L4", text: || tr!("Spolen glatter pulsene til rundt 1 V med høy strøm."), route: || route(&[at("Q4"), at("L4")], 3.4, Family::Core) },
            Step { id: "C4", text: || tr!("Utgangskondensatoren tar unna de raske svingningene."), route: || route(&[at("L4"), at("C4")], 3.4, Family::Core) },
            Step { id: "U1", text: || tr!("Alle åtte fasene møtes i en kobberflate inne i kortet og ender i GPU-en."), route: || inner(&[at("C4"), [160.0, 48.2], [148.0, 58.0], [124.0, 58.0]], 3.4, Family::Core) },
        ],
    },
    Tour {
        id: "minne",
        name: || tr!("Strøm til minnet"),
        steps: &[
            Step { id: "J1", text: || tr!("Hovedkortet gir 12 V gjennom de første kontaktene i PCIe-sporet."), route: none },
            Step { id: "F3", text: || tr!("Denne inngangen har også en egen sikring."), route: || route(&[[50.0, -4.0], at("F3")], 2.2, Family::Input) },
            Step { id: "RS3", text: || tr!("Strømmen måles her, slik at sporet ikke belastes for hardt."), route: || route(&[at("F3"), at("RS3")], 2.2, Family::Input) },
            Step { id: "U5", text: || tr!("Minnet har sin egen fasestyring med to faser."), route: none },
            Step { id: "Q9", text: || tr!("Fase 9 slår 12 V av og på."), route: || route(&[at("RS3"), [50.0, 21.2], [46.2, 25.0], [46.2, 68.9], [42.4, 72.7], [27.3, 72.7], [27.3, 87.0], at("Q9")], 1.7, Family::Input) },
            Step { id: "L9", text: || tr!("Spolen glatter strømmen til omtrent 1,35 V."), route: || route(&[at("Q9"), at("L9")], 3.0, Family::Memory) },
            Step { id: "C9", text: || tr!("Kondensatoren holder spenningen jevn."), route: || route(&[at("L9"), at("C9")], 3.0, Family::Memory) },
            Step { id: "M3", text: || tr!("Spenningen fordeles til de åtte minnebrikkene."), route: || inner(&[at("C9"), [62.0, 86.0], at("M3")], 2.4, Family::Memory) },
        ],
    },
    Tour {
        id: "data",
        name: || tr!("Fra spill til skjerm"),
        steps: &[
            Step { id: "J1", text: || tr!("Prosessoren sender tegneordrer og data over PCIe."), route: none },
            Step {
                id: "C115",
                text: || tr!("Hver datalinje går gjennom små kondensatorer som bare slipper signalet videre."),
                route: || {
                    let c = at("C115");
                    route(&[[c[0], -4.0], c], 0.5, Family::Data)
                },
            },
            Step {
                id: "U1",
                text: || tr!("GPU-en regner ut hvert bilde."),
                route: || {
                    let c = at("C115");
                    inner(&[c, [c[0], 26.0], [GPU_X, 40.0], [GPU_X, 48.0]], 0.7, Family::Data)
                },
            },
            Step { id: "M2", text: || tr!("Teksturer og ferdige bilder ligger i minnet. Lederne er tilpasset i lengde."), route: || route(&[[100.0, 60.0], at("M2")], 4.0, Family::Data) },
            Step { id: "J14", text: || tr!("Det ferdige bildet går ut til skjermen gjennom DisplayPort."), route: || inner(&[[94.0, 68.0], [80.0, 73.2], [30.0, 73.2], at("J14")], 1.4, Family::Data) },
        ],
    },
    Tour {
        id: "vifte",
        name: || tr!("Slik går viften"),
        steps: &[
            Step { id: "J5", text: || tr!("GPU-en setter ønsket fart med et pulset signal på viftekontakten."), route: none },
            Step { id: "J20", text: || tr!("Fire ledninger går opp til motoren i midten av viften."), route: none },
            Step { id: "U20", text: || tr!("Driveren sender strøm til to av de tre fasene om gangen."), route: none },
            Step { id: "LU1", text: || tr!("Viklingen blir magnetisk og drar i rotoren."), route: none },
            Step { id: "MG1", text: || tr!("Magnetringen følger feltet rundt."), route: none },
            Step { id: "H1", text: || tr!("Hall-sensoren melder posisjonen tilbake. Turtallet du ser i appen, telles slik."), route: none },
            Step { id: "RT1", text: || tr!("Rotoren og bladene flytter luft gjennom kjøleribben."), route: none },
        ],
    },
];

const GPU_X: f64 = 112.0;

impl Tour {
    /// Banene fram til og med steg `n`.
    pub fn routes(&self, n: usize) -> Vec<Route> {
        self.steps.iter().take(n + 1).flat_map(|s| (s.route)()).collect()
    }
}

pub fn find(id: &str) -> Option<usize> {
    TOURS.iter().position(|t| t.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::parts::Kind;

    #[test]
    fn turene_folger_komponenter_som_finnes() {
        for t in &TOURS {
            for s in t.steps {
                assert!(parts::get(s.id).is_some(), "{} i {}", s.id, t.id);
                assert!(!(s.text)().is_empty());
            }
            for r in t.routes(t.steps.len()) {
                assert!(r.pts.len() >= 2 && r.width > 0.0);
                assert!(r.pts.windows(2).all(|p| p[0] != p[1]), "{}: {:?}", t.id, r.pts);
                assert!(r.pts.iter().flatten().all(|v| (-9.0..=267.0).contains(v)), "{:?}", r.pts);
            }
        }
        assert_eq!(parts::get("C115").unwrap().kind, Kind::Mlcc);
        assert!(matches!(parts::get("C115").unwrap().role, Some(crate::lys3d::layout::Role::Lane(_))));
    }

    #[test]
    fn stegene_henger_sammen_elektrisk() {
        // Hver komponent deler minst ett nett med en tidligere i samme tur.
        for t in &TOURS {
            for (i, s) in t.steps.iter().enumerate().skip(1) {
                let c = parts::get(s.id).unwrap();
                if c.nets.is_empty() {
                    continue;
                }
                let joined = t.steps[..i].iter().any(|b| parts::get(b.id).unwrap().nets.iter().any(|n| c.nets.contains(n)));
                assert!(joined, "{} i {} er ikke koblet til turen", s.id, t.id);
            }
        }
    }
}
