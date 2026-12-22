//! Viftene i kortmodellen: hva som er lest, og hvor fort hjulene dreies.
//!
//! Turtallet leses per vifte ([`readings`]). Mangler det, brukes prosenten
//! som en illustrasjon, og den vises alltid som prosent, aldri som turtall.
//! Uten data står viftene.
//!
//! Hjulene dreies [`SLOWDOWN`] ganger saktere enn de ekte. Med 11 blader og
//! 30 bilder i sekundet ser et hjul ut til å gå baklengs fra omtrent 1,4
//! omdreininger i sekundet, og en ekte vifte gjør 15–50. Farten er
//! proporsjonal med turtallet, så to vifter med ulik fart ser ulike ut.

use rigg_core::model::GpuSample;
use rigg_core::{fmt, tr, trf};
use std::f32::consts::TAU;

/// Så mange ganger saktere enn ekte turtall modellen dreier.
pub const SLOWDOWN: f64 = 48.0;
/// Øverste fart, omdreininger i sekundet: under halve bladdelingen per bilde ved 30 bilder/s.
pub const MAX_RATE: f32 = 1.2;
/// Farten ved 100 % når turtallet ikke kan leses (illustrasjon).
const PERCENT_RATE: f64 = 1.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Fan {
    /// Lest turtall, o/min. 0 betyr at viften står, uansett prosent.
    Rpm(f64),
    /// Bare prosenten er lest.
    Percent(f64),
    #[default]
    Unknown,
}

impl Fan {
    /// Omdreininger i sekundet i modellen.
    pub fn rate(self) -> f32 {
        let rate = match self {
            Fan::Rpm(rpm) => rpm / 60.0 / SLOWDOWN,
            Fan::Percent(pct) => pct / 100.0 * PERCENT_RATE,
            Fan::Unknown => 0.0,
        };
        (rate as f32).min(MAX_RATE)
    }

    pub fn text(self) -> String {
        match self {
            Fan::Rpm(rpm) => trf!("{turtall} o/min", turtall = fmt::num(Some(rpm), 0)),
            Fan::Percent(pct) => fmt::pct(Some(pct), 0),
            Fan::Unknown => "–".into(),
        }
    }
}

/// De to viftene i modellen fra siste prøve for det valgte kortet.
pub fn readings(sample: Option<&GpuSample>) -> [Fan; 2] {
    let Some(s) = sample else { return [Fan::Unknown; 2] };
    let valid = |v: Option<f64>| v.filter(|v| v.is_finite() && *v >= 0.0);
    [0, 1].map(|i| {
        if let Some(rpm) = valid(s.fan_rpm.get(i).copied().flatten()) {
            Fan::Rpm(rpm)
        } else if let Some(pct) = valid(s.fans.get(i).copied().flatten()).or(valid(s.fan)) {
            Fan::Percent(pct.min(100.0))
        } else {
            Fan::Unknown
        }
    })
}

/// Linjen under kortet: turtallene når de er lest, ellers prosenten med
/// beskjed om at farten i modellen er en illustrasjon.
pub fn summary(fans: [Fan; 2]) -> String {
    match fans {
        [Fan::Unknown, Fan::Unknown] => tr!("Vifter: ingen data").into(),
        [a, b] => {
            let line = trf!("Vifte 1: {a} · Vifte 2: {b}", a = a.text(), b = b.text());
            if [a, b].iter().any(|f| matches!(f, Fan::Percent(_))) { format!("{line} {}", tr!("(illustrert fart)")) } else { line }
        }
    }
}

/// Farten og vinkelen til de to hjulene. Delt av 2D og 3D.
#[derive(Clone, Copy, Debug)]
pub struct Spin {
    pub target: [f32; 2],
    rate: [f32; 2],
    /// Radianer, voksende i dreieretningen.
    pub angle: [f32; 2],
}

impl Default for Spin {
    fn default() -> Self {
        Spin { target: [0.0; 2], rate: [0.0; 2], angle: [0.3, 1.9] }
    }
}

impl Spin {
    pub fn set(&mut self, fans: [Fan; 2]) {
        self.target = fans.map(Fan::rate);
    }

    /// `dt` sekunder videre. `moving = false` (redusert bevegelse) stanser
    /// hjulene med en gang. Gir `true` så lenge noe dreier.
    pub fn advance(&mut self, dt: f32, moving: bool) -> bool {
        if !moving {
            self.rate = [0.0; 2];
            return false;
        }
        for i in 0..2 {
            let t = self.target[i];
            self.rate[i] += (t - self.rate[i]) * (1.0 - (-dt / 0.7).exp());
            if (self.rate[i] - t).abs() < if t > 0.0 { 0.002 } else { 0.02 } {
                self.rate[i] = t;
            }
            self.angle[i] = (self.angle[i] + self.rate[i] * TAU * dt) % TAU;
        }
        self.turning()
    }

    /// Farten til det raskeste hjulet nå, omdreininger i sekundet.
    pub fn fastest(&self) -> f32 {
        self.rate[0].max(self.rate[1])
    }

    pub fn turning(&self) -> bool {
        self.rate.iter().chain(&self.target).any(|r| *r > 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(rpm: &[Option<f64>], pct: &[Option<f64>], fan: Option<f64>) -> GpuSample {
        GpuSample { fan_rpm: rpm.to_vec(), fans: pct.to_vec(), fan, ..Default::default() }
    }

    #[test]
    fn turtall_per_vifte_gaar_foran_prosent() {
        let r = readings(Some(&sample(&[Some(900.0), Some(1800.0)], &[Some(35.0), Some(35.0)], Some(35.0))));
        assert_eq!(r, [Fan::Rpm(900.0), Fan::Rpm(1800.0)]);
        assert!((r[1].rate() / r[0].rate() - 2.0).abs() < 1e-4);
        let mut s = Spin { angle: [0.0; 2], ..Default::default() };
        s.set(r);
        for _ in 0..600 {
            s.advance(1.0 / 60.0, true);
        }
        let before = s.angle;
        s.advance(0.1, true);
        let step = [0, 1].map(|i| (s.angle[i] - before[i]).rem_euclid(TAU));
        assert!((step[1] / step[0] - 2.0).abs() < 1e-2, "{step:?}");
    }

    #[test]
    fn maalt_null_staar_stille_selv_om_prosenten_er_over_null() {
        let r = readings(Some(&sample(&[Some(0.0), Some(1200.0)], &[Some(40.0), Some(40.0)], Some(40.0))));
        assert_eq!(r[0], Fan::Rpm(0.0));
        let mut s = Spin::default();
        let start = s.angle;
        s.set(r);
        s.advance(0.5, true);
        assert_eq!(s.angle[0], start[0]);
        assert_ne!(s.angle[1], start[1]);
    }

    #[test]
    fn uten_turtall_vises_prosent_og_aldri_turtall() {
        let r = readings(Some(&sample(&[None, Some(f64::NAN)], &[Some(30.0), None], Some(55.0))));
        assert_eq!(r, [Fan::Percent(30.0), Fan::Percent(55.0)]);
        assert!(!summary(r).contains("o/min"));
        assert_eq!(readings(Some(&sample(&[], &[], None))), [Fan::Unknown; 2]);
    }

    #[test]
    fn bortfall_lar_hjulene_gaa_ned_til_stillstand() {
        let mut s = Spin::default();
        s.set([Fan::Rpm(2000.0); 2]);
        for _ in 0..300 {
            s.advance(1.0 / 60.0, true);
        }
        s.set(readings(None));
        assert!(s.advance(1.0 / 60.0, true));
        let mut frames = 0;
        while s.advance(1.0 / 60.0, true) {
            frames += 1;
            assert!(frames < 600);
        }
        let still = s.angle;
        s.advance(0.1, true);
        assert_eq!(s.angle, still);
    }

    #[test]
    fn hjulene_ser_aldri_ut_til_aa_gaa_baklengs() {
        for f in [Fan::Rpm(12_000.0), Fan::Percent(100.0), Fan::Rpm(3300.0)] {
            // Under halve bladdelingen per bilde ved 30 bilder/s.
            assert!(f.rate() * super::super::layout::FAN.blades as f32 / 30.0 < 0.5, "{f:?}");
        }
    }

    #[test]
    fn redusert_bevegelse_stanser_med_en_gang() {
        let mut s = Spin::default();
        s.set([Fan::Rpm(1500.0); 2]);
        s.advance(0.1, true);
        let a = s.angle;
        assert!(!s.advance(0.1, false));
        assert_eq!(s.angle, a);
    }

    #[test]
    fn farten_folger_tiden_og_ikke_bildene() {
        let run = |fps: usize| {
            let mut s = Spin { angle: [0.0; 2], ..Default::default() };
            s.set([Fan::Rpm(600.0); 2]);
            s.rate = s.target;
            for _ in 0..fps {
                s.advance(1.0 / fps as f32, true);
            }
            s.angle[0]
        };
        assert!((run(30) - run(240)).abs() < 1e-2);
    }
}
