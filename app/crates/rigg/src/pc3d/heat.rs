//! Den termiske visningen: hvilke deler som har en målt temperatur, og fargen
//! den gir.
//!
//! Bare det appen faktisk måler, får farge: prosessoren, skjermkortet og hver
//! disk med temperatursensor. Alt annet er grått, så ingenting ser målt ut
//! uten å være det. I en åpnet komponent gjelder det samme: tallet hører til
//! brikken sensoren sitter i, ikke til delene rundt.

use super::{Comp, Sub, Target, disk_kind};

/// Fargene i skalaen: grader og sRGB, fra kjølig til varmt.
const STOPS: [(f64, [u8; 3]); 6] = [(25.0, [47, 111, 214]), (35.0, [34, 178, 214]), (45.0, [52, 176, 104]), (55.0, [196, 190, 60]), (65.0, [240, 152, 40]), (80.0, [220, 50, 44])];

/// Enden av skalaen (°C). Utenfor den står fargen stille.
pub const RANGE: (f64, f64) = (STOPS[0].0, STOPS[STOPS.len() - 1].0);

/// Gradene i forklaringen (°C): en rute for hver farge i skalaen.
pub const STEPS: [f64; 6] = [STOPS[0].0, STOPS[1].0, STOPS[2].0, STOPS[3].0, STOPS[4].0, STOPS[5].0];

/// Fargen for en temperatur, i sRGB 0–1.
pub fn color(t: f64) -> [f32; 3] {
    let at = |c: [u8; 3]| c.map(|v| f32::from(v) / 255.0);
    let t = if t.is_finite() { t.clamp(RANGE.0, RANGE.1) } else { RANGE.0 };
    let i = STOPS.iter().rposition(|s| s.0 <= t).unwrap_or(0).min(STOPS.len() - 2);
    let ((a, ca), (b, cb)) = (STOPS[i], STOPS[i + 1]);
    let k = ((t - a) / (b - a)) as f32;
    let (ca, cb) = (at(ca), at(cb));
    std::array::from_fn(|i| ca[i] + (cb[i] - ca[i]) * k)
}

/// Fargen på luften, fra kjølig inntak (0) til varm eksos (1). Den er
/// skjematisk og har derfor en annen skala enn de målte delene: rett fra blått
/// til oransje, uten grønt og gult imellom.
pub fn air(warm: f64) -> [f32; 3] {
    const A: [[f32; 3]; 3] = [[0.29, 0.62, 1.0], [0.80, 0.76, 0.80], [1.0, 0.47, 0.20]];
    let w = warm.clamp(0.0, 1.0) as f32 * 2.0;
    let i = (w as usize).min(1);
    let k = w - i as f32;
    std::array::from_fn(|c| A[i][c] + (A[i + 1][c] - A[i][c]) * k)
}

/// Delen som er målt når `t` vises. Prosessoren og M.2-diskene sitter også på
/// det åpnede hovedkortet; `nth` er nummeret på disken der.
pub fn sensor(t: Target, nth: usize) -> Target {
    match (t.comp, t.sub) {
        (Comp::Board, Some(Sub::BrdCpu)) => Comp::Cpu.into(),
        (Comp::Board, Some(Sub::BrdNvme)) => Target::new(Comp::Nvme, nth as u8),
        _ => t,
    }
}

/// De siste målte temperaturene (°C). `None` der ingen sensor svarer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heat {
    pub cpu: Option<f64>,
    pub gpu: Option<f64>,
    /// NVMe, SSD og harddisk, i samme rekkefølge som i modellen.
    pub disks: [Vec<Option<f64>>; 3],
}

impl Heat {
    /// Temperaturen som er målt i akkurat denne delen.
    pub fn of(&self, t: Target) -> Option<f64> {
        let v = match (t.comp, t.sub) {
            (Comp::Cpu, None | Some(Sub::CpuDie | Sub::CpuCcd | Sub::CpuCache)) => self.cpu,
            (Comp::Gpu, None | Some(Sub::GpuDie)) => self.gpu,
            (c, _) => self.disks[disk_kind(c)?].get(usize::from(t.unit)).copied().flatten(),
        };
        v.filter(|v| v.is_finite())
    }

    /// Avrundet til hele grader: mindre endringer synes ikke, og skal ikke
    /// tegne noe på nytt.
    pub fn rounded(mut self) -> Heat {
        let r = |v: &mut Option<f64>| *v = v.filter(|v| v.is_finite()).map(f64::round);
        r(&mut self.cpu);
        r(&mut self.gpu);
        self.disks.iter_mut().flatten().for_each(r);
        self
    }
}

/// Luminansen til en sRGB-farge, presset sammen til en rolig grå.
pub fn grey(c: [f64; 3]) -> f64 {
    let y = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
    0.10 + y * 0.42
}

/// En farge i en del med målt temperatur: varmefargen, med lyst og mørkt fra
/// delen selv, så skrift og detaljer står igjen.
pub fn tint(c: [f64; 3], heat: [f32; 3]) -> [f64; 3] {
    let y = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
    let (k, w) = (0.42 + 0.58 * (y * 2.2).min(1.0), ((y - 0.6) / 0.4).clamp(0.0, 1.0) * 0.75);
    std::array::from_fn(|i| {
        let v = f64::from(heat[i]) * k;
        v + (1.0 - v) * w
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hue(c: [f32; 3]) -> f32 {
        let (hi, lo) = (c.iter().copied().fold(0.0, f32::max), c.iter().copied().fold(1.0, f32::min));
        let d = (hi - lo).max(1e-6);
        let h = if hi == c[0] {
            (c[1] - c[2]) / d
        } else if hi == c[1] {
            2.0 + (c[2] - c[0]) / d
        } else {
            4.0 + (c[0] - c[1]) / d
        };
        (h * 60.0).rem_euclid(360.0)
    }

    #[test]
    fn skalaen_gaar_fra_blaatt_via_groent_til_roedt() {
        let ranges = [(25.0, 200.0, 240.0), (35.0, 180.0, 205.0), (45.0, 120.0, 160.0), (65.0, 25.0, 45.0), (80.0, 0.0, 10.0)];
        for (t, lo, hi) in ranges {
            let h = hue(color(t));
            assert!((lo..=hi).contains(&h), "{t} °C har fargetonen {h}");
        }
        // Tonen går bare én vei, så en varmere del aldri ser kjøligere ut.
        let mut last = 360.0;
        for i in 0..=110 {
            let h = hue(color(25.0 + f64::from(i) * 0.5));
            assert!(h <= last + 0.01, "tonen snur ved {} °C", 25.0 + f64::from(i) * 0.5);
            last = h;
        }
    }

    #[test]
    fn skalaen_staar_stille_utenfor_endene_og_taaler_ugyldige_tall() {
        assert_eq!(color(-10.0), color(25.0));
        assert_eq!(color(110.0), color(80.0));
        for t in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(color(t).iter().all(|v| (0.0..=1.0).contains(v)));
        }
    }

    #[test]
    fn bare_maalte_deler_har_temperatur() {
        let h = Heat { cpu: Some(54.0), gpu: Some(61.0), disks: [vec![Some(41.0)], vec![None], vec![Some(33.0), Some(f64::NAN)]] };
        assert_eq!(h.of(Comp::Cpu.into()), Some(54.0));
        assert_eq!(h.of(Comp::Gpu.into()), Some(61.0));
        assert_eq!(h.of(Target::new(Comp::Nvme, 0)), Some(41.0));
        assert_eq!(h.of(Target::new(Comp::Ssd, 0)), None, "disken har ingen sensor");
        assert_eq!(h.of(Target::new(Comp::Hdd, 1)), None, "et ugyldig tall er ikke en måling");
        assert_eq!(h.of(Target::new(Comp::Hdd, 5)), None);
        for c in super::super::parts::COMPS {
            if !matches!(c, Comp::Cpu | Comp::Gpu | Comp::Nvme | Comp::Ssd | Comp::Hdd) {
                assert_eq!(h.of(c.into()), None, "{c:?} har ingen sensor");
            }
        }
        assert_eq!(Heat::default().of(Comp::Cpu.into()), None);
    }

    #[test]
    fn i_en_aapnet_komponent_hoerer_tallet_til_brikken() {
        let h = Heat { cpu: Some(54.0), gpu: Some(61.0), disks: [vec![Some(41.0)], vec![], vec![]] };
        let at = |c: Comp, s: Sub| h.of(Target::from(c).with(s));
        assert_eq!(at(Comp::Gpu, Sub::GpuDie), Some(61.0));
        assert_eq!(at(Comp::Gpu, Sub::GpuMem), None);
        assert_eq!(at(Comp::Cpu, Sub::CpuCcd), Some(54.0));
        assert_eq!(at(Comp::Cpu, Sub::CpuSubstrate), None);
        assert_eq!(at(Comp::Psu, Sub::PsuBulk), None);
        // På det åpnede hovedkortet er prosessoren og disken de samme delene.
        let brd = |s: Sub, n: usize| h.of(sensor(Target::from(Comp::Board).with(s), n));
        assert_eq!((brd(Sub::BrdCpu, 0), brd(Sub::BrdNvme, 0)), (Some(54.0), Some(41.0)));
        assert_eq!((brd(Sub::BrdNvme, 1), brd(Sub::BrdSocket, 0), brd(Sub::PchDie, 0)), (None, None, None));
    }

    #[test]
    fn graatt_er_fargeloest_og_varme_beholder_lyst_og_moerkt() {
        assert!(grey([1.0; 3]) < 0.6, "umålte deler er dempet");
        assert!(grey([0.0; 3]) > 0.05);
        let (dark, light) = (tint([0.1; 3], [1.0, 0.5, 0.1]), tint([1.0; 3], [1.0, 0.5, 0.1]));
        assert!(dark.iter().zip(light).all(|(a, b)| *a < b));
    }

    #[test]
    fn luften_gaar_fra_blaatt_til_oransje() {
        let (a, b) = (air(0.0), air(1.0));
        assert!(a[2] > a[0] && b[0] > b[2]);
        assert_eq!(air(-1.0), a);
        assert_eq!(air(2.0), b);
    }
}
