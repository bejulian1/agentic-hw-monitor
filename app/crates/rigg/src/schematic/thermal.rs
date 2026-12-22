//! Fargeskalaen i det termiske laget: én felles skala i °C, fra kjølig blå
//! over grønn og gul til rød. Bare målte temperaturer får farge; `None` er
//! nøytral grå hos den som tegner.

/// Farge som (r, g, b) i 0–1.
pub type Rgb = [f32; 3];

/// Skalaens ender i °C.
pub const MIN: f64 = 25.0;
pub const MAX: f64 = 95.0;

/// Hvor hver av de fem temafargene ligger, °C: blå, blågrønn, grønn, gul, rød.
pub const STOPS: [f64; 5] = [25.0, 38.0, 50.0, 70.0, 90.0];

/// Fargen for en målt temperatur. `None` uten måling.
pub fn heat(temp: Option<f64>, colors: &[Rgb; 5]) -> Option<Rgb> {
    let t = temp.filter(|t| t.is_finite())?;
    if t <= STOPS[0] {
        return Some(colors[0]);
    }
    for i in 1..STOPS.len() {
        if t <= STOPS[i] {
            let f = ((t - STOPS[i - 1]) / (STOPS[i] - STOPS[i - 1])) as f32;
            let (a, b) = (colors[i - 1], colors[i]);
            return Some([a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f]);
        }
    }
    Some(colors[4])
}

/// Plassen på skalaen, 0–1.
pub fn position(temp: f64) -> f64 {
    ((temp - MIN) / (MAX - MIN)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: [Rgb; 5] = [[0.0, 0.0, 1.0], [0.0, 0.5, 0.5], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, 0.0, 0.0]];

    #[test]
    fn bare_målte_temperaturer_får_farge() {
        assert_eq!(heat(None, &C), None);
        assert_eq!(heat(Some(f64::NAN), &C), None);
        assert_eq!(heat(Some(-5.0), &C), Some(C[0]));
        assert_eq!(heat(Some(120.0), &C), Some(C[4]));
    }

    #[test]
    fn stoppene_treffer_og_mellom_blandes() {
        for (t, c) in STOPS.iter().zip(C) {
            assert_eq!(heat(Some(*t), &C), Some(c));
        }
        assert_eq!(heat(Some(80.0), &C), Some([1.0, 0.5, 0.0]), "oransje midt mellom gul og rød");
        // Rødt øker aldri nedover igjen når det blir varmere enn grønt.
        let mut last = 0.0;
        for t in 50..=95 {
            let r = heat(Some(t as f64), &C).unwrap()[0];
            assert!(r >= last);
            last = r;
        }
    }

    #[test]
    fn plassen_på_skalaen() {
        assert_eq!(position(MIN), 0.0);
        assert_eq!(position(MAX), 1.0);
        assert_eq!(position(60.0), 0.5);
        assert_eq!(position(200.0), 1.0);
    }
}
