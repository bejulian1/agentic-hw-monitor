//! Det andre etikettatlaset: ett merke per disk, med modellnavnet og
//! størrelsen maskinen oppgir, og påskriften på smådelene inni komponentene.

use super::textures::{ATLAS, Image, Rng, SANS, Tex, fill_rect, finish, fit_text, hex, hexa, ring, surface, text};
use super::{Comp, DiskLabel, Labels};
use crate::lys3d::mesh::UvRect;
use gtk::cairo::Context;

/// Flest disker av hver type med eget merke.
const MAX: [u8; 3] = [4, 6, 6];

fn uv([x, y, w, h]: [f64; 4]) -> UvRect {
    [((x + 1.0) / ATLAS) as f32, (1.0 - (y + h - 1.0) / ATLAS) as f32, ((x + w - 1.0) / ATLAS) as f32, (1.0 - (y + 1.0) / ATLAS) as f32]
}

fn disk_region(kind: Comp, i: u8) -> [f64; 4] {
    let k = |m: usize| f64::from(i.min(MAX[m] - 1));
    match kind {
        Comp::Nvme => [k(0) * 424.0, 746.0, 420.0, 139.0],
        Comp::Ssd => [k(1) * 304.0, 322.0, 300.0, 420.0],
        _ => [k(2) * 340.0, 0.0, 336.0, 260.0],
    }
}

fn side_region(i: u8) -> [f64; 4] {
    [f64::from(i.min(MAX[2] - 1)) * 340.0, 264.0, 336.0, 53.0]
}

/// Merket på disk `i` av sin type. Disker det ikke er plass til i modellen,
/// har ikke noe.
pub fn disk_uv(kind: Comp, i: u8) -> Option<UvRect> {
    let k = super::disk_kind(kind)?;
    (i < MAX[k]).then(|| uv(disk_region(kind, i)))
}

/// Merket på langsiden av harddisk `i`.
pub fn side_uv(i: u8) -> UvRect {
    uv(side_region(i))
}

/// Påskrift på en smådel: navn, plass, bunn- og blekkfarge og to linjer tekst.
type Mark = (&'static str, [f64; 4], u32, u32, &'static str, &'static str);

const MARKS: [Mark; 20] = [
    ("can400", [0.0, 890.0, 240.0, 300.0], 0x191b22, 0xd9dcdf, "400 V", "105 °C"),
    ("canlow", [246.0, 890.0, 160.0, 200.0], 0x191b22, 0xd9dcdf, "16 V", "105 °C"),
    ("pq32", [412.0, 890.0, 240.0, 160.0], 0x2b2c2f, 0xe6e8ea, "PQ-32", "PRI / SEC"),
    ("stby", [658.0, 890.0, 160.0, 120.0], 0xcfa52e, 0x26282b, "5VSB", ""),
    ("dram", [824.0, 890.0, 180.0, 200.0], 0x17181a, 0xb9bdc2, "DRAM", "x8"),
    ("gddr", [1010.0, 890.0, 180.0, 200.0], 0x17181a, 0xb9bdc2, "GDDR", "x32"),
    ("nand", [1196.0, 890.0, 200.0, 270.0], 0x17181a, 0xb9bdc2, "NAND", "FLASH"),
    ("ctrl", [1402.0, 890.0, 200.0, 200.0], 0x1b1c1f, 0xcdd1d5, "SSD", "CTRL"),
    ("hddctrl", [1608.0, 890.0, 200.0, 200.0], 0x1b1c1f, 0xcdd1d5, "HDD", "SoC"),
    ("cache", [1814.0, 890.0, 180.0, 200.0], 0x17181a, 0xb9bdc2, "DRAM", "CACHE"),
    ("spd", [0.0, 1196.0, 120.0, 90.0], 0x17181a, 0xb9bdc2, "SPD", ""),
    ("pwm", [126.0, 1196.0, 120.0, 120.0], 0x17181a, 0xb9bdc2, "PWM", ""),
    ("fet", [252.0, 1196.0, 120.0, 120.0], 0x17181a, 0xa9aeb4, "DrMOS", ""),
    ("r22", [378.0, 1196.0, 100.0, 100.0], 0x3b3d41, 0xc9ccd0, "R22", ""),
    ("x2", [484.0, 1196.0, 200.0, 90.0], 0x9a9da1, 0x26282b, "X2 MKP", "275 V~"),
    ("pmic", [690.0, 1196.0, 120.0, 120.0], 0x17181a, 0xa9aeb4, "PMIC", ""),
    ("pch", [816.0, 1196.0, 200.0, 200.0], 0x6d7488, 0xe6e8ea, "PCH", ""),
    ("smooth", [1022.0, 1196.0, 120.0, 120.0], 0x17181a, 0xa9aeb4, "SMOOTH", ""),
    ("5v", [1148.0, 1196.0, 120.0, 90.0], 0x4a3520, 0xe6e8ea, "5V  3.3V", ""),
    ("bios", [1274.0, 1196.0, 120.0, 90.0], 0x17181a, 0xb9bdc2, "BIOS", ""),
];

pub fn mark_uv(name: &str) -> UvRect {
    MARKS.iter().find(|m| m.0 == name).map_or([0.0; 4], |m| uv(m.1))
}

/// Merkene tegnes likt i 2D: farge på flaten, farge på teksten og linjene.
pub fn mark(name: &str) -> Option<(u32, u32, &'static str, &'static str)> {
    MARKS.iter().find(|m| m.0 == name).map(|m| (m.2, m.3, m.4, m.5))
}

/// Modellnavnet kortet ned: det siste leddet etter bindestrek i et
/// Seagate-nummer er en variant og tar bare plass.
pub fn short_model(m: &str) -> String {
    let m = m.trim();
    let one = !m.contains(' ');
    match m.split_once('-') {
        Some((a, _)) if one && a.len() >= 8 => a.to_string(),
        _ => m.to_string(),
    }
}

pub fn atlas(l: &Labels) -> Option<Image> {
    let (s, cr) = surface(ATLAS as i32, ATLAS as i32)?;
    let at = |[x, y, w, h]: [f64; 4], f: &dyn Fn(&Context, f64, f64)| {
        let _ = cr.save();
        cr.rectangle(x, y, w, h);
        cr.clip();
        cr.translate(x, y);
        f(&cr, w, h);
        let _ = cr.restore();
    };
    let none = DiskLabel::default();
    let of = |k: usize, i: u8| l.disks[k].get(i as usize).unwrap_or(&none);
    for i in 0..MAX[0] {
        let d = of(0, i);
        at(disk_region(Comp::Nvme, i), &|cr, w, h| nvme_tag(cr, w, h, d, i));
    }
    for i in 0..MAX[1] {
        let d = of(1, i);
        at(disk_region(Comp::Ssd, i), &|cr, w, h| ssd_tag(cr, w, h, d));
    }
    for i in 0..MAX[2] {
        let d = of(2, i);
        at(disk_region(Comp::Hdd, i), &|cr, w, h| hdd_tag(cr, w, h, d, i));
        at(side_region(i), &|cr, w, h| {
            bg(cr, w, h, 0xe9eaec);
            hex(cr, 0x23262a);
            fill_rect(cr, 0.0, 0.0, 10.0, h);
            let left = if d.model.is_empty() { "HDD" } else { d.model.as_str() };
            let size = fit_text(cr, left, w - 116.0, 30.0, true);
            text(cr, left, 22.0, h / 2.0, size, SANS, true, 0.0);
            let right = if d.size.is_empty() { "3.5\"" } else { d.size.as_str() };
            text(cr, right, w - 10.0, h / 2.0, 26.0, SANS, false, 1.0);
        });
    }
    for (_, r, back, ink, a, b) in MARKS {
        at(r, &|cr, w, h| {
            bg(cr, w, h, back);
            hex(cr, ink);
            let y = if b.is_empty() { h / 2.0 } else { h * 0.4 };
            let size = fit_text(cr, a, w * 0.82, h * 0.34, true);
            text(cr, a, w / 2.0, y, size, SANS, true, 0.5);
            if !b.is_empty() {
                hexa(cr, ink, 0.75);
                let size = fit_text(cr, b, w * 0.7, h * 0.17, false);
                text(cr, b, w / 2.0, h * 0.68, size, SANS, false, 0.5);
            }
        });
    }
    finish(Tex::Tags, s, cr)
}

fn bg(cr: &Context, w: f64, h: f64, c: u32) {
    hex(cr, c);
    fill_rect(cr, 0.0, 0.0, w, h);
}

fn bars(cr: &Context, x0: f64, x1: f64, y: f64, h: f64, seed: u32) {
    let mut rng = Rng(seed);
    let mut x = x0;
    while x < x1 {
        let bw = 2.0 + (rng.next() * 3.0).floor() * 2.0;
        fill_rect(cr, x, y, bw.min(x1 - x), h);
        x += bw + 2.0 + (rng.next() * 2.0).floor() * 2.0;
    }
}

fn hdd_tag(cr: &Context, w: f64, h: f64, d: &DiskLabel, i: u8) {
    bg(cr, w, h, 0xe9eaec);
    hex(cr, 0x23262a);
    fill_rect(cr, 0.0, 0.0, w, 50.0);
    hex(cr, 0xf2f4f6);
    text(cr, "HDD", 16.0, 26.0, 34.0, SANS, true, 0.0);
    text(cr, "3.5\"", w - 14.0, 26.0, 26.0, SANS, false, 1.0);
    hex(cr, 0x23262a);
    if d.model.is_empty() {
        hexa(cr, 0x23262a, 0.7);
        for k in 0..5 {
            fill_rect(cr, 16.0, 74.0 + 14.0 * f64::from(k), 130.0 - f64::from(k * 23 % 50), 4.0);
        }
    } else {
        let size = fit_text(cr, &d.model, w - 32.0, 38.0, true);
        text(cr, &d.model, 16.0, 80.0, size, SANS, true, 0.0);
        text(cr, &d.size, 16.0, 124.0, 34.0, SANS, false, 0.0);
    }
    hexa(cr, 0x23262a, 0.9);
    bars(cr, 16.0, w - 120.0, h - 84.0, 58.0, 9 + u32::from(i));
    ring(cr, w - 62.0, h - 62.0, 42.0, 3.0);
    ring(cr, w - 62.0, h - 62.0, 11.0, 3.0);
}

fn ssd_tag(cr: &Context, w: f64, h: f64, d: &DiskLabel) {
    bg(cr, w, h, 0x1a1d21);
    hex(cr, 0x4e8df0);
    fill_rect(cr, 0.0, h - 86.0, w, 10.0);
    hex(cr, 0xf2f4f6);
    text(cr, "SSD", 26.0, 74.0, 80.0, SANS, true, 0.0);
    text(cr, "2.5\" SATA", 28.0, 140.0, 32.0, SANS, false, 0.0);
    if !d.model.is_empty() {
        let (a, b) = super::textures::two_lines(&d.model, 14);
        let mut y = 206.0;
        for t in [a, b] {
            if !t.is_empty() {
                let size = fit_text(cr, &t, w - 52.0, 34.0, true);
                text(cr, &t, 28.0, y, size, SANS, true, 0.0);
                y += 40.0;
            }
        }
        text(cr, &d.size, 28.0, h - 38.0, 40.0, SANS, true, 0.0);
    }
}

fn nvme_tag(cr: &Context, w: f64, h: f64, d: &DiskLabel, i: u8) {
    bg(cr, w, h, 0x17191c);
    hex(cr, 0x4e8df0);
    fill_rect(cr, 0.0, 0.0, w, 8.0);
    hex(cr, 0xf2f4f6);
    if d.model.is_empty() {
        text(cr, "NVMe", 18.0, h / 2.0 - 8.0, 60.0, SANS, true, 0.0);
        text(cr, "M.2 PCIe SSD", 20.0, h - 26.0, 24.0, SANS, false, 0.0);
    } else {
        let size = fit_text(cr, &d.model, w - 36.0, 44.0, true);
        text(cr, &d.model, 18.0, 46.0, size, SANS, true, 0.0);
        text(cr, "NVMe", 20.0, h - 36.0, 32.0, SANS, false, 0.0);
        text(cr, &d.size, 128.0, h - 36.0, 32.0, SANS, true, 0.0);
    }
    hexa(cr, 0xf2f4f6, 0.6);
    bars(cr, w - 130.0, w - 18.0, h - 58.0, 42.0, 31 + u32::from(i));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merkene_ligger_i_atlaset_uten_overlapp() {
        let mut all: Vec<(String, [f64; 4])> = MARKS.iter().map(|m| (m.0.to_string(), m.1)).collect();
        for (k, n) in [(Comp::Nvme, MAX[0]), (Comp::Ssd, MAX[1]), (Comp::Hdd, MAX[2])] {
            all.extend((0..n).map(|i| (format!("{k:?} {i}"), disk_region(k, i))));
        }
        all.extend((0..MAX[2]).map(|i| (format!("side {i}"), side_region(i))));
        for (i, (a, [x, y, w, h])) in all.iter().enumerate() {
            assert!(x + w <= ATLAS && y + h <= ATLAS, "{a}");
            for (b, [p, q, r, s]) in &all[i + 1..] {
                assert!(x + w <= *p || p + r <= *x || y + h <= *q || q + s <= *y, "{a} og {b}");
            }
        }
        let room = crate::pc3d::layout::disk_room(crate::pc3d::layout::Form::Atx);
        assert_eq!(room, MAX.map(usize::from), "ett merke per plass");
    }

    #[test]
    fn modellnavnet_kortes_bare_naar_det_er_et_varenummer() {
        assert_eq!(short_model("ST2000DM008-2FR102"), "ST2000DM008");
        assert_eq!(short_model("Samsung SSD 870 QVO 1TB"), "Samsung SSD 870 QVO 1TB");
        assert_eq!(short_model("WD-X"), "WD-X");
        assert_eq!(short_model("  "), "");
    }
}
