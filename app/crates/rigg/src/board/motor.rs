//! Viftemotoren: en illustrert børsteløs trefasemotor med seks viklede
//! poler, magnetring og et lite driverkort. Målene (mm) har sentrum i
//! akselen og z = 0 på driverkortets komponentside.

use super::parts::{Comp, Kind, Net};
use std::f64::consts::TAU;

/// Driverkortet: indre og ytre radius og tykkelse.
pub const PCB_R: (f64, f64) = (5.2, 20.5);
pub const PCB_T: f64 = 1.0;
pub const POLES: usize = 6;
/// Viklingen på en pol: radius fra og til, bredde på tvers, og z fra og til.
pub const COIL_R: (f64, f64) = (8.0, 13.6);
pub const COIL_W: f64 = 5.2;
pub const COIL_Z: (f64, f64) = (2.0, 12.0);
pub const TOOTH_R: f64 = 16.6;
pub const MAGNET_R: (f64, f64) = (17.6, 20.2);
pub const CUP_R: f64 = 21.6;
pub const HUB_Z: (f64, f64) = (1.4, 15.0);
pub const HOUSING_R: f64 = 4.4;
pub const BASE_Z: (f64, f64) = (-5.2, -3.6);

pub const DRIVER: (f64, f64, f64) = (0.0, -13.6, 4.0);
pub const HALL: (f64, f64) = (10.2, 15.4);
/// Loddepunktene til de fire ledningene: GND, 12 V, turtall og PWM.
pub const WIRES: [(f64, &str); 4] = [(-3.6, "GND"), (-1.2, "12V"), (1.2, "TACH"), (3.6, "PWM")];
pub const WIRE_Y: f64 = 15.6;
/// Keramiske kondensatorer på driverkortet.
pub const CAPS: [(f64, f64); 3] = [(-6.2, -13.4), (-6.2, -15.6), (6.4, -14.4)];

/// Vinkelen til pol `i` (radianer).
pub fn pole_angle(i: usize) -> f64 {
    TAU / 4.0 + i as f64 / POLES as f64 * TAU
}

/// Fasen (1–3) og nummeret (1–2) til pol `i`: U, V, W, U, V, W.
pub fn pole_name(i: usize) -> String {
    format!("L{}{}", ["U", "V", "W"][i % 3], i / 3 + 1)
}

pub(super) fn depth(c: &Comp) -> (f64, f64) {
    match c.kind {
        Kind::Winding => COIL_Z,
        Kind::Magnet => (COIL_Z.0, COIL_Z.1 + 0.4),
        Kind::Bearing => (BASE_Z.0, COIL_Z.1 + 0.6),
        Kind::Rotor => HUB_Z,
        _ => (0.0, c.z),
    }
}

pub(super) fn comps() -> Vec<Comp> {
    let mut v = Vec::new();
    let mut add = |id: String, kind: Kind, r: [f64; 5], value: &'static str, nets: Vec<Net>| {
        v.push(Comp { id, kind, x: r[0], y: r[1], w: r[2], h: r[3], z: r[4], back: false, value, nets, role: None, motor: true });
    };
    add("U20".into(), Kind::MotorDriver, [DRIVER.0, DRIVER.1, DRIVER.2, DRIVER.2, 0.9], "3-PH", vec![Net::V12, Net::FanPwm, Net::FanTach, Net::HallSignal, Net::Phase(1), Net::Phase(2), Net::Phase(3), Net::Gnd]);
    add("H1".into(), Kind::Hall, [HALL.0, HALL.1, 2.9, 1.6, 1.0], "Hall", vec![Net::HallSignal, Net::V12, Net::Gnd]);
    let (sin, cos) = (pole_angle(1).sin().abs(), pole_angle(1).cos().abs());
    for i in 0..POLES {
        let a = pole_angle(i);
        let r = (COIL_R.0 + COIL_R.1) / 2.0;
        let length = COIL_R.1 - COIL_R.0;
        // Aksejustert ramme rundt den dreide viklingen.
        let (w, h) = if i % 3 == 0 { (COIL_W + 1.0, length) } else { (length * cos + COIL_W * sin, length * sin + COIL_W * cos) };
        add(pole_name(i), Kind::Winding, [a.cos() * r, a.sin() * r, w, h, COIL_Z.1], "", vec![Net::Phase((i % 3) as u8 + 1), Net::Star]);
    }
    add("MG1".into(), Kind::Magnet, [0.0, 0.0, MAGNET_R.1 * 2.0, MAGNET_R.1 * 2.0, COIL_Z.1], "", vec![]);
    add("BR1".into(), Kind::Bearing, [0.0, 0.0, HOUSING_R * 2.0, HOUSING_R * 2.0, COIL_Z.1], "", vec![]);
    add("RT1".into(), Kind::Rotor, [0.0, 0.0, crate::lys3d::layout::FAN.r_rotor * 2.0, crate::lys3d::layout::FAN.r_rotor * 2.0, HUB_Z.1], "", vec![]);
    add("J20".into(), Kind::Header, [0.0, WIRE_Y, 9.4, 1.8, 0.3], "4-pin PWM", vec![Net::V12, Net::FanPwm, Net::FanTach, Net::Gnd]);
    for (i, (x, y)) in CAPS.into_iter().enumerate() {
        add(format!("MC{}", i + 1), Kind::Mlcc, [x, y, 1.7, 0.9, 0.6], if i == 0 { "10 µF" } else { "100 nF" }, vec![Net::V12, Net::Gnd]);
    }
    v
}
