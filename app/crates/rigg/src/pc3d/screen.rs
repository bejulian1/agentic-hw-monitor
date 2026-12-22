//! Flaten 3D-modellene vises på: en `GtkGLArea` som kan levere bildet selv.
//! Brukes av PC-visning, RGB-lys og Kretskort.
//!
//! Appen tegner vinduet med cairo (`GSK_RENDERER=cairo`). Da henter GTK hele
//! GL-bildet tilbake og regner det om for hvert bilde, også når bare en vifte
//! har gått videre. Her leses det ferdige bildet i ruter i stedet: ruter som er
//! like som sist, beholder teksturen sin, og GTK tegner bare det som er endret.
//! Når bare vifter og lys går, hentes bildet uten å vente på grafikkortet
//! ([`Tiles::start`]): det vises ett steg senere, og hovedtråden er fri imens.
//! Med de andre tegnemotorene brukes `GtkGLArea` som vanlig.
//!
//! [`Dock`] er plassen flaten står i. Når ingen ser den, tas den ut, og alt den
//! eier på grafikkortet frigjøres. Det siste bildet står til den tegner igjen.

use glam::{Mat4, Vec2, Vec4};
use glow::HasContext;
use gtk::prelude::*;
use gtk::{gdk, glib, graphene};
use std::cell::Cell;

/// Siden i en rute, i piksler.
pub const TILE: i32 = 128;

/// Hva som må tegnes på nytt siden forrige bilde.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Redraw {
    Nothing,
    /// Bare viftene har gått videre: rektangelet rundt dem (x, y, bredde,
    /// høyde, y nedenfra som i GL).
    Part([i32; 4]),
    All,
}

/// Rammen i bildet rundt det som har flyttet seg.
pub struct Moved {
    lo: Vec2,
    hi: Vec2,
    size: Vec2,
}

impl Moved {
    pub fn new(w: i32, h: i32) -> Moved {
        Moved { lo: Vec2::INFINITY, hi: Vec2::NEG_INFINITY, size: Vec2::new(w as f32, h as f32) }
    }

    /// Tar med skiven et hjul går i: radius og utstrekning langs aksen, der `m`
    /// går fra hjulet til bildet. `false` når rammen ikke kan regnes ut.
    pub fn disc(&mut self, m: &Mat4, [r, z0, z1]: [f32; 3]) -> bool {
        for i in 0..8 {
            let c = *m * Vec4::new(if i & 1 == 0 { -r } else { r }, if i & 2 == 0 { -r } else { r }, if i & 4 == 0 { z0 } else { z1 }, 1.0);
            // Bak kameraet: ingen trygg ramme.
            if c.w < 1e-3 {
                return false;
            }
            let p = Vec2::new(c.x / c.w * 0.5 + 0.5, c.y / c.w * 0.5 + 0.5) * self.size;
            (self.lo, self.hi) = (self.lo.min(p), self.hi.max(p));
        }
        true
    }

    /// Hele piksler, med `pad` piksler luft rundt.
    pub fn redraw(&self, pad: f32) -> Redraw {
        if self.lo.x > self.hi.x {
            return Redraw::Nothing;
        }
        let (a, b) = ((self.lo - pad).floor().clamp(Vec2::ZERO, self.size), (self.hi + pad).ceil().clamp(Vec2::ZERO, self.size));
        let [x0, y0, x1, y1] = [a.x, a.y, b.x, b.y].map(|v| v as i32);
        if x1 <= x0 || y1 <= y0 { Redraw::Nothing } else { Redraw::Part([x0, y0, x1 - x0, y1 - y0]) }
    }
}

/// En tegner som kan levere bildet i ruter.
pub trait Source {
    type Frame;
    /// Øker hver gang noe lastes opp, så et eldre bilde ikke lenger gjelder.
    fn changes(&self) -> u32;
    /// Leses bildet som BGRA (cairos rekkefølge)?
    fn bgra(&self) -> bool;
    /// Hva som er endret fra `old` til `new` i samme størrelse.
    fn since(new: &Self::Frame, old: &Self::Frame, w: i32, h: i32) -> Redraw;
    /// Tegner i et eget mål. `part` begrenser tegningen; resten står fra sist.
    fn render_own(&mut self, f: &Self::Frame, w: i32, h: i32, part: Option<[i32; 4]>) -> Result<(), String>;
    /// Leser et rektangel av det målet, nederste rad først.
    fn read(&self, area: [i32; 4], out: &mut [u8]);
    /// Bufferen det kan leses gjennom uten å vente, målet, og GL.
    fn reader(&mut self) -> (&mut Reader, Option<glow::NativeFramebuffer>, &glow::Context);
}

/// En buffer på grafikkortet som bildet leses gjennom. Lesingen går mens
/// hovedtråden gjør noe annet.
#[derive(Default)]
pub struct Reader {
    pbo: Option<glow::NativeBuffer>,
    size: usize,
    fence: Option<glow::NativeFence>,
}

impl Reader {
    /// Ber om et rektangel av `from`. `false` når det ikke lar seg gjøre.
    fn start(&mut self, gl: &glow::Context, from: Option<glow::NativeFramebuffer>, [x, y, w, h]: [i32; 4], bgra: bool) -> bool {
        self.cancel(gl);
        let Some(bytes) = w.checked_mul(h).and_then(|n| n.checked_mul(4)).filter(|n| *n > 0) else { return false };
        let need = bytes as usize;
        // SAFETY: GL-kall med gjeldende kontekst. Målet og bufferen lever, og
        // bufferen er stor nok.
        unsafe {
            if self.pbo.is_none() {
                let Ok(pbo) = gl.create_buffer() else { return false };
                self.pbo = Some(pbo);
                self.size = 0;
            }
            let bound = gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING);
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, self.pbo);
            if self.size < need {
                gl.buffer_data_size(glow::PIXEL_PACK_BUFFER, bytes, glow::STREAM_READ);
                // Ved minnemangel kan bufferen fortsatt ha den gamle størrelsen.
                if gl.get_buffer_parameter_i32(glow::PIXEL_PACK_BUFFER, glow::BUFFER_SIZE) != bytes {
                    gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
                    self.size = 0;
                    return false;
                }
                self.size = need;
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, from);
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
            gl.read_pixels(x, y, w, h, if bgra { glow::BGRA } else { glow::RGBA }, glow::UNSIGNED_BYTE, glow::PixelPackData::BufferOffset(0));
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, std::num::NonZeroU32::new(bound as u32).map(glow::NativeFramebuffer));
            self.fence = gl.fence_sync(glow::SYNC_GPU_COMMANDS_COMPLETE, 0).ok();
            gl.flush();
        }
        self.fence.is_some()
    }

    /// Gir `n` byte til `f` når de er framme. `wait`: vent på dem.
    fn take<R>(&mut self, gl: &glow::Context, n: usize, wait: bool, f: impl FnOnce(&[u8]) -> R) -> Option<R> {
        let fence = self.fence?;
        // SAFETY: GL-kall med gjeldende kontekst. Det kartlagte området er `n`
        // byte og leses bare før det frigis.
        unsafe {
            let done = gl.client_wait_sync(fence, 0, if wait { 1_000_000_000 } else { 0 });
            if done == glow::TIMEOUT_EXPIRED {
                return None;
            }
            self.cancel(gl);
            if done == glow::WAIT_FAILED || n > self.size {
                return None;
            }
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, self.pbo);
            let at = gl.map_buffer_range(glow::PIXEL_PACK_BUFFER, 0, n as i32, glow::MAP_READ_BIT);
            let out = (!at.is_null()).then(|| {
                let value = f(std::slice::from_raw_parts(at, n));
                gl.unmap_buffer(glow::PIXEL_PACK_BUFFER);
                value
            });
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
            out
        }
    }

    fn cancel(&mut self, gl: &glow::Context) {
        if let Some(f) = self.fence.take() {
            // SAFETY: GL-kall med gjeldende kontekst; gjerdet brukes ikke mer.
            unsafe { gl.delete_sync(f) };
        }
    }

    pub fn destroy(&mut self, gl: &glow::Context) {
        self.cancel(gl);
        if let Some(b) = self.pbo.take() {
            // SAFETY: GL-kall med gjeldende kontekst; bufferen brukes ikke mer.
            unsafe { gl.delete_buffer(b) };
        }
    }
}

/// Et bilde på vei: rektangelet av hele ruter som er tegnet på nytt.
#[derive(Clone, Copy)]
struct Coming {
    area: [i32; 4],
}

/// Bildet slik det sist ble vist.
#[derive(Default)]
pub struct Tiles {
    size: (i32, i32),
    side: i32,
    list: Vec<Option<(glib::Bytes, gdk::Texture)>>,
    buf: Vec<u8>,
    /// Endringene i `Renderer` som er med.
    version: u32,
    coming: Option<Coming>,
}

/// Siden i rutene. `whole`: én rute for alt.
fn side((w, h): (i32, i32), whole: bool) -> i32 {
    if whole { w.max(h) } else { TILE }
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
    /// Tegner det som er endret fra `old` til `f` i målet. `None` når bildet er
    /// det samme.
    fn draw<S: Source>(&mut self, r: &mut S, f: &S::Frame, old: Option<&S::Frame>, (w, h): (i32, i32), whole: bool) -> Result<Option<Coming>, String> {
        let side = side((w, h), whole);
        let what = match old {
            Some(o) if self.size == (w, h) && self.side == side && self.version == r.changes() => S::since(f, o, w, h),
            _ => Redraw::All,
        };
        if (self.size, self.side) != ((w, h), side) {
            self.size = (w, h);
            self.side = side;
            self.list.clear();
            self.list.resize_with((((w + side - 1) / side) * ((h + side - 1) / side)) as usize, || None);
        }
        self.version = r.changes();
        let part = match what {
            Redraw::Nothing => return Ok(None),
            Redraw::Part(p) => Some(p),
            Redraw::All => None,
        };
        r.render_own(f, w, h, part)?;
        Ok(Some(Coming { area: part.map_or([0, 0, w, h], |p| whole_cells(p, side, (w, h))) }))
    }

    /// Tegner det som er endret fra `old` til `f`, og venter på det. `old` er
    /// bildet som sist ble tegnet. Gir antall ruter som ble byttet.
    pub fn update<S: Source>(&mut self, r: &mut S, f: &S::Frame, old: Option<&S::Frame>, size: (i32, i32), whole: bool) -> Result<usize, String> {
        // Et bilde på vei er en del av `old`.
        let before = self.finish(r, true).unwrap_or(0);
        let Some(c) = self.draw(r, f, old, size, whole)? else { return Ok(before) };
        Ok(before + self.fetch(r, c))
    }

    /// Henter et rektangel nå, og venter på det.
    fn fetch<S: Source>(&mut self, r: &S, c: Coming) -> usize {
        let need = (c.area[2] * c.area[3] * 4) as usize;
        let mut buf = std::mem::take(&mut self.buf);
        if buf.len() < need {
            buf.resize(need, 0);
        }
        r.read(c.area, &mut buf);
        let n = self.put(c, &buf, r.bgra());
        self.buf = buf;
        n
    }

    /// Tegner det som er endret, og ber om bildet uten å vente. [`Tiles::finish`]
    /// tar det imot. Gir om noe er tegnet, og om det alt er framme.
    pub fn start<S: Source>(&mut self, r: &mut S, f: &S::Frame, old: Option<&S::Frame>, size: (i32, i32), whole: bool) -> Result<(bool, bool), String> {
        let before = self.finish(r, true).is_some_and(|n| n > 0);
        let Some(c) = self.draw(r, f, old, size, whole)? else { return Ok((false, before)) };
        let bgra = r.bgra();
        let (reader, from, gl) = r.reader();
        if !reader.start(gl, from, c.area, bgra) {
            return Ok((true, self.fetch(r, c) > 0));
        }
        self.coming = Some(c);
        Ok((true, before))
    }

    /// Et bilde i denne størrelsen er vist, så et nytt kan komme litt etter.
    pub fn shows(&self, size: (i32, i32), whole: bool) -> bool {
        self.size == size && self.side == side(size, whole) && !self.list.is_empty() && self.list.iter().all(Option::is_some)
    }

    pub fn waiting(&self) -> bool {
        self.coming.is_some()
    }

    /// Tar imot bildet fra [`Tiles::start`]. `None` når det ikke er framme
    /// (eller ikke er bedt om), ellers antall ruter som ble byttet.
    pub fn finish<S: Source>(&mut self, r: &mut S, wait: bool) -> Option<usize> {
        let c = self.coming?;
        let bgra = r.bgra();
        let (reader, _, gl) = r.reader();
        let n = reader.take(gl, (c.area[2] * c.area[3] * 4) as usize, wait, |b| self.put(c, b, bgra));
        if n.is_some() || wait || reader.fence.is_none() {
            self.coming = None;
        }
        if n.is_none() && self.coming.is_none() {
            // Bildet gikk tapt: hent alt neste gang.
            self.version = self.version.wrapping_sub(1);
        }
        n
    }

    /// Legger de nye pikslene i rutene. Like ruter beholder teksturen sin.
    fn put(&mut self, c: Coming, px: &[u8], bgra: bool) -> usize {
        let ((w, h), side) = (self.size, self.side);
        let [ax, ay, aw, ah] = c.area;
        let row = (aw * 4) as usize;
        let format = if bgra { gdk::MemoryFormat::B8g8r8a8Premultiplied } else { gdk::MemoryFormat::R8g8b8a8Premultiplied };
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
                &px[at..at + n]
            };
            if let Some((b, _)) = &self.list[i]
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
        changed
    }

    /// Legger rutene i øyeblikksbildet. Målene er i logiske piksler.
    pub fn show(&self, snap: &gtk::Snapshot, scale: f32) {
        for (i, t) in self.list.iter().enumerate() {
            let Some((_, t)) = t else { continue };
            let r = cell(i, self.side, self.size.0, self.size.1).map(|v| v as f32 / scale);
            snap.append_texture(t, &graphene::Rect::new(r[0], r[1], r[2], r[3]));
        }
    }

    /// Det samme bildet som en stillbildeflate. `None` når ingenting er vist.
    pub fn still(&self, scale: f32) -> Option<gdk::Paintable> {
        if self.list.is_empty() || self.list.iter().any(Option::is_none) {
            return None;
        }
        let snap = gtk::Snapshot::new();
        self.show(&snap, scale);
        snap.to_paintable(Some(&graphene::Size::new(self.size.0 as f32 / scale, self.size.1 as f32 / scale)))
    }

    pub fn clear(&mut self) {
        *self = Tiles::default();
    }
}

/// Plassen 3D-flaten står i på siden.
pub struct Dock {
    pub root: gtk::Overlay,
    live: gtk::Widget,
    still: gtk::Picture,
    parked: Cell<bool>,
    focused: Cell<bool>,
}

impl Dock {
    /// `offload`: la GTK sende bildet rett til skjermen når tegnemotoren kan det.
    pub fn new(area: &gtk::GLArea, offload: bool) -> Dock {
        let live: gtk::Widget = if offload { gtk::GraphicsOffload::new(Some(area)).upcast() } else { area.clone().upcast() };
        let still = gtk::Picture::new();
        still.set_content_fit(gtk::ContentFit::Cover);
        still.set_can_target(false);
        still.set_can_shrink(true);
        still.set_visible(false);
        still.set_accessible_role(gtk::AccessibleRole::Presentation);
        let root = gtk::Overlay::new();
        for w in [&live, still.upcast_ref(), root.upcast_ref()] {
            w.set_hexpand(true);
            w.set_vexpand(true);
        }
        root.set_child(Some(&live));
        root.add_overlay(&still);
        Dock { root, live, still, parked: Cell::new(false), focused: Cell::new(false) }
    }

    pub fn parked(&self) -> bool {
        self.parked.get()
    }

    /// Tar flaten ut. GTK sender da `unrealize`, der GL-ressursene frigjøres, og
    /// konteksten forsvinner. `still` er bildet som står i mellomtiden.
    pub fn park(&self, still: Option<gdk::Paintable>) {
        if self.parked.replace(true) {
            return;
        }
        self.focused.set(self.live.is_focus() || self.live.focus_child().is_some_and(|c| c.is_focus()));
        self.still.set_visible(still.is_some());
        self.still.set_paintable(still.as_ref());
        self.root.set_child(None::<&gtk::Widget>);
    }

    /// Setter flaten inn igjen, under stillbildet til den har tegnet.
    pub fn wake(&self) {
        if !self.parked.replace(false) {
            return;
        }
        self.root.set_child(Some(&self.live));
        let free = self.root.root().is_some_and(|r| r.focus().is_none());
        if self.focused.take() && free {
            self.live.child_focus(gtk::DirectionType::TabForward);
        }
    }

    pub fn has_still(&self) -> bool {
        self.still.is_visible()
    }

    /// Bildet gjelder ikke lenger, eller flaten har tegnet selv.
    pub fn drop_still(&self) {
        self.still.set_visible(false);
        self.still.set_paintable(gdk::Paintable::NONE);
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
            if !crate::widgets::cairo_renderer() || !self.obj().is_realized() {
                return self.parent_snapshot(snap);
            }
            // Før det første bildet vises ingenting. `GtkGLArea` ville ha laget
            // buffere og en tekstur som aldri blir brukt.
            if let Some(f) = self.paint.borrow().as_ref() {
                f(snap);
            }
        }
    }

    impl GLAreaImpl for Screen {
        /// Det samme som `GtkGLArea` gjør selv. Standarden i gtk4-rs (0.11) tar
        /// en ekstra referanse, og da ble konteksten med alt den eide liggende i
        /// grafikkminnet hver gang visningen ble lukket.
        fn create_context(&self) -> Option<gtk::gdk::GLContext> {
            let area = self.obj();
            let made = area.native()?.surface()?.create_gl_context().and_then(|c| {
                c.set_allowed_apis(area.allowed_apis());
                let (major, minor) = area.required_version();
                c.set_required_version(major, minor);
                c.realize()?;
                Ok(c)
            });
            made.map_err(|e| area.set_error(Some(&e))).ok()
        }
    }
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

    #[test]
    fn rammen_dekker_skiven_og_holder_seg_i_bildet() {
        let mut m = Moved::new(200, 100);
        assert_eq!(m.redraw(3.0), Redraw::Nothing);
        assert!(m.disc(&Mat4::IDENTITY, [0.5, 0.0, 0.1]));
        assert_eq!(m.redraw(3.0), Redraw::Part([47, 22, 106, 56]));
        assert!(m.disc(&Mat4::from_translation(glam::Vec3::new(5.0, 0.0, 0.0)), [0.5, 0.0, 0.1]));
        assert_eq!(m.redraw(3.0), Redraw::Part([47, 22, 153, 56]));
        let mut out = Moved::new(200, 100);
        assert!(out.disc(&Mat4::from_translation(glam::Vec3::new(5.0, 0.0, 0.0)), [0.5, 0.0, 0.1]));
        assert_eq!(out.redraw(3.0), Redraw::Nothing, "utenfor bildet");
        assert!(!out.disc(&Mat4::from_diagonal(Vec4::new(1.0, 1.0, 1.0, -1.0)), [0.5, 0.0, 0.1]), "bak kameraet");
    }
}
