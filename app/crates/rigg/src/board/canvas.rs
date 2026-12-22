//! Flaten som skjemaet og det flate kretskortet tegnes på: zoom mot
//! pekeren, flytting, glidning til et utsnitt, peking og tastatur.
//!
//! Tegner bare når noe endrer seg. Glidningen går på frame clock og
//! stopper av seg selv; i ro er det ingen tick-callback.

use crate::motion::Level;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Utsnittet: piksler per enhet, og punktet midt i flaten.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub scale: f64,
    pub center: [f64; 2],
}

impl View {
    pub fn to_screen(self, size: [f64; 2], p: [f64; 2]) -> [f64; 2] {
        [size[0] / 2.0 + (p[0] - self.center[0]) * self.scale, size[1] / 2.0 + (p[1] - self.center[1]) * self.scale]
    }

    pub fn to_world(self, size: [f64; 2], p: [f64; 2]) -> [f64; 2] {
        [self.center[0] + (p[0] - size[0] / 2.0) / self.scale, self.center[1] + (p[1] - size[1] / 2.0) / self.scale]
    }

    /// Utsnittet som viser `rect` med luft rundt.
    pub fn fit(size: [f64; 2], rect: [f64; 4], margin: f64) -> View {
        let (w, h) = ((rect[2] - rect[0]).max(1.0), (rect[3] - rect[1]).max(1.0));
        let scale = ((size[0] - 2.0 * margin).max(40.0) / w).min((size[1] - 2.0 * margin).max(40.0) / h);
        View { scale, center: [(rect[0] + rect[2]) / 2.0, (rect[1] + rect[3]) / 2.0] }
    }

    /// Zoomer slik at punktet under pekeren blir stående.
    pub fn zoom_at(self, size: [f64; 2], at: [f64; 2], scale: f64) -> View {
        let world = self.to_world(size, at);
        View { scale, center: [world[0] - (at[0] - size[0] / 2.0) / scale, world[1] - (at[1] - size[1] / 2.0) / scale] }
    }
}

/// Høyden som holdes av til bildeteksten når alt vises.
const FOOT: f64 = 26.0;

/// Holder utsnittet over tegningen. `slack` er hvor mye av flaten som kan stå
/// tom på hver side; er tegningen mindre enn flaten, står den midt i.
fn bounded(mut v: View, size: [f64; 2], e: [f64; 4], slack: f64) -> View {
    for k in 0..2 {
        let half = size[k] / v.scale / 2.0;
        let (lo, hi) = (e[k] + half * (1.0 - 2.0 * slack), e[k + 2] - half * (1.0 - 2.0 * slack));
        v.center[k] = if lo < hi { v.center[k].clamp(lo, hi) } else { v.center[k].clamp(hi.min((e[k] + e[k + 2]) / 2.0), lo.max((e[k] + e[k + 2]) / 2.0)) };
    }
    v
}

/// Det som tegnes på flaten.
pub trait Scene {
    /// Hele tegningen: x0, y0, x1, y1.
    fn extent(&self) -> [f64; 4];
    /// Største forstørrelse, piksler per enhet.
    fn max_scale(&self) -> f64;
    /// `reveal` går fra 0 til 1 når en ny bane tegnes fram.
    fn draw(&self, s: &gtk::Snapshot, view: View, canvas: &Canvas, reveal: f64);
    /// Pekeren er på `at` (enheter) eller borte. `true`: tegn på nytt.
    fn hover(&self, at: Option<[f64; 2]>, view: View, screen: [f64; 2]) -> bool;
    fn click(&self, at: [f64; 2], view: View);
    /// Utsnittet er endret (glidningen er ferdig).
    fn settled(&self, _view: View, _canvas: &Canvas) {}
}

mod imp {
    use super::*;

    pub struct Canvas {
        pub scene: RefCell<Option<Rc<dyn Scene>>>,
        pub view: Cell<View>,
        pub goal: Cell<View>,
        /// Brukeren har valgt utsnittet selv: behold det når flaten endrer størrelse.
        pub held: Cell<bool>,
        pub motion: Cell<Level>,
        pub ticking: Cell<bool>,
        pub last_us: Cell<i64>,
        pub reveal: Cell<f64>,
        pub drag: Cell<Option<View>>,
        pub pointer: Cell<[f64; 2]>,
        pub size: Cell<[i32; 2]>,
        /// Antall ganger flaten er tegnet, til målinger.
        pub draws: Cell<u64>,
    }

    impl Default for Canvas {
        fn default() -> Self {
            let v = View { scale: 1.0, center: [0.0; 2] };
            Canvas { scene: RefCell::new(None), view: Cell::new(v), goal: Cell::new(v), held: Cell::new(false), motion: Cell::new(Level::Full), ticking: Cell::new(false), last_us: Cell::new(0), reveal: Cell::new(1.0), drag: Cell::new(None), pointer: Cell::new([0.0; 2]), size: Cell::new([0; 2]), draws: Cell::new(0) }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Canvas {
        const NAME: &'static str = "RiggBoardCanvas";
        type Type = super::Canvas;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_css_name("boardcanvas");
            klass.set_accessible_role(gtk::AccessibleRole::Application);
        }
    }

    impl ObjectImpl for Canvas {}

    impl WidgetImpl for Canvas {
        fn measure(&self, o: gtk::Orientation, _for: i32) -> (i32, i32, i32, i32) {
            match o {
                gtk::Orientation::Horizontal => (200, 640, -1, -1),
                _ => (160, 260, -1, -1),
            }
        }

        fn size_allocate(&self, w: i32, h: i32, _baseline: i32) {
            let old = self.size.replace([w, h]);
            if old == [w, h] || w < 2 || h < 2 {
                return;
            }
            if !self.held.get() || old[0] == 0 {
                self.obj().fit_now();
            } else {
                // Samme utsnitt i bredden som før.
                let k = f64::from(w) / f64::from(old[0]);
                for cell in [&self.view, &self.goal] {
                    let v = cell.get();
                    cell.set(View { scale: v.scale * k, ..v });
                }
                self.obj().settle();
            }
        }

        fn snapshot(&self, s: &gtk::Snapshot) {
            self.draws.set(self.draws.get() + 1);
            crate::maal::count("2d-kretskort");
            let o = self.obj();
            let scene = self.scene.borrow().clone();
            if let Some(scene) = scene {
                s.push_clip(&gtk::graphene::Rect::new(0.0, 0.0, o.width() as f32, o.height() as f32));
                scene.draw(s, self.view.get(), &o, self.reveal.get());
                s.pop();
            }
        }
    }
}

glib::wrapper! {
    pub struct Canvas(ObjectSubclass<imp::Canvas>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Canvas {
    pub fn new(name: &str) -> Canvas {
        let c: Canvas = glib::Object::new();
        c.set_hexpand(true);
        c.set_vexpand(true);
        c.set_focusable(true);
        c.set_focus_on_click(true);
        c.set_overflow(gtk::Overflow::Hidden);
        c.update_property(&[gtk::accessible::Property::Label(name)]);
        c.bind();
        c
    }

    pub fn set_scene(&self, scene: Rc<dyn Scene>) {
        *self.imp().scene.borrow_mut() = Some(scene);
        self.fit_now();
    }

    pub fn set_motion(&self, m: Level) {
        self.imp().motion.set(m);
    }

    pub fn draws(&self) -> u64 {
        self.imp().draws.get()
    }

    pub fn view(&self) -> View {
        self.imp().view.get()
    }

    pub fn extent_size(&self) -> [f64; 2] {
        [f64::from(self.width()), f64::from(self.height())]
    }

    fn scene(&self) -> Option<Rc<dyn Scene>> {
        self.imp().scene.borrow().clone()
    }

    fn overview(&self) -> Option<View> {
        // Plass til bildeteksten nederst.
        let [w, h] = self.extent_size();
        let mut v = View::fit([w, h - FOOT], self.scene()?.extent(), 10.0);
        v.center[1] += FOOT / 2.0 / v.scale;
        Some(v)
    }

    fn fit_now(&self) {
        let Some(v) = self.overview() else { return };
        self.imp().held.set(false);
        self.imp().view.set(v);
        self.imp().goal.set(v);
        self.settle();
    }

    /// Hele tegningen.
    pub fn show_all(&self) {
        if let Some(v) = self.overview() {
            self.imp().held.set(false);
            self.go(v);
        }
    }

    /// Glir til `rect`. `limit` er den største forstørrelsen som brukes.
    pub fn show_rect(&self, rect: [f64; 4], limit: f64) {
        let size = self.extent_size();
        if size[0] < 2.0 {
            return;
        }
        let mut v = View::fit(size, rect, 24.0);
        v.scale = v.scale.min(limit);
        if let Some(all) = self.overview() {
            if v.scale <= all.scale {
                return self.show_all();
            }
            if let Some(scene) = self.scene() {
                v = bounded(v, size, scene.extent(), 0.02);
            }
        }
        self.imp().held.set(true);
        self.go(v);
    }

    /// Tegner banen fram fra starten.
    pub fn restart_reveal(&self) {
        self.imp().reveal.set(if self.imp().motion.get() == Level::Full { 0.0 } else { 1.0 });
        self.queue_draw();
        self.kick();
    }

    pub fn zoom_by(&self, f: f64) {
        let size = self.extent_size();
        self.zoom_at(f, [size[0] / 2.0, size[1] / 2.0]);
    }

    fn zoom_at(&self, f: f64, at: [f64; 2]) {
        let (Some(scene), Some(all)) = (self.scene(), self.overview()) else { return };
        let g = self.imp().goal.get();
        let scale = (g.scale * f).clamp(all.scale * 0.8, scene.max_scale().max(all.scale));
        if scale <= all.scale {
            return self.show_all();
        }
        self.imp().held.set(true);
        self.free(g.zoom_at(self.extent_size(), at, scale));
    }

    fn pan(&self, dx: f64, dy: f64) {
        let g = self.imp().goal.get();
        self.imp().held.set(true);
        self.free(View { center: [g.center[0] + dx / g.scale, g.center[1] + dy / g.scale], ..g });
    }

    /// Brukeren flytter eller zoomer selv: litt romsligere enn ellers.
    fn free(&self, v: View) {
        let e = self.scene().map(|s| s.extent());
        self.go(e.map_or(v, |e| bounded(v, self.extent_size(), e, 0.3)));
    }

    fn go(&self, v: View) {
        self.imp().goal.set(v);
        if self.imp().motion.get() != Level::Full {
            self.imp().view.set(v);
            self.settle();
        } else {
            self.kick();
        }
    }

    fn settle(&self) {
        self.queue_draw();
        if let Some(scene) = self.scene() {
            scene.settled(self.view(), self);
        }
    }

    fn kick(&self) {
        if self.imp().ticking.replace(true) {
            return;
        }
        self.imp().last_us.set(0);
        self.add_tick_callback(|c, clock| {
            if c.step(clock.frame_time()) {
                glib::ControlFlow::Continue
            } else {
                c.imp().ticking.set(false);
                glib::ControlFlow::Break
            }
        });
    }

    fn step(&self, now: i64) -> bool {
        let last = self.imp().last_us.replace(now);
        let dt = if last > 0 { ((now - last) as f64 / 1e6).min(0.1) } else { 1.0 / 60.0 };
        let (v, g) = (self.imp().view.get(), self.imp().goal.get());
        let mut busy = false;
        if v != g {
            let k = 1.0 - (-dt / 0.09).exp();
            let ratio = (g.scale / v.scale).ln();
            // Skalaen glir logaritmisk, og midtpunktet følger den, så et punkt som skal stå i ro, gjør det.
            let scale = v.scale * (ratio * k).exp();
            let along = if ratio.abs() < 1e-6 { k } else { (1.0 / v.scale - 1.0 / scale) / (1.0 / v.scale - 1.0 / g.scale) };
            let next = View { scale, center: [v.center[0] + (g.center[0] - v.center[0]) * along, v.center[1] + (g.center[1] - v.center[1]) * along] };
            let left = (g.center[0] - next.center[0]).hypot(g.center[1] - next.center[1]) * g.scale;
            if left < 0.3 && (g.scale / next.scale).ln().abs() < 1e-3 {
                self.imp().view.set(g);
                self.settle();
            } else {
                self.imp().view.set(next);
                busy = true;
            }
            self.queue_draw();
        }
        let r = self.imp().reveal.get();
        if r < 1.0 {
            self.imp().reveal.set((r + dt / 1.5).min(1.0));
            self.queue_draw();
            busy = true;
        }
        busy
    }

    fn bind(&self) {
        let drag = gtk::GestureDrag::new();
        drag.set_button(0);
        drag.connect_drag_begin(glib::clone!(#[weak(rename_to = c)] self, move |_, _, _| {
            c.grab_focus();
            c.imp().drag.set(None);
        }));
        drag.connect_drag_update(glib::clone!(#[weak(rename_to = c)] self, move |_, dx, dy| {
            let start = match c.imp().drag.get() {
                Some(v) => v,
                None if dx.hypot(dy) < 4.0 => return,
                None => {
                    c.set_cursor_from_name(Some("grabbing"));
                    let v = c.view();
                    c.imp().drag.set(Some(v));
                    v
                }
            };
            let v = View { center: [start.center[0] - dx / start.scale, start.center[1] - dy / start.scale], ..start };
            c.imp().held.set(true);
            c.imp().view.set(v);
            c.imp().goal.set(v);
            c.queue_draw();
        }));
        drag.connect_drag_end(glib::clone!(#[weak(rename_to = c)] self, move |g, _, _| {
            c.set_cursor_from_name(None);
            if c.imp().drag.take().is_some() {
                c.free(c.view());
                c.settle();
            } else if g.current_button() == gdk::BUTTON_PRIMARY
                && let (Some((x, y)), Some(scene)) = (g.start_point(), c.scene())
            {
                scene.click(c.view().to_world(c.extent_size(), [x, y]), c.view());
            }
        }));
        self.add_controller(drag);

        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(glib::clone!(#[weak(rename_to = c)] self, move |_, x, y| {
            c.imp().pointer.set([x, y]);
            if c.imp().drag.get().is_none()
                && let Some(scene) = c.scene()
                && scene.hover(Some(c.view().to_world(c.extent_size(), [x, y])), c.view(), [x, y])
            {
                c.queue_draw();
            }
        }));
        motion.connect_leave(glib::clone!(#[weak(rename_to = c)] self, move |_| {
            if let Some(scene) = c.scene()
                && scene.hover(None, c.view(), [0.0; 2])
            {
                c.queue_draw();
            }
        }));
        self.add_controller(motion);

        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
        scroll.connect_scroll(glib::clone!(#[weak(rename_to = c)] self, #[upgrade_or] glib::Propagation::Proceed, move |_, _, dy| {
            if dy != 0.0 {
                c.zoom_at((-dy * 0.18).exp(), c.imp().pointer.get());
            }
            glib::Propagation::Stop
        }));
        self.add_controller(scroll);

        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(#[weak(rename_to = c)] self, #[upgrade_or] glib::Propagation::Proceed, move |_, k, _, m| {
            if m.intersects(gdk::ModifierType::ALT_MASK | gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SUPER_MASK) {
                return glib::Propagation::Proceed;
            }
            let step = if m.contains(gdk::ModifierType::SHIFT_MASK) { 240.0 } else { 80.0 };
            match k {
                gdk::Key::Left => c.pan(-step, 0.0),
                gdk::Key::Right => c.pan(step, 0.0),
                gdk::Key::Up => c.pan(0.0, -step),
                gdk::Key::Down => c.pan(0.0, step),
                gdk::Key::plus | gdk::Key::equal | gdk::Key::KP_Add => c.zoom_by(1.3),
                gdk::Key::minus | gdk::Key::KP_Subtract => c.zoom_by(1.0 / 1.3),
                gdk::Key::_0 | gdk::Key::KP_0 | gdk::Key::Home => c.show_all(),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        }));
        self.add_controller(keys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn punktet_under_pekeren_staar_naar_det_zoomes() {
        let size = [800.0, 500.0];
        let v = View { scale: 0.4, center: [300.0, 200.0] };
        let at = [120.0, 410.0];
        let before = v.to_world(size, at);
        let after = v.zoom_at(size, at, 2.7).to_world(size, at);
        assert!((before[0] - after[0]).abs() < 1e-9 && (before[1] - after[1]).abs() < 1e-9);
        let back = v.to_screen(size, before);
        assert!((back[0] - at[0]).abs() < 1e-9 && (back[1] - at[1]).abs() < 1e-9);
    }

    #[test]
    fn utsnittet_holder_seg_over_tegningen() {
        let (size, e) = ([800.0, 400.0], [0.0, 0.0, 1000.0, 500.0]);
        let v = bounded(View { scale: 2.0, center: [990.0, -40.0] }, size, e, 0.0);
        assert_eq!(v.center, [800.0, 100.0]);
        // Mindre enn flaten: tegningen blir stående på flaten.
        let v = bounded(View { scale: 0.5, center: [5000.0, 250.0] }, size, e, 0.0);
        let a = v.to_screen(size, [1000.0, 0.0]);
        assert!(a[0] >= 0.0 && v.to_screen(size, [0.0, 0.0])[0] <= size[0], "{v:?}");
    }

    #[test]
    fn utsnittet_viser_hele_rammen() {
        let v = View::fit([800.0, 500.0], [10.0, 20.0, 410.0, 120.0], 10.0);
        for p in [[10.0, 20.0], [410.0, 120.0]] {
            let s = v.to_screen([800.0, 500.0], p);
            assert!((9.0..=791.0).contains(&s[0]) && (9.0..=491.0).contains(&s[1]), "{s:?}");
        }
    }
}
