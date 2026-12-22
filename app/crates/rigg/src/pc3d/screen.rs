//! Flaten 3D-modellen vises på: en `GtkGLArea` som kan levere bildet selv.
//!
//! Appen tegner vinduet med cairo (`GSK_RENDERER=cairo`). Da henter GTK hele
//! GL-bildet tilbake og regner det om for hvert bilde, også når bare en vifte
//! har gått videre. Her leses det ferdige bildet i ruter i stedet: ruter som er
//! like som sist, beholder teksturen sin, og GTK tegner bare det som er endret.
//! Med de andre tegnemotorene brukes `GtkGLArea` som vanlig.

use super::renderer::{Frame, Redraw, Renderer};
use gtk::prelude::*;
use gtk::{gdk, glib, graphene};

/// Siden i en rute, i piksler.
pub const TILE: i32 = 128;

/// Bildet slik det sist ble vist.
#[derive(Default)]
pub struct Tiles {
    size: (i32, i32),
    side: i32,
    list: Vec<Option<(glib::Bytes, gdk::Texture)>>,
    buf: Vec<u8>,
    /// Endringene i `Renderer` som er med.
    version: u32,
}

/// Rute `i` i et bilde på `w` × `h`: x, y (ovenfra), bredde og høyde.
fn cell(i: usize, side: i32, w: i32, h: i32) -> [i32; 4] {
    let cols = (w + side - 1) / side;
    let (x, y) = (i as i32 % cols * side, i as i32 / cols * side);
    [x, y, side.min(w - x), side.min(h - y)]
}

/// Rutene et rektangel berører, som et rektangel av hele ruter. `y` er nedenfra
/// både inn og ut, som i GL.
fn whole_cells([x, y, w, h]: [i32; 4], side: i32, size: (i32, i32)) -> [i32; 4] {
    let (top, bottom) = (size.1 - y - h, size.1 - y);
    let (x0, y0) = (x / side * side, top / side * side);
    let (x1, y1) = (((x + w + side - 1) / side * side).min(size.0), ((bottom + side - 1) / side * side).min(size.1));
    [x0, size.1 - y1, x1 - x0, y1 - y0]
}

impl Tiles {
    /// Tegner det som er endret fra `old` til `f`. Gir antall ruter som ble
    /// byttet; 0 når bildet er det samme.
    pub fn update(&mut self, r: &mut Renderer, f: &Frame, old: Option<&Frame>, (w, h): (i32, i32), whole: bool) -> Result<usize, String> {
        let side = if whole { w.max(h) } else { TILE };
        let mut what = match old {
            Some(o) if self.size == (w, h) && self.side == side && self.version == r.changes => f.since(o, w, h),
            _ => Redraw::All,
        };
        if (self.size, self.side) != ((w, h), side) {
            self.size = (w, h);
            self.side = side;
            self.list.clear();
            self.list.resize_with((((w + side - 1) / side) * ((h + side - 1) / side)) as usize, || None);
        }
        self.version = r.changes;
        let part = match &mut what {
            Redraw::Nothing => return Ok(0),
            Redraw::Part(p) => Some(*p),
            Redraw::All => None,
        };
        r.render_own(f, w, h, part)?;
        let area = part.map_or([0, 0, w, h], |p| whole_cells(p, side, (w, h)));
        let [ax, ay, aw, ah] = area;
        let need = (aw * ah * 4) as usize;
        if self.buf.len() < need {
            self.buf.resize(need, 0);
        }
        r.read(area, &mut self.buf);
        let row = (aw * 4) as usize;
        let format = if r.bgra { gdk::MemoryFormat::B8g8r8a8Premultiplied } else { gdk::MemoryFormat::R8g8b8a8Premultiplied };
        let mut changed = 0;
        for i in 0..self.list.len() {
            let [x, y, cw, ch] = cell(i, side, w, h);
            // GL har rad 0 nederst.
            let low = h - y - ch;
            if x < ax || x >= ax + aw || low < ay || low >= ay + ah {
                continue;
            }
            let n = (cw * 4) as usize;
            let src = |k: i32| {
                let at = (h - 1 - (y + k) - ay) as usize * row + (x - ax) as usize * 4;
                &self.buf[at..at + n]
            };
            if part.is_some()
                && let Some((b, _)) = &self.list[i]
                && b.chunks_exact(n).enumerate().all(|(k, line)| line == src(k as i32))
            {
                continue;
            }
            let mut data = Vec::with_capacity(n * ch as usize);
            (0..ch).for_each(|k| data.extend_from_slice(src(k)));
            let bytes = glib::Bytes::from_owned(data);
            let t = gdk::MemoryTexture::new(cw, ch, format, &bytes, n);
            self.list[i] = Some((bytes, t.upcast()));
            changed += 1;
        }
        Ok(changed)
    }

    /// Legger rutene i øyeblikksbildet. Målene er i logiske piksler.
    pub fn show(&self, snap: &gtk::Snapshot, scale: f32) {
        for (i, t) in self.list.iter().enumerate() {
            let Some((_, t)) = t else { continue };
            let r = cell(i, self.side, self.size.0, self.size.1).map(|v| v as f32 / scale);
            snap.append_texture(t, &graphene::Rect::new(r[0], r[1], r[2], r[3]));
        }
    }

    pub fn clear(&mut self) {
        *self = Tiles::default();
    }
}

mod imp {
    use gtk::glib;
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;

    #[derive(Default)]
    pub struct Screen {
        /// Tegner bildet selv. `false`: la `GtkGLArea` gjøre det.
        pub paint: crate::widgets::Slot<dyn Fn(&gtk::Snapshot) -> bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Screen {
        const NAME: &'static str = "RiggPcScreen";
        type Type = super::Screen;
        type ParentType = gtk::GLArea;
    }

    impl ObjectImpl for Screen {}

    impl WidgetImpl for Screen {
        fn snapshot(&self, snap: &gtk::Snapshot) {
            let own = crate::widgets::cairo_renderer() && self.obj().is_realized() && self.paint.borrow().as_ref().is_some_and(|f| f(snap));
            if !own {
                self.parent_snapshot(snap);
            }
        }
    }

    impl GLAreaImpl for Screen {}
}

glib::wrapper! {
    pub struct Screen(ObjectSubclass<imp::Screen>) @extends gtk::GLArea, gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Screen {
    pub fn new(paint: impl Fn(&gtk::Snapshot) -> bool + 'static) -> Screen {
        use gtk::subclass::prelude::ObjectSubclassIsExt;
        let s: Screen = glib::Object::new();
        *s.imp().paint.borrow_mut() = Some(Box::new(paint));
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rutene_dekker_bildet_uten_overlapp() {
        for (w, h) in [(128, 128), (1000, 640), (129, 127), (5, 700)] {
            let n = ((w + TILE - 1) / TILE) * ((h + TILE - 1) / TILE);
            let area: i32 = (0..n as usize).map(|i| cell(i, TILE, w, h)).map(|c| c[2] * c[3]).sum();
            assert_eq!(area, w * h);
            assert_eq!(cell(0, w.max(h), w, h), [0, 0, w, h], "én rute for alt når skalaen er brutt");
        }
    }

    #[test]
    fn et_rektangel_utvides_til_hele_ruter() {
        let size = (1000, 640);
        // Nede til venstre i GL er nederste rad av ruter.
        assert_eq!(whole_cells([10, 10, 20, 20], TILE, size), [0, 0, 128, 128]);
        assert_eq!(whole_cells([990, 630, 10, 10], TILE, size), [896, 512, 104, 128]);
        for r in [[0, 0, 1000, 640], [3, 77, 500, 130], [130, 5, 1, 1]] {
            let o = whole_cells(r, TILE, size);
            assert!(o[0] <= r[0] && o[1] <= r[1] && o[0] + o[2] >= r[0] + r[2] && o[1] + o[3] >= r[1] + r[3], "{r:?} {o:?}");
            assert!(o[0] >= 0 && o[1] >= 0 && o[0] + o[2] <= 1000 && o[1] + o[3] <= 640);
        }
    }
}
