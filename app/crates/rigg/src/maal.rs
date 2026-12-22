//! Tellere for tegning og løkker, til målingene (`RIGG_PLAN=ytelse`,
//! `scripts/maal-3d.sh`) og testene. Et tall øker for hvert bilde en flate
//! faktisk tegner, så en skjult side kan bevises å stå stille.

use std::cell::{Cell, RefCell};
use std::time::Instant;

thread_local! {
    static COUNTS: RefCell<Vec<(&'static str, u64)>> = const { RefCell::new(Vec::new()) };
    /// Første 3D-bilde etter forrige merke: hvor lenge retur til siden tok.
    static MARK: Cell<Option<Instant>> = const { Cell::new(None) };
    static FIRST: Cell<Option<f64>> = const { Cell::new(None) };
}

/// `what` ble tegnet, eller løkka til siden gikk ett steg.
pub fn count(what: &'static str) {
    COUNTS.with_borrow_mut(|c| match c.iter_mut().find(|v| v.0 == what) {
        Some(v) => v.1 += 1,
        None => c.push((what, 1)),
    });
    if what.starts_with("3d-") && FIRST.get().is_none() {
        FIRST.set(MARK.get().map(|t| t.elapsed().as_secs_f64() * 1000.0));
    }
}

/// Hvor lang tid noe tok sist (hele millisekunder): `bygg` i en egen tråd og
/// `opplasting` på hovedtråden.
pub fn took(what: &'static str, since: Instant) {
    let ms = since.elapsed().as_millis() as u64;
    COUNTS.with_borrow_mut(|c| match c.iter_mut().find(|v| v.0 == what) {
        Some(v) => v.1 = ms,
        None => c.push((what, ms)),
    });
}

pub fn total(what: &str) -> u64 {
    COUNTS.with_borrow(|c| c.iter().find(|v| v.0 == what).map_or(0, |v| v.1))
}

/// Skriver tellerne og prosessortiden med veggklokka, og starter en ny måling.
pub fn mark(name: &str) {
    // SAFETY: gyldig peker til en lokal rusage.
    let cpu = unsafe {
        let mut u: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut u);
        let ms = |t: libc::timeval| t.tv_sec as f64 * 1e3 + t.tv_usec as f64 / 1e3;
        ms(u.ru_utime) + ms(u.ru_stime)
    };
    let counts: Vec<String> = COUNTS.with_borrow(|c| c.iter().map(|(k, v)| format!("{k}={v}")).collect());
    let first = FIRST.get().map_or("-".into(), |v| format!("{v:.0}"));
    eprintln!("YTELSE t={} cpu={cpu:.1} forste={first} fase={name} {}", crate::timing::wall_ns() / 1_000_000, counts.join(" "));
    MARK.set(Some(Instant::now()));
    FIRST.set(None);
}
