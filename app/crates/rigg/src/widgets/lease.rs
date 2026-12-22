//! Hvor lenge en side beholder tunge ressurser etter at ingen ser den.
//!
//! Hver av 3D-sidene har en [`Lease`]. Er siden synlig, holder den ressursene
//! ([`Lease::hold`]). Ellers slippes de når fristen er ute ([`Lease::later`]),
//! eller med en gang en annen side trenger grafikkortet. Da ligger det aldri
//! mer enn én 3D-visning i grafikkminnet.

use gtk::glib;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

/// Etter et sidebytte: et raskt kikk på en annen side koster ingenting.
pub const PAGE: Duration = Duration::from_secs(3);
/// Vinduet er minimert, dekket eller på et annet arbeidsområde.
pub const WINDOW: Duration = Duration::from_secs(10);
/// Bilder i vanlig minne (2D).
pub const FLAT: Duration = Duration::from_secs(30);

pub struct Lease {
    release: Box<dyn Fn()>,
    /// Fristen som løper, og om det er grafikkminne som venter.
    timer: RefCell<Option<(glib::SourceId, Instant)>>,
    gpu: Cell<bool>,
}

thread_local! {
    static ALL: RefCell<Vec<Weak<Lease>>> = const { RefCell::new(Vec::new()) };
}

impl Lease {
    /// `release` slipper ressursene. Den kan kalles flere ganger på rad.
    pub fn new(release: impl Fn() + 'static) -> Rc<Lease> {
        let l = Rc::new(Lease { release: Box::new(release), timer: RefCell::new(None), gpu: Cell::new(false) });
        ALL.with_borrow_mut(|a| {
            a.retain(|w| w.strong_count() > 0);
            a.push(Rc::downgrade(&l));
        });
        l
    }

    fn stop(&self) -> bool {
        self.timer.borrow_mut().take().map(|(id, _)| id.remove()).is_some()
    }

    /// Ressursene er i bruk. Med `gpu` slipper de andre sidene sitt nå.
    pub fn hold(self: &Rc<Self>, gpu: bool) {
        self.stop();
        if !gpu {
            return;
        }
        // En kopi, så `release` kan røre leiene uten at listen er låst.
        let others: Vec<Rc<Lease>> = ALL.with_borrow(|a| a.iter().filter_map(Weak::upgrade).filter(|l| !Rc::ptr_eq(l, self)).collect());
        for l in others {
            if l.gpu.get() && l.stop() {
                (l.release)();
            }
        }
    }

    /// Ingen ser siden. En frist som alt løper, forlenges ikke, men en kortere
    /// tar over.
    pub fn later(self: &Rc<Self>, after: Duration, gpu: bool) {
        self.gpu.set(gpu);
        let end = Instant::now() + after;
        if self.timer.borrow().as_ref().is_some_and(|(_, at)| *at <= end) {
            return;
        }
        self.stop();
        let w = Rc::downgrade(self);
        let id = glib::timeout_add_local_once(after, move || {
            if let Some(l) = w.upgrade() {
                l.timer.borrow_mut().take();
                (l.release)();
            }
        });
        *self.timer.borrow_mut() = Some((id, end));
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted() -> (Rc<Lease>, Rc<Cell<u32>>) {
        let n: Rc<Cell<u32>> = Rc::default();
        let c = n.clone();
        (Lease::new(move || c.set(c.get() + 1)), n)
    }

    /// Fristene ligger i standardkonteksten, som bare én tråd kan eie.
    fn alone(f: impl FnOnce(&dyn Fn(u64))) {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let ctx = glib::MainContext::default();
        let _own = ctx.acquire().unwrap();
        f(&|ms| {
            let end = Instant::now() + Duration::from_millis(ms);
            while Instant::now() < end {
                ctx.iteration(false);
                std::thread::sleep(Duration::from_millis(1));
            }
        });
    }

    const SOON: Duration = Duration::from_millis(40);
    const NEVER: Duration = Duration::from_secs(3600);

    #[test]
    fn en_skjult_side_slipper_naar_fristen_er_ute_og_beholder_ved_rask_retur() {
        alone(|run| {
            let (a, n) = counted();
            a.later(SOON, true);
            a.hold(true);
            run(90);
            assert_eq!(n.get(), 0, "tilbake før fristen");
            a.later(SOON, true);
            run(90);
            assert_eq!(n.get(), 1);
            run(60);
            assert_eq!(n.get(), 1, "slippes én gang");
        });
    }

    #[test]
    fn en_kortere_frist_tar_over_men_ingen_forlenges() {
        alone(|run| {
            // Minimert først, og så byttes siden.
            let (a, n) = counted();
            a.later(NEVER, true);
            a.later(SOON, true);
            a.later(NEVER, true);
            run(90);
            assert_eq!(n.get(), 1);
        });
    }

    #[test]
    fn bare_en_side_om_gangen_har_grafikkminne() {
        alone(|_| {
            let ((a, na), (b, nb), (flat, nf)) = (counted(), counted(), counted());
            a.later(NEVER, true);
            flat.later(NEVER, false);
            b.hold(false);
            assert_eq!(na.get(), 0, "en 2D-side trenger ikke grafikkortet");
            b.hold(true);
            assert_eq!((na.get(), nb.get(), nf.get()), (1, 0, 0));
            // Den som er framme, slippes aldri av en annen.
            a.hold(true);
            assert_eq!((na.get(), nb.get()), (1, 0));
        });
    }

    #[test]
    fn en_side_som_er_borte_slipper_ingenting() {
        alone(|run| {
            let (a, n) = counted();
            a.later(SOON, true);
            drop(a);
            run(90);
            assert_eq!(n.get(), 0);
            counted().0.hold(true);
        });
    }
}
