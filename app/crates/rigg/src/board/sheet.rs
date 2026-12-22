//! Prinsippskjemaet: plasseringen av symboler, ledninger og nettnavn på ett
//! ark. Samme komponenter og nett som i `parts.rs`, delt i nummererte
//! funksjonsblokker. Arket viser hvordan delene virker sammen, ikke et
//! tegningssett for et bestemt kort.
//!
//! Koordinater: arkenheter, y nedover. To-polede symboler står mellom
//! endepunktene `a` og `b`.

use super::parts::{self, Kind, Net};
use crate::lys3d::layout::Role;
use rigg_core::tr;
use std::sync::OnceLock;

pub type P = [f64; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Cap,
    /// Polarisert kondensator, pluss ved `a`.
    PolyCap,
    Resistor,
    Shunt,
    Fuse,
    Coil,
    Crystal,
    /// Kapsling med navngitte bein.
    Box,
    /// MOSFET-trinnet: to transistorer i serie i en kapsling.
    Stage,
    TestPad,
    Hall,
    /// Den mekaniske delen av motoren.
    Magnet,
    Rotor,
    Bearing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Clone, Debug)]
pub struct Pin {
    pub net: Net,
    pub name: String,
    /// Ytterenden av beinet.
    pub at: P,
    pub side: Side,
}

#[derive(Clone, Debug)]
pub struct Symbol {
    pub comp: usize,
    pub shape: Shape,
    pub a: P,
    pub b: P,
    /// Rammen rundt kroppen: x0, y0, x1, y1.
    pub rect: [f64; 4],
    pub pins: Vec<Pin>,
}

#[derive(Clone, Debug)]
pub struct Wire {
    pub net: Net,
    pub pts: Vec<P>,
}

/// Et nettnavn ved enden av en ledning. `side` er retningen teksten går i.
#[derive(Clone, Debug)]
pub struct NetLabel {
    pub net: Net,
    pub at: P,
    pub side: Side,
}

pub struct Block {
    pub title: fn() -> &'static str,
    pub rect: [f64; 4],
}

#[derive(Default)]
pub struct Sheet {
    pub symbols: Vec<Symbol>,
    pub wires: Vec<Wire>,
    pub labels: Vec<NetLabel>,
    /// Forgreninger.
    pub dots: Vec<(P, Net)>,
    pub grounds: Vec<P>,
    pub blocks: Vec<Block>,
}

pub const SIZE: P = [3070.0, 1638.0];
/// Stripen øverst i hver blokk, til overskriften.
pub const HEAD: f64 = 36.0;
const PIN: f64 = 22.0;

impl Sheet {
    fn block(&mut self, title: fn() -> &'static str, x: f64, y: f64, w: f64, h: f64) {
        self.blocks.push(Block { title, rect: [x, y - HEAD, x + w, y + h] });
    }

    fn wire(&mut self, net: Net, pts: &[P]) {
        self.wires.push(Wire { net, pts: pts.to_vec() });
    }

    fn label(&mut self, net: Net, at: P, side: Side) {
        self.labels.push(NetLabel { net, at, side });
    }

    fn dot(&mut self, net: Net, at: P) {
        self.dots.push((at, net));
    }

    /// Et to-polet symbol mellom `a` og `b`.
    fn two(&mut self, id: &str, shape: Shape, a: P, b: P) {
        let Some(comp) = parts::index(id) else { return };
        let half = match shape {
            Shape::Coil => 11.0,
            Shape::Shunt | Shape::Fuse | Shape::Resistor => 9.0,
            _ => 16.0,
        };
        let rect = if a[0] == b[0] { [a[0] - half, a[1].min(b[1]), a[0] + half, a[1].max(b[1])] } else { [a[0].min(b[0]), a[1] - half, a[0].max(b[0]), a[1] + half] };
        self.symbols.push(Symbol { comp, shape, a, b, rect, pins: Vec::new() });
    }

    /// Kondensator eller annet fra `at` og ned til jord.
    fn grounded(&mut self, id: &str, shape: Shape, at: P, length: f64) {
        let end = [at[0], at[1] + length];
        self.two(id, shape, at, end);
        self.grounds.push(end);
    }

    /// En kapsling med bein. `pins`: side, nett og navn, fordelt jevnt.
    fn chip(&mut self, id: &str, rect: [f64; 4], pins: &[(Side, Net, &str)]) -> Vec<P> {
        let Some(comp) = parts::index(id) else { return Vec::new() };
        let mut out = Vec::with_capacity(pins.len());
        for side in [Side::Left, Side::Right, Side::Top, Side::Bottom] {
            let list: Vec<_> = pins.iter().filter(|p| p.0 == side).collect();
            let vertical = matches!(side, Side::Left | Side::Right);
            let (from, to) = if vertical { (rect[1], rect[3]) } else { (rect[0], rect[2]) };
            let step = (to - from) / (list.len() + 1) as f64;
            for (k, (_, net, name)) in list.into_iter().enumerate() {
                let along = from + step * (k + 1) as f64;
                let at = match side {
                    Side::Left => [rect[0] - PIN, along],
                    Side::Right => [rect[2] + PIN, along],
                    Side::Top => [along, rect[1] - PIN],
                    Side::Bottom => [along, rect[3] + PIN],
                };
                out.push(Pin { net: *net, name: (*name).to_owned(), at, side });
            }
        }
        // Samme rekkefølge som i `pins`.
        let mut ordered = Vec::with_capacity(out.len());
        for (side, net, name) in pins {
            if let Some(i) = out.iter().position(|p| p.side == *side && p.net == *net && p.name == *name) {
                ordered.push(out.remove(i));
            }
        }
        let ends = ordered.iter().map(|p| p.at).collect();
        self.symbols.push(Symbol { comp, shape: Shape::Box, a: [rect[0], rect[1]], b: [rect[2], rect[3]], rect, pins: ordered });
        ends
    }

    /// Nettnavn (eller jordtegn) på hvert bein som ikke er koblet med ledning.
    fn label_pins(&mut self, id: &str, skip: &[Net]) {
        let Some(comp) = parts::index(id) else { return };
        let Some(s) = self.symbols.iter().find(|s| s.comp == comp) else { return };
        let (mut labels, mut grounds) = (Vec::new(), Vec::new());
        for p in s.pins.iter().filter(|p| !skip.contains(&p.net)) {
            if p.net == Net::Gnd && p.side == Side::Bottom {
                grounds.push(p.at);
            } else {
                labels.push(NetLabel { net: p.net, at: p.at, side: p.side });
            }
        }
        self.labels.extend(labels);
        self.grounds.extend(grounds);
    }

    /// Fase `n` (1–10) med hjørnet i (x, y).
    fn phase(&mut self, n: u8, x: f64, y: f64) {
        let at = |dx: f64, dy: f64| [x + dx, y + dy];
        let small = |role: Role, resistor: bool| parts::all().iter().find(|c| c.role == Some(role) && (c.kind == Kind::Resistor) == resistor).map_or("", |c| c.id.as_str());
        let (sw, out) = (Net::Switch(n), if n <= 8 { Net::Vcore } else { Net::Vddq });
        // 12 V inn, med den keramiske kondensatoren tett ved trinnet.
        self.label(Net::V12, at(62.0, 24.0), Side::Left);
        self.wire(Net::V12, &[at(62.0, 24.0), at(210.0, 24.0), at(210.0, 38.0)]);
        self.grounded(small(Role::PhaseIn(n), false), Shape::Cap, at(96.0, 24.0), 46.0);
        self.dot(Net::V12, at(96.0, 24.0));
        // Trinnet: høy side øverst, lav side nederst.
        if let Some(comp) = parts::index(&format!("Q{n}")) {
            let pin = |net: Net, name: &str, p: P, side: Side| Pin { net, name: name.into(), at: p, side };
            self.symbols.push(Symbol {
                comp,
                shape: Shape::Stage,
                a: at(150.0, 38.0),
                b: at(244.0, 158.0),
                rect: [x + 150.0, y + 38.0, x + 244.0, y + 158.0],
                pins: vec![
                    pin(Net::V12, "", at(210.0, 38.0), Side::Top),
                    pin(Net::Pwm(n), "", at(132.0, 98.0), Side::Left),
                    pin(sw, "", at(262.0, 98.0), Side::Right),
                    pin(Net::Gnd, "", at(210.0, 172.0), Side::Bottom),
                ],
            });
        }
        self.grounds.push(at(210.0, 172.0));
        self.label(Net::Pwm(n), at(132.0, 98.0), Side::Left);
        // Bryterpunktet, dempeleddet og spolen.
        self.wire(sw, &[at(262.0, 98.0), at(330.0, 98.0)]);
        self.two(small(Role::PhaseGate(n), true), Shape::Resistor, at(290.0, 98.0), at(290.0, 134.0));
        self.grounded(small(Role::PhaseGate(n), false), Shape::Cap, at(290.0, 134.0), 38.0);
        self.dot(sw, at(290.0, 98.0));
        self.two(&format!("L{n}"), Shape::Coil, at(330.0, 98.0), at(404.0, 98.0));
        self.wire(out, &[at(404.0, 98.0), at(538.0, 98.0)]);
        self.grounded(&format!("C{n}"), Shape::PolyCap, at(432.0, 98.0), 52.0);
        self.grounded(small(Role::PhaseOut(n), false), Shape::Cap, at(510.0, 98.0), 52.0);
        self.dot(out, at(432.0, 98.0));
        self.dot(out, at(510.0, 98.0));
        self.label(out, at(538.0, 98.0), Side::Right);
    }
}

fn first(role: Role) -> &'static str {
    parts::all().iter().find(|c| c.role == Some(role) && c.kind == Kind::Mlcc).map_or("", |c| c.id.as_str())
}

fn build() -> Sheet {
    use Side::*;
    let mut s = Sheet::default();
    input(&mut s, 20.0, 56.0);
    express(&mut s, 20.0, 732.0);

    // Kjernespenningen: styringen til venstre, åtte like faser.
    let (x, y) = (680.0, 56.0);
    s.block(|| tr!("Kjernespenning: åtte faser"), x, y, 1440.0, 860.0);
    let mut pins: Vec<(Side, Net, String)> = (1..=8).map(|n| (Right, Net::Pwm(n), format!("PWM{n}"))).collect();
    pins.extend([(Left, Net::Vcore, "FB".into()), (Left, Net::I2c, "I2C".into()), (Bottom, Net::Gnd, "GND".into())]);
    let refs: Vec<(Side, Net, &str)> = pins.iter().map(|p| (p.0, p.1, p.2.as_str())).collect();
    s.chip("U3", [x + 110.0, y + 250.0, x + 200.0, y + 560.0], &refs);
    s.label_pins("U3", &[]);
    for n in 0..8u8 {
        s.phase(n + 1, x + 276.0 + f64::from(n % 2) * 562.0, y + 50.0 + f64::from(n / 2) * 198.0);
    }

    // Minnespenningen: to faser etter samme prinsipp.
    let y = 972.0;
    s.block(|| tr!("Minnespenning: to faser"), x, y, 1440.0, 260.0);
    s.chip("U5", [x + 110.0, y + 70.0, x + 200.0, y + 190.0], &[(Right, Net::Pwm(9), "PWM9"), (Right, Net::Pwm(10), "PWM10"), (Left, Net::Vddq, "FB"), (Left, Net::I2c, "I2C"), (Bottom, Net::Gnd, "GND")]);
    s.label_pins("U5", &[]);
    s.phase(9, x + 276.0, y + 40.0);
    s.phase(10, x + 838.0, y + 40.0);

    support(&mut s, 680.0, 1288.0);
    gpu(&mut s, 2140.0, 56.0);
    memory(&mut s, 2480.0, 56.0);
    video(&mut s, 2480.0, 692.0);
    motor(&mut s, 2140.0, 1288.0);
    s
}

/// Tre 12 V-innganger med sikring og måling, og de store kondensatorene.
fn input(s: &mut Sheet, x: f64, y: f64) {
    use Side::*;
    s.block(|| tr!("Strøm inn"), x, y, 640.0, 620.0);
    for (k, (plug, name)) in [("J2", "8-PIN"), ("J3", "6-PIN"), ("J1", "PCIe")].into_iter().enumerate() {
        let n = k as u8 + 1;
        let yy = y + 80.0 + k as f64 * 104.0;
        // J1 har sitt eget symbol i PCIe-blokken; her kommer nettet derfra.
        let start = if plug == "J1" {
            s.label(Net::In(3), [x + 150.0, yy], Left);
            [x + 150.0, yy]
        } else {
            let p = s.chip(plug, [x + 40.0, yy - 30.0, x + 110.0, yy + 30.0], &[(Right, Net::In(n), name), (Bottom, Net::Gnd, "")]);
            s.grounds.push(p[1]);
            p[0]
        };
        s.wire(Net::In(n), &[start, [x + 180.0, yy]]);
        s.two(&format!("F{n}"), Shape::Fuse, [x + 180.0, yy], [x + 246.0, yy]);
        s.wire(Net::Fused(n), &[[x + 246.0, yy], [x + 300.0, yy]]);
        s.two(&format!("RS{n}"), Shape::Shunt, [x + 300.0, yy], [x + 372.0, yy]);
        // Målingen tas på begge sider av motstanden.
        s.wire(Net::Fused(n), &[[x + 276.0, yy], [x + 276.0, yy + 34.0]]);
        s.dot(Net::Fused(n), [x + 276.0, yy]);
        s.label(Net::Fused(n), [x + 276.0, yy + 34.0], Bottom);
        s.wire(Net::V12, &[[x + 372.0, yy], [x + 560.0, yy]]);
    }
    s.wire(Net::V12, &[[x + 560.0, y + 80.0], [x + 560.0, y + 288.0]]);
    s.dot(Net::V12, [x + 560.0, y + 184.0]);
    s.label(Net::V12, [x + 560.0, y + 80.0], Top);
    // Forrådet på 12 V.
    let rail = y + 400.0;
    s.wire(Net::V12, &[[x + 560.0, y + 288.0], [x + 560.0, rail], [x + 262.0, rail]]);
    for k in 0..5 {
        let cx = x + 520.0 - f64::from(k) * 56.0;
        s.grounded(&format!("C{}", 11 + k), Shape::PolyCap, [cx, rail], 52.0);
        s.dot(Net::V12, [cx, rail]);
    }
    let bulk = first(Role::Bulk);
    s.grounded(bulk, Shape::Cap, [x + 240.0, rail], 52.0);
    s.wire(Net::V12, &[[x + 262.0, rail], [x + 240.0, rail]]);
    // Effektmåleren.
    s.chip("U10", [x + 60.0, y + 400.0, x + 150.0, y + 540.0], &[(Left, Net::Fused(1), "1"), (Left, Net::Fused(2), "2"), (Left, Net::Fused(3), "3"), (Top, Net::V12, "V+"), (Right, Net::I2c, "I2C"), (Right, Net::V3, "VCC"), (Bottom, Net::Gnd, "GND")]);
    s.label_pins("U10", &[]);
    // Målepunktene.
    for (k, tp) in ["TP1", "TP2", "TP3", "TP4", "TP5"].into_iter().enumerate() {
        let at = [x + 250.0 + k as f64 * 76.0, y + 560.0];
        let Some(comp) = parts::index(tp) else { continue };
        let net = parts::all()[comp].nets[0];
        s.symbols.push(Symbol { comp, shape: Shape::TestPad, a: at, b: at, rect: [at[0] - 9.0, at[1] - 9.0, at[0] + 9.0, at[1] + 9.0], pins: Vec::new() });
        s.wire(net, &[[at[0], at[1] + 7.0], [at[0], at[1] + 22.0]]);
        s.label(net, [at[0], at[1] + 22.0], Bottom);
    }
}

/// PCIe: 16 linjer, hver med koblingskondensator.
fn express(s: &mut Sheet, x: f64, y: f64) {
    use Side::*;
    s.block(|| tr!("PCIe x16"), x, y, 640.0, 886.0);
    let mut pins: Vec<(Side, Net, String)> = (1..=16).map(|n| (Right, Net::Lane(n), format!("{}", n - 1))).collect();
    pins.extend([(Top, Net::In(3), "12V".into()), (Bottom, Net::Gnd, "GND".into())]);
    let refs: Vec<(Side, Net, &str)> = pins.iter().map(|p| (p.0, p.1, p.2.as_str())).collect();
    let ends = s.chip("J1", [x + 70.0, y + 90.0, x + 170.0, y + 790.0], &refs);
    s.label_pins("J1", &(1..=16).map(Net::Lane).collect::<Vec<_>>());
    for (k, at) in ends.iter().take(16).enumerate() {
        let n = k as u8 + 1;
        let (a, b) = ([x + 290.0, at[1]], [x + 330.0, at[1]]);
        s.wire(Net::Lane(n), &[*at, a]);
        s.two(first(Role::Lane(n)), Shape::Cap, a, b);
        s.wire(Net::Tx(n), &[b, [x + 440.0, at[1]]]);
        s.label(Net::Tx(n), [x + 440.0, at[1]], Right);
    }
}

fn gpu(s: &mut Sheet, x: f64, y: f64) {
    use Side::*;
    s.block(|| tr!("GPU"), x, y, 320.0, 1176.0);
    let mut pins: Vec<(Side, Net, String)> = vec![(Top, Net::Vcore, "VCORE".into()), (Top, Net::Vddq, "VDDQ".into()), (Left, Net::V18, "1V8".into()), (Bottom, Net::Gnd, "GND".into())];
    pins.extend((1..=16).map(|n| (Left, Net::Tx(n), format!("PEX{}", n - 1))));
    pins.extend([(Left, Net::Spi, "SPI".into()), (Left, Net::Xtal, "XTAL".into()), (Left, Net::I2c, "I2C".into()), (Left, Net::FanPwm, "PWM".into()), (Left, Net::FanTach, "TACH".into())]);
    pins.extend((1..=8).map(|n| (Right, Net::Dq(n), format!("DQ{n}"))));
    pins.extend((1..=5).map(|n| (Right, Net::Video(n), format!("OUT{n}"))));
    let refs: Vec<(Side, Net, &str)> = pins.iter().map(|p| (p.0, p.1, p.2.as_str())).collect();
    s.chip("U1", [x + 100.0, y + 110.0, x + 210.0, y + 960.0], &refs);
    s.label_pins("U1", &[]);
    // Avkoblingen tett ved pakken.
    let rail = y + 1050.0;
    s.label(Net::Vcore, [x + 60.0, rail], Left);
    let front = parts::all().iter().find(|c| c.role == Some(Role::Gpu) && !c.back && c.kind == Kind::Mlcc).map_or("", |c| c.id.as_str());
    let back = parts::all().iter().find(|c| c.role == Some(Role::Gpu) && c.back).map_or("", |c| c.id.as_str());
    s.wire(Net::Vcore, &[[x + 60.0, rail], [x + 170.0, rail]]);
    s.grounded(front, Shape::Cap, [x + 90.0, rail], 46.0);
    s.grounded(back, Shape::Cap, [x + 170.0, rail], 46.0);
    s.dot(Net::Vcore, [x + 90.0, rail]);
    let pull = parts::all().iter().find(|c| c.role == Some(Role::Gpu) && c.kind == Kind::Resistor).map_or("", |c| c.id.as_str());
    s.label(Net::V18, [x + 250.0, rail], Top);
    s.grounded(pull, Shape::Resistor, [x + 250.0, rail], 46.0);
}

fn memory(s: &mut Sheet, x: f64, y: f64) {
    use Side::*;
    s.block(|| tr!("GDDR6-minne: 8 GB"), x, y, 570.0, 580.0);
    for n in 0..8u8 {
        let (xx, yy) = (x + 100.0 + f64::from(n % 2) * 270.0, y + 72.0 + f64::from(n / 2) * 126.0);
        let id = format!("M{}", n + 1);
        s.chip(&id, [xx, yy, xx + 74.0, yy + 62.0], &[(Left, Net::Dq(n + 1), "DQ"), (Right, Net::Vddq, "VDDQ"), (Bottom, Net::Gnd, "GND")]);
        s.label_pins(&id, &[Net::Vddq]);
        let rail = [xx + 74.0 + PIN, yy + 31.0];
        s.wire(Net::Vddq, &[rail, [xx + 126.0, yy + 31.0]]);
        s.grounded(first(Role::Memory(n + 1)), Shape::Cap, [xx + 126.0, yy + 31.0], 44.0);
        s.label(Net::Vddq, [xx + 126.0, yy + 31.0], Top);
    }
}

fn video(s: &mut Sheet, x: f64, y: f64) {
    use Side::*;
    s.block(|| tr!("Skjermutganger"), x, y, 570.0, 540.0);
    for n in 0..5u8 {
        let yy = y + 78.0 + f64::from(n) * 74.0;
        let id = parts::port_ref(usize::from(n));
        let name = ["USB-C", "HDMI", "DP", "DP", "DP"][usize::from(n)];
        let p = s.chip(&id, [x + 390.0, yy - 24.0, x + 480.0, yy + 24.0], &[(Left, Net::VideoOut(n + 1), name), (Right, Net::Gnd, "")]);
        s.wire(Net::Gnd, &[p[1], [p[1][0] + 14.0, yy]]);
        s.grounds.push([p[1][0] + 14.0, yy]);
        s.label(Net::Video(n + 1), [x + 150.0, yy], Left);
        s.wire(Net::Video(n + 1), &[[x + 150.0, yy], [x + 190.0, yy]]);
        s.two(first(Role::Video(n + 1)), Shape::Cap, [x + 190.0, yy], [x + 230.0, yy]);
        s.wire(Net::VideoOut(n + 1), &[[x + 230.0, yy], p[0]]);
    }
    // USB-C-styringen hører til den første utgangen.
    s.chip("U11", [x + 230.0, y + 442.0, x + 310.0, y + 502.0], &[(Left, Net::VideoOut(1), "CC"), (Right, Net::I2c, "I2C"), (Right, Net::V3, "VCC"), (Bottom, Net::Gnd, "GND")]);
    s.label_pins("U11", &[]);
}

/// Hjelpespenninger, BIOS, klokke, lys og viftekontakt.
fn support(s: &mut Sheet, x: f64, y: f64) {
    use Side::*;
    s.block(|| tr!("Hjelpespenninger"), x, y, 480.0, 330.0);
    s.chip("U9", [x + 130.0, y + 90.0, x + 220.0, y + 210.0], &[(Left, Net::V12, "VIN"), (Right, Net::AuxSwitch, "SW"), (Right, Net::V18, "LDO"), (Bottom, Net::V3, "FB"), (Bottom, Net::Gnd, "GND")]);
    s.label_pins("U9", &[Net::AuxSwitch, Net::V12]);
    let sw = [x + 220.0 + PIN, y + 130.0];
    s.wire(Net::AuxSwitch, &[sw, [x + 270.0, y + 130.0]]);
    s.two("L11", Shape::Coil, [x + 270.0, y + 130.0], [x + 340.0, y + 130.0]);
    s.wire(Net::V3, &[[x + 340.0, y + 130.0], [x + 410.0, y + 130.0]]);
    s.label(Net::V3, [x + 410.0, y + 130.0], Right);
    let aux = |net: Net| parts::all().iter().find(|c| matches!(c.role, Some(Role::Support(_))) && c.kind == Kind::Mlcc && c.nets.contains(&net)).map_or("", |c| c.id.as_str());
    s.grounded(aux(Net::V3), Shape::Cap, [x + 380.0, y + 130.0], 52.0);
    s.wire(Net::V12, &[[x + 108.0, y + 150.0], [x + 64.0, y + 150.0]]);
    s.grounded(aux(Net::V12), Shape::Cap, [x + 64.0, y + 150.0], 52.0);
    s.label(Net::V12, [x + 64.0, y + 150.0], Top);
    s.dot(Net::V3, [x + 380.0, y + 130.0]);

    let x = x + 500.0;
    s.block(|| tr!("BIOS og klokke"), x, y, 440.0, 330.0);
    s.chip("U12", [x + 120.0, y + 80.0, x + 210.0, y + 150.0], &[(Left, Net::Spi, "SPI"), (Right, Net::V18, "VCC"), (Bottom, Net::Gnd, "GND")]);
    s.label_pins("U12", &[Net::V18]);
    s.wire(Net::V18, &[[x + 232.0, y + 115.0], [x + 330.0, y + 115.0]]);
    s.label(Net::V18, [x + 330.0, y + 115.0], Right);
    s.grounded(aux(Net::V18), Shape::Cap, [x + 300.0, y + 115.0], 46.0);
    s.dot(Net::V18, [x + 300.0, y + 115.0]);
    let yy = y + 236.0;
    s.label(Net::Xtal, [x + 110.0, yy], Left);
    s.wire(Net::Xtal, &[[x + 110.0, yy], [x + 180.0, yy]]);
    s.two("Y1", Shape::Crystal, [x + 180.0, yy], [x + 230.0, yy]);
    s.wire(Net::Xtal, &[[x + 230.0, yy], [x + 290.0, yy]]);
    s.grounded(first(Role::Crystal), Shape::Cap, [x + 290.0, yy], 46.0);

    let x = x + 460.0;
    s.block(|| tr!("Lys og viftekontakt"), x, y, 470.0, 330.0);
    s.chip("U7", [x + 100.0, y + 80.0, x + 180.0, y + 150.0], &[(Left, Net::I2c, "I2C"), (Right, Net::Led, "RGB"), (Top, Net::V3, "VCC"), (Bottom, Net::Gnd, "GND")]);
    s.label_pins("U7", &[Net::Led]);
    let p = s.chip("J6", [x + 300.0, y + 86.0, x + 370.0, y + 144.0], &[(Left, Net::Led, "RGB"), (Top, Net::V12, "12V"), (Bottom, Net::Gnd, "GND")]);
    s.wire(Net::Led, &[[x + 202.0, y + 115.0], p[0]]);
    s.label_pins("J6", &[Net::Led]);
    s.chip("J5", [x + 300.0, y + 220.0, x + 370.0, y + 290.0], &[(Left, Net::FanPwm, "PWM"), (Left, Net::FanTach, "TACH"), (Right, Net::V12, "12V"), (Right, Net::Gnd, "GND")]);
    s.label_pins("J5", &[]);
    let pull = parts::all().iter().find(|c| matches!(c.role, Some(Role::Support(_))) && c.kind == Kind::Resistor && c.nets.contains(&Net::V3)).map_or("", |c| c.id.as_str());
    s.label(Net::V3, [x + 110.0, y + 230.0], Top);
    s.grounded(pull, Shape::Resistor, [x + 110.0, y + 230.0], 46.0);
}

/// Viftemotoren: driver, tre faser i stjerne, Hall-sensor og rotor.
fn motor(s: &mut Sheet, x: f64, y: f64) {
    use Side::*;
    s.block(|| tr!("Viftemotor"), x, y, 910.0, 330.0);
    let j = s.chip("J20", [x + 90.0, y + 90.0, x + 160.0, y + 220.0], &[(Right, Net::V12, "12V"), (Right, Net::FanPwm, "PWM"), (Right, Net::FanTach, "TACH"), (Bottom, Net::Gnd, "GND")]);
    s.label_pins("J20", &[Net::V12, Net::FanPwm, Net::FanTach]);
    let u = s.chip("U20", [x + 310.0, y + 90.0, x + 410.0, y + 220.0], &[(Left, Net::V12, "VM"), (Left, Net::FanPwm, "PWM"), (Left, Net::FanTach, "FG"), (Right, Net::Phase(1), "U"), (Right, Net::Phase(2), "V"), (Right, Net::Phase(3), "W"), (Bottom, Net::HallSignal, "HALL"), (Bottom, Net::Gnd, "GND")]);
    for (k, net) in [Net::V12, Net::FanPwm, Net::FanTach].into_iter().enumerate() {
        s.wire(net, &[j[k], u[k]]);
    }
    s.label_pins("U20", &[Net::V12, Net::FanPwm, Net::FanTach, Net::Phase(1), Net::Phase(2), Net::Phase(3), Net::HallSignal]);
    // Kondensatorene ved driveren.
    for k in 0..3 {
        let cx = x + 200.0 + f64::from(k) * 34.0;
        s.grounded(&format!("MC{}", k + 1), Shape::Cap, [cx, y + 256.0], 40.0);
    }
    s.wire(Net::V12, &[[x + 200.0, j[0][1]], [x + 200.0, y + 256.0], [x + 268.0, y + 256.0]]);
    s.dot(Net::V12, [x + 200.0, j[0][1]]);
    s.dot(Net::V12, [x + 234.0, y + 256.0]);
    // Viklingene: to i serie per fase, samlet i et stjernepunkt.
    let star = x + 690.0;
    for (k, phase) in ["U", "V", "W"].into_iter().enumerate() {
        let net = Net::Phase(k as u8 + 1);
        let yy = y + 90.0 + k as f64 * 65.0;
        let from = u[3 + k];
        let mid = x + 450.0 + k as f64 * 12.0;
        s.wire(net, &[from, [mid, from[1]], [mid, yy], [x + 500.0, yy]]);
        s.two(&format!("L{phase}1"), Shape::Coil, [x + 500.0, yy], [x + 575.0, yy]);
        s.wire(net, &[[x + 575.0, yy], [x + 595.0, yy]]);
        s.two(&format!("L{phase}2"), Shape::Coil, [x + 595.0, yy], [x + 670.0, yy]);
        s.wire(Net::Star, &[[x + 670.0, yy], [star, yy]]);
    }
    s.wire(Net::Star, &[[star, y + 90.0], [star, y + 220.0]]);
    s.dot(Net::Star, [star, y + 155.0]);
    // Rotoren, magnetringen og lageret: mekanisk koblet, ikke elektrisk.
    let c = [x + 800.0, y + 155.0];
    for (id, shape, r) in [("RT1", Shape::Rotor, 74.0), ("MG1", Shape::Magnet, 48.0), ("BR1", Shape::Bearing, 18.0)] {
        if let Some(comp) = parts::index(id) {
            s.symbols.push(Symbol { comp, shape, a: c, b: c, rect: [c[0] - r, c[1] - r, c[0] + r, c[1] + r], pins: Vec::new() });
        }
    }
    // Hall-sensoren under magnetringen.
    if let Some(comp) = parts::index("H1") {
        let rect = [x + 560.0, y + 262.0, x + 620.0, y + 302.0];
        let pin = |net: Net, name: &str, at: P, side: Side| Pin { net, name: name.into(), at, side };
        s.symbols.push(Symbol { comp, shape: Shape::Hall, a: [rect[0], rect[1]], b: [rect[2], rect[3]], rect, pins: vec![pin(Net::HallSignal, "", [rect[0] - PIN, y + 282.0], Left), pin(Net::V12, "", [rect[2] + PIN, y + 274.0], Right), pin(Net::Gnd, "", [rect[2] + PIN, y + 292.0], Right)] });
        s.wire(Net::HallSignal, &[u[6], [u[6][0], y + 282.0], [rect[0] - PIN, y + 282.0]]);
        s.label(Net::V12, [rect[2] + PIN, y + 274.0], Right);
        s.wire(Net::Gnd, &[[rect[2] + PIN, y + 292.0], [rect[2] + PIN, y + 300.0]]);
        s.grounds.push([rect[2] + PIN, y + 300.0]);
    }
}

pub fn sheet() -> &'static Sheet {
    static SHEET: OnceLock<Sheet> = OnceLock::new();
    SHEET.get_or_init(build)
}

/// Symbolet for en komponent. En liten komponent uten eget symbol vises av
/// den i samme oppgave som er tegnet (`false`).
pub fn symbol_of(comp: usize) -> Option<(usize, bool)> {
    let s = sheet();
    if let Some(i) = s.symbols.iter().position(|s| s.comp == comp) {
        return Some((i, true));
    }
    let c = &parts::all()[comp];
    let task = |c: &parts::Comp| c.role.map(|r| std::mem::discriminant(&r));
    // Samme plass, så samme oppgave på samme nett, så bare samme oppgave.
    let like = |other: &parts::Comp, level: u8| {
        other.kind == c.kind
            && match level {
                0 => other.role == c.role && other.back == c.back,
                1 => task(other) == task(c) && other.nets.first() == c.nets.first(),
                _ => task(other) == task(c),
            }
    };
    (0..3).find_map(|level| s.symbols.iter().position(|s| like(&parts::all()[s.comp], level))).map(|i| (i, false))
}

/// Blokken et punkt ligger i.
pub fn block_at(p: P) -> Option<usize> {
    sheet().blocks.iter().position(|b| p[0] >= b.rect[0] && p[0] <= b.rect[2] && p[1] >= b.rect[1] && p[1] <= b.rect[3])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn hver_komponent_finnes_i_skjemaet() {
        for (i, c) in parts::all().iter().enumerate() {
            let found = symbol_of(i);
            assert!(found.is_some(), "{} mangler", c.id);
            if c.role.is_none() {
                assert!(found.unwrap().1, "{} har ikke eget symbol", c.id);
            }
        }
        let mut seen = HashSet::new();
        for s in &sheet().symbols {
            assert!(seen.insert(s.comp), "{} er tegnet to ganger", parts::all()[s.comp].id);
        }
    }

    #[test]
    fn symbolene_ligger_i_blokkene_og_overlapper_ikke() {
        let s = sheet();
        for (i, a) in s.blocks.iter().enumerate() {
            assert!(a.rect[2] <= SIZE[0] && a.rect[3] <= SIZE[1], "{}", (a.title)());
            for b in &s.blocks[i + 1..] {
                assert!(a.rect[2] <= b.rect[0] || b.rect[2] <= a.rect[0] || a.rect[3] <= b.rect[1] || b.rect[3] <= a.rect[1], "{} og {}", (a.title)(), (b.title)());
            }
        }
        let electric = |s: &&Symbol| !matches!(s.shape, Shape::Rotor | Shape::Magnet | Shape::Bearing);
        for (i, a) in s.symbols.iter().enumerate() {
            let id = |s: &Symbol| parts::all()[s.comp].id.clone();
            let mid = [(a.rect[0] + a.rect[2]) / 2.0, (a.rect[1] + a.rect[3]) / 2.0];
            let block = &s.blocks[block_at(mid).unwrap_or_else(|| panic!("{} er utenfor", id(a)))];
            assert!(a.rect[0] >= block.rect[0] && a.rect[2] <= block.rect[2] && a.rect[1] >= block.rect[1] && a.rect[3] <= block.rect[3], "{}", id(a));
            for b in s.symbols[i + 1..].iter().filter(electric) {
                if !electric(&a) {
                    continue;
                }
                let hit = a.rect[0] < b.rect[2] - 0.1 && b.rect[0] < a.rect[2] - 0.1 && a.rect[1] < b.rect[3] - 0.1 && b.rect[1] < a.rect[3] - 0.1;
                assert!(!hit, "{} og {}", id(a), id(b));
            }
        }
    }

    #[test]
    fn nettene_stemmer_med_komponentene() {
        let s = sheet();
        let mut ends: HashMap<[i64; 2], Net> = HashMap::new();
        let key = |p: P| [(p[0] * 10.0).round() as i64, (p[1] * 10.0).round() as i64];
        for w in &s.wires {
            assert!(w.pts.windows(2).all(|p| p[0][0] == p[1][0] || p[0][1] == p[1][1]), "{}: {:?}", w.net.name(), w.pts);
            for p in [w.pts[0], w.pts[w.pts.len() - 1]] {
                // To ledninger som møtes, er samme nett.
                assert_eq!(*ends.entry(key(p)).or_insert(w.net), w.net, "{p:?}");
            }
        }
        for sym in &s.symbols {
            let c = &parts::all()[sym.comp];
            for p in &sym.pins {
                assert!(c.nets.contains(&p.net), "{} har ikke {}", c.id, p.net.name());
                if let Some(net) = ends.get(&key(p.at)) {
                    assert_eq!(*net, p.net, "{} {}", c.id, p.name);
                }
            }
            if sym.pins.is_empty() && sym.a != sym.b {
                for p in [sym.a, sym.b] {
                    if let Some(net) = ends.get(&key(p)) {
                        assert!(c.nets.contains(net), "{} har ikke {}", c.id, net.name());
                    }
                }
            }
        }
        // Et nettnavn betyr at nettet fortsetter et annet sted.
        for l in &s.labels {
            let other = s.labels.iter().filter(|o| o.net == l.net).count() + s.symbols.iter().filter(|x| parts::all()[x.comp].nets.contains(&l.net)).count();
            assert!(other >= 2, "{}", l.net.name());
        }
    }
}
