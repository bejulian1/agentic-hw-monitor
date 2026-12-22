//! Det flate kortet (port av `SvgCard` i `web/js/rgb.js`), tegnet med
//! `snapshot()`. Reserven når GL mangler eller ikke kan startes, og når du
//! velger 2D. Virker med alle tegnerne, også `GSK_RENDERER=cairo`.
//!
//! Kortet (660 × 280) skaleres inn i scenen med luft rundt. Viftene snurrer
//! etter lest turtall (se `fans.rs`) bare ved full bevegelse; lysdiodene får fargene fra
//! RGB-motoren, med pust, sonedemping og bakgrunnslys.

use super::{layout, pcbtex::Mask};
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk};
use std::cell::{Cell, RefCell};
use std::f32::consts::{PI, TAU};

const VW: f32 = 660.0;
const VH: f32 = 280.0;
const CENTERS: [f32; 2] = [186.0, 476.0];

fn finish(cr: &gtk::cairo::Context, from: (f64, f64), to: (f64, f64), stops: &[(f64, u32)]) {
    let paint = gtk::cairo::LinearGradient::new(from.0, from.1, to.0, to.1);
    for &(offset, rgb) in stops {
        let channel = |shift: u32| f64::from((rgb >> shift) & 255) / 255.0;
        paint.add_color_stop_rgb(offset, channel(16), channel(8), channel(0));
    }
    let _ = cr.set_source(&paint);
}

mod imp {
    use super::*;

    pub struct Flat {
        /// Fargen som vises per lysdiode (0–255), med pust og sonedemping.
        pub leds: RefCell<[f32; 168]>,
        /// Farten og vinkelen til de to viftehjulene.
        pub spin: Cell<super::super::fans::Spin>,
        /// Tiden siden hjulene sist ble tegnet, sekunder.
        pub since_draw: Cell<f32>,
        pub ambient: Cell<([f32; 3], f32, bool)>,
        pub label: RefCell<String>,
        /// Viftehjulet tegnet én gang (cairo), bare dreid per bilde.
        pub rotor: RefCell<Option<(i32, gdk::Texture)>>,
        /// Kortet uten lys og viftehjul, tegnet én gang per størrelse.
        pub card: RefCell<Option<(i32, gdk::Texture)>>,
        /// Buene i lysringene (samme stier hvert bilde, bare fargen endres).
        pub arcs: RefCell<Vec<gsk::Path>>,
        /// Fargen på kretskortkanten.
        pub mask: Cell<Mask>,
    }

    impl Default for Flat {
        fn default() -> Self {
            Flat { leds: RefCell::new([0.0; 168]), spin: Cell::default(), since_draw: Cell::new(0.0), ambient: Cell::new(([0.0; 3], 0.0, false)), label: RefCell::new("AGENTIC".into()), rotor: RefCell::new(None), card: RefCell::new(None), arcs: RefCell::new(Vec::new()), mask: Cell::new(Mask::Black) }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Flat {
        const NAME: &'static str = "RiggFlatCard";
        type Type = super::FlatCard;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_css_name("flatcard");
            klass.set_accessible_role(gtk::AccessibleRole::Img);
        }
    }

    impl ObjectImpl for Flat {}

    impl WidgetImpl for Flat {
        fn measure(&self, o: gtk::Orientation, _for: i32) -> (i32, i32, i32, i32) {
            match o {
                gtk::Orientation::Horizontal => (240, 660, -1, -1),
                _ => (140, 240, -1, -1),
            }
        }

        fn snapshot(&self, s: &gtk::Snapshot) {
            let w = self.obj();
            let (ww, hh) = (w.width() as f32, w.height() as f32);
            // Bakgrunnslyset: en myk flekk bak kortet (indre 60 % av scenen).
            let (amb, a, on) = self.ambient.get();
            if on && a > 0.004 {
                let c = gdk::RGBA::new(amb[0], amb[1], amb[2], (a * 0.35).min(1.0));
                let clear = gdk::RGBA::new(amb[0], amb[1], amb[2], 0.0);
                let r = graphene::Rect::new(0.0, 0.0, ww, hh);
                s.append_radial_gradient(&r, &graphene::Point::new(ww / 2.0, hh / 2.0), ww * 0.42, hh * 0.48, 0.0, 1.0, &[gsk::ColorStop::new(0.0, c), gsk::ColorStop::new(0.55, gdk::RGBA::new(amb[0], amb[1], amb[2], a * 0.18)), gsk::ColorStop::new(1.0, clear)]);
            }
            let cw = (ww - 32.0).min((hh - 12.0) * VW / VH).max(0.0);
            if cw < 40.0 {
                return;
            }
            let k = cw / VW;
            let ch = VH * k;
            s.save();
            s.translate(&graphene::Point::new(((ww - cw) / 2.0).round(), ((hh - ch) / 2.0).round()));
            s.scale(k, k);
            let px = (144.0 * k * w.scale_factor() as f32).ceil() as i32;
            let card_px = (VW * k * w.scale_factor() as f32).ceil() as i32;
            self.draw_card(s, px.max(216), card_px.max(990));
            s.restore();
        }
    }

    impl Flat {
        fn led(&self, i: usize) -> gdk::RGBA {
            let l = self.leds.borrow();
            gdk::RGBA::new(l[i * 3] / 255.0, l[i * 3 + 1] / 255.0, l[i * 3 + 2] / 255.0, 1.0)
        }

        /// Viftehjulet (11 blader, nav og pil) tegnet med cairo i `px` × `px`.
        /// Å dreie en ferdig tekstur er langt billigere enn å tegne stiene
        /// på nytt hvert bilde (målt: se maalinger.md).
        fn rotor(&self, px: i32) -> Option<gdk::Texture> {
            if let Some((p, t)) = self.rotor.borrow().as_ref()
                && *p == px
            {
                return Some(t.clone());
            }
            use gtk::cairo;
            let surf = cairo::ImageSurface::create(cairo::Format::ARgb32, px, px).ok()?;
            {
                let cr = cairo::Context::new(&surf).ok()?;
                let sc = px as f64 / 144.0;
                cr.scale(sc, sc);
                cr.translate(72.0, 72.0);
                let col = |cr: &cairo::Context, h: u32| cr.set_source_rgb(((h >> 16) & 255) as f64 / 255.0, ((h >> 8) & 255) as f64 / 255.0, (h & 255) as f64 / 255.0);
                for index in 0..layout::FAN.blades {
                    let _ = cr.save();
                    cr.rotate(index as f64 / layout::FAN.blades as f64 * std::f64::consts::TAU);
                    cr.move_to(-5.0, -17.0);
                    cr.curve_to(-8.0, -41.0, -2.0, -58.0, 15.0, -69.0);
                    cr.curve_to(23.0, -67.0, 33.0, -63.0, 38.0, -58.0);
                    cr.curve_to(22.0, -54.0, 13.0, -31.0, 5.0, -17.0);
                    cr.close_path();
                    finish(&cr, (-6.0, -39.0), (20.0, -26.0), &[(0.0, 0x59636e), (0.25, 0x353c47), (0.8, 0x171b23), (1.0, 0x0b0e12)]);
                    let _ = cr.fill_preserve();
                    col(&cr, 0x0d1015);
                    cr.set_line_width(0.8);
                    let _ = cr.stroke();
                    cr.move_to(-4.0, -27.0);
                    cr.curve_to(-4.0, -43.0, 1.0, -57.0, 15.0, -67.5);
                    cr.line_to(26.0, -63.5);
                    col(&cr, 0x737e89);
                    let _ = cr.stroke();
                    let _ = cr.restore();
                }
                for (radius, color) in [(22.0, 0x101319), (20.8, 0x596472), (19.6, 0x252c35), (17.3, 0x0f1318)] {
                    cr.arc(0.0, 0.0, radius, 0.0, std::f64::consts::TAU);
                    col(&cr, color);
                    let _ = cr.fill();
                }
                cr.arc(0.0, 0.0, 16.0, 0.0, std::f64::consts::TAU);
                finish(&cr, (-12.0, -12.0), (12.0, 12.0), &[(0.0, 0x69727c), (0.45, 0x343b46), (1.0, 0x161a21)]);
                let _ = cr.fill();
                cr.move_to(-7.0, 6.0);
                cr.line_to(0.0, -8.0);
                cr.line_to(7.0, 6.0);
                cr.close_path();
                col(&cr, 0xa1aab3);
                cr.set_line_width(1.6);
                cr.set_line_join(cairo::LineJoin::Round);
                let _ = cr.stroke();
            }
            surf.flush();
            let stride = surf.stride() as usize;
            let data = surf.take_data().ok()?.to_vec();
            let bytes = glib::Bytes::from_owned(data);
            let tex: gdk::Texture = gdk::MemoryTexture::new(px, px, gdk::MemoryFormat::B8g8r8a8Premultiplied, &bytes, stride).upcast();
            *self.rotor.borrow_mut() = Some((px, tex.clone()));
            Some(tex)
        }

        /// Kortet uten lys og viftehjul (brakett, kretskort, kontakter,
        /// deksel, navnet og viftehusene), tegnet med cairo én gang per størrelse.
        fn card(&self, px_w: i32) -> Option<gdk::Texture> {
            if let Some((p, t)) = self.card.borrow().as_ref()
                && *p == px_w
            {
                return Some(t.clone());
            }
            use gtk::cairo;
            let px_h = (px_w as f32 * VH / VW).ceil() as i32;
            let surf = cairo::ImageSurface::create(cairo::Format::ARgb32, px_w, px_h).ok()?;
            {
                let cr = cairo::Context::new(&surf).ok()?;
                let sc = px_w as f64 / VW as f64;
                cr.scale(sc, sc);
                let col = |h: u32| cr.set_source_rgb(((h >> 16) & 255) as f64 / 255.0, ((h >> 8) & 255) as f64 / 255.0, (h & 255) as f64 / 255.0);
                let rr = |x: f64, y: f64, w: f64, h: f64, r: f64| {
                    cr.new_sub_path();
                    cr.arc(x + w - r, y + r, r, -PI as f64 / 2.0, 0.0);
                    cr.arc(x + w - r, y + h - r, r, 0.0, PI as f64 / 2.0);
                    cr.arc(x + r, y + h - r, r, PI as f64 / 2.0, PI as f64);
                    cr.arc(x + r, y + r, r, PI as f64, 1.5 * PI as f64);
                    cr.close_path();
                };
                let fill = |h: u32| {
                    col(h);
                    let _ = cr.fill();
                };
                // Brakett
                rr(10.0, 22.0, 20.0, 226.0, 3.0);
                finish(&cr, (10.0, 0.0), (30.0, 0.0), &[(0.0, 0xa2aab3), (0.2, 0x454c55), (0.88, 0x626a75), (1.0, 0x252a30)]);
                let _ = cr.fill();
                rr(27.0, 40.0, 16.0, 165.0, 2.0);
                fill(0x373f48);
                for (y, h) in [(40.0, 36.0), (86.0, 36.0), (132.0, 20.0)] {
                    rr(15.0, y, 10.0, h, 2.0);
                    fill(0x0b0d10);
                }
                for i in 0..7 {
                    rr(16.0, 162.0 + i as f64 * 10.0, 8.0, 5.0, 1.0);
                    fill(0x1a1f25);
                }
                // Kretskortkant og kontaktfingre
                let [board, trace, via, hole, tab] = match self.mask.get() {
                    Mask::Black => [0x23272d, 0x4a4038, 0x857558, 0x0a0b0d, 0x101215],
                    Mask::Green => [0x1c332e, 0x385a50, 0x66867b, 0x0a1512, 0x0d1a14],
                };
                rr(34.0, 214.0, 580.0, 16.0, 2.0);
                fill(board);
                let sx = 580.0 / layout::PCB.1;
                for pair in layout::lane_pairs(false) {
                    for contact in pair {
                        let start = 34.0 + contact * sx;
                        cr.move_to(start, 230.0);
                        cr.line_to(start, 225.0);
                        cr.line_to(start + 5.0, 220.0);
                        cr.line_to(start + 5.0, 217.0);
                    }
                }
                col(trace);
                cr.set_line_width(0.7);
                let _ = cr.stroke();
                for index in 0..65 {
                    let cx = 40.0 + 8.8 * f64::from(index);
                    if !(135.0..337.0).contains(&cx) {
                        cr.arc(cx, 226.0, 0.95, 0.0, TAU as f64);
                        fill(via);
                        cr.arc(cx, 226.0, 0.47, 0.0, TAU as f64);
                        fill(hole);
                    }
                }
                let edge = layout::FINGERS;
                for (x0, x1) in [edge.tab_a, edge.tab_b] {
                    rr(34.0 + x0 * sx, 228.0, (x1 - x0) * sx, 2.0 - edge.y0 * sx, 0.8);
                    fill(tab);
                }
                finish(&cr, (0.0, 231.0), (0.0, 247.0), &[(0.0, 0x96682e), (0.37, 0xffdf90), (1.0, 0xb47a34)]);
                for x in layout::finger_xs() {
                    let [x0, y0, x1, y1] = layout::finger_rect(x);
                    rr(34.0 + x0 * sx, 230.0 - y1 * sx, (x1 - x0) * sx, (y1 - y0) * sx, 0.25);
                }
                let _ = cr.fill();
                // Strømkontakter
                for socket in &layout::POWER {
                    let x = 34.0 + sx * socket.x0;
                    let w = sx * (socket.x1 - socket.x0);
                    rr(x, 14.0, w, 23.0, 2.0);
                    col(0x15191e);
                    let _ = cr.fill_preserve();
                    col(0x606873);
                    cr.set_line_width(1.0);
                    let _ = cr.stroke();
                    let pitch = w / (socket.pins / 2) as f64;
                    for column in 0..socket.pins / 2 {
                        let left = x + column as f64 * pitch;
                        rr(left + 1.5, 17.0, pitch - 3.0, 11.0, 1.0);
                        fill(0x353a40);
                        rr(left + 2.5, 18.0, pitch - 5.0, 9.0, 1.0);
                        fill(0x101318);
                    }
                    rr(x + w / 2.0 - 5.0, 11.5, 10.0, 6.0, 1.0);
                    fill(0x535c66);
                }
                // Deksel
                cr.move_to(34.0, 34.0);
                for (x, y) in [(600.0, 34.0), (630.0, 62.0), (630.0, 196.0), (612.0, 216.0), (58.0, 216.0), (34.0, 196.0)] {
                    cr.line_to(x, y);
                }
                cr.close_path();
                finish(&cr, (0.0, 34.0), (0.0, 216.0), &[(0.0, 0x39404a), (0.48, 0x20252c), (1.0, 0x14181e)]);
                let _ = cr.fill_preserve();
                col(0x626b76);
                cr.set_line_width(1.5);
                let _ = cr.stroke();
                for side in [1.0, -1.0] {
                    let _ = cr.save();
                    cr.translate(332.0, 0.0);
                    cr.scale(side, 1.0);
                    let facet = |color, points: &[(f64, f64)]| {
                        cr.move_to(points[0].0, points[0].1);
                        for &(horizontal, vertical) in &points[1..] {
                            cr.line_to(horizontal, vertical);
                        }
                        cr.close_path();
                        fill(color);
                    };
                    facet(0x59626c, &[(0.0, 34.0), (267.0, 34.0), (278.0, 45.0), (250.0, 45.0), (243.0, 38.0), (0.0, 38.0)]);
                    facet(0x343d48, &[(286.0, 59.0), (297.0, 65.0), (297.0, 195.0), (279.0, 215.0), (233.0, 215.0), (263.0, 191.0)]);
                    facet(0x11161d, &[(286.0, 59.0), (284.0, 180.0), (252.0, 206.0), (229.0, 206.0), (235.0, 79.0), (256.0, 58.0)]);
                    facet(0x444c56, &[(233.0, 77.0), (253.0, 57.0), (286.0, 57.0), (279.0, 64.0), (256.0, 64.0), (233.0, 87.0)]);
                    facet(0x141920, &[(0.0, 54.0), (41.0, 54.0), (58.0, 85.0), (30.0, 194.0), (0.0, 194.0)]);
                    facet(0x454e59, &[(41.0, 54.0), (51.0, 54.0), (63.0, 80.0), (33.0, 194.0), (28.0, 194.0), (56.0, 83.0)]);
                    for slot in 0..10 {
                        let top = 87.0 + f64::from(slot) * 9.0;
                        for (left, right) in [(3.0, 22.0), (244.0, 272.0)] {
                            facet(0x4a515b, &[(left, top), (right, top - 5.0), (right, top - 1.0), (left, top + 4.0)]);
                            facet(0x090c10, &[(left, top), (right, top - 5.0), (right, top - 2.5), (left, top + 2.5)]);
                        }
                    }
                    for (cx, cy) in [(258.0, 73.0), (249.0, 187.0), (18.0, 66.0), (14.0, 183.0)] {
                        for (radius, color) in [(4.5, 0x080a0e), (3.1, 0x848d97), (2.4, 0x3c444c)] {
                            cr.arc(cx, cy, radius, 0.0, TAU as f64);
                            fill(color);
                        }
                        cr.rectangle(cx - 1.8, cy - 0.5, 3.6, 1.0);
                        cr.rectangle(cx - 0.5, cy - 1.8, 1.0, 3.6);
                        fill(0x080a0e);
                    }
                    let _ = cr.restore();
                }
                rr(67.0, 39.0, 522.0, 7.0, 3.0);
                fill(0x0a0d12);
                // Navnet på dekselet (ingen logo), sperret som i SVG-en.
                let label = self.label.borrow().clone();
                cr.select_font_face("Ubuntu Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
                cr.set_font_size(9.0);
                let total: f64 = label.chars().map(|c| cr.text_extents(&c.to_string()).map(|e| e.x_advance()).unwrap_or(6.0) + 4.0).sum::<f64>() - 4.0;
                let mut x = 330.0 - total / 2.0;
                col(0x9ba5b0);
                for c in label.chars() {
                    let t = c.to_string();
                    cr.move_to(x, 210.0);
                    let _ = cr.show_text(&t);
                    x += cr.text_extents(&t).map(|e| e.x_advance()).unwrap_or(6.0) + 4.0;
                }
                // Viftehusene
                for cx in CENTERS.map(f64::from) {
                    cr.new_sub_path();
                    cr.arc(cx, 128.0, 82.0, 0.0, TAU as f64);
                    col(0x0c0e11);
                    let _ = cr.fill_preserve();
                    finish(&cr, (cx, 46.0), (cx, 210.0), &[(0.0, 0x11151a), (0.65, 0x454c55), (1.0, 0x6c7481)]);
                    cr.set_line_width(2.0);
                    let _ = cr.stroke();
                    cr.new_sub_path();
                    cr.arc(cx, 128.0, 72.0, 0.0, TAU as f64);
                    let _ = cr.save();
                    cr.clip();
                    col(0x0b0d10);
                    let _ = cr.paint();
                    for offset in -20..=20 {
                        let left = cx + f64::from(offset) * 3.6;
                        cr.rectangle(left, 56.0, 1.6, 144.0);
                        fill(0x30373e);
                        cr.rectangle(left, 56.0, 0.6, 144.0);
                        fill(0x707981);
                    }
                    for top in [94.0, 125.0, 156.0] {
                        finish(&cr, (cx, top), (cx, top + 7.0), &[(0.0, 0x0b0f14), (0.3, 0x878887), (0.6, 0x4a4e53), (1.0, 0x101318)]);
                        cr.rectangle(cx - 72.0, top, 144.0, 7.0);
                        let _ = cr.fill();
                    }
                    let _ = cr.restore();
                }
            }
            surf.flush();
            let stride = surf.stride() as usize;
            let data = surf.take_data().ok()?.to_vec();
            let tex: gdk::Texture = gdk::MemoryTexture::new(px_w, px_h, gdk::MemoryFormat::B8g8r8a8Premultiplied, &glib::Bytes::from_owned(data), stride).upcast();
            *self.card.borrow_mut() = Some((px_w, tex.clone()));
            Some(tex)
        }

        fn draw_card(&self, s: &gtk::Snapshot, px: i32, card_px: i32) {
            if let Some(t) = self.card(card_px) {
                s.append_texture(&t, &graphene::Rect::new(0.0, 0.0, VW, VH));
            }
            // Viftehjulene: ferdige teksturer, bare dreid.
            let angles = self.spin.get().angle;
            for (fi, cx) in CENTERS.iter().enumerate() {
                if let Some(tex) = self.rotor(px) {
                    s.save();
                    s.translate(&graphene::Point::new(*cx, 128.0));
                    s.rotate(angles[fi].to_degrees());
                    s.append_texture(&tex, &graphene::Rect::new(-72.0, -72.0, 144.0, 144.0));
                    s.restore();
                }
            }
            let spill = |index, offset, opacity| {
                let mut color = self.led(index);
                color.set_alpha(opacity * color.red().max(color.green()).max(color.blue()).sqrt());
                gsk::ColorStop::new(offset, color)
            };
            for (index, center) in CENTERS.into_iter().enumerate() {
                let first = 20 + index * layout::RING_LEDS;
                let stops = [(0.0, 0.0), (0.48, 0.0), (0.75, 0.14), (0.82, 0.52), (0.89, 0.12), (1.0, 0.0)]
                    .map(|(offset, opacity)| spill(first, offset, opacity));
                s.append_radial_gradient(&graphene::Rect::new(center - 94.0, 34.0, 188.0, 188.0),
                    &graphene::Point::new(center, 128.0), 94.0, 94.0, 0.0, 1.0, &stops);
            }
            let stops = [(0.0, 0.0), (0.4, 0.16), (0.5, 0.55), (0.6, 0.2), (1.0, 0.0)]
                .map(|(offset, opacity)| spill(0, offset, opacity));
            s.append_linear_gradient(&graphene::Rect::new(70.0, 29.0, 516.0, 26.0),
                &graphene::Point::new(70.0, 29.0), &graphene::Point::new(70.0, 55.0), &stops);
            // Lysringene: 2 × 18 buer (stiene lages én gang).
            if self.arcs.borrow().is_empty() {
                let mut v = Vec::with_capacity(36);
                for cx in CENTERS {
                    let (cy, r) = (128.0, 77.0);
                    for i in 0..18 {
                        let a0 = i as f32 / 18.0 * TAU - PI / 2.0 + 0.03;
                        let a1 = (i + 1) as f32 / 18.0 * TAU - PI / 2.0 - 0.03;
                        let b = gsk::PathBuilder::new();
                        b.move_to(cx + a0.cos() * r, cy + a0.sin() * r);
                        for k in 1..=4 {
                            let a = a0 + (a1 - a0) * k as f32 / 4.0;
                            b.line_to(cx + a.cos() * r, cy + a.sin() * r);
                        }
                        v.push(b.to_path());
                    }
                }
                *self.arcs.borrow_mut() = v;
            }
            let st = gsk::Stroke::new(3.5);
            let core = gsk::Stroke::new(1.25);
            st.set_line_cap(gsk::LineCap::Round);
            let highlight = |index| {
                let color = self.led(index);
                let peak = color.red().max(color.green()).max(color.blue());
                gdk::RGBA::new(peak, peak, peak, 0.36 * peak)
            };
            for (i, p) in self.arcs.borrow().iter().enumerate() {
                s.append_stroke(p, &st, &self.led(20 + i));
                s.append_stroke(p, &core, &highlight(20 + i));
            }
            // Lyslisten langs toppen.
            let (x0, x1) = (70.0, 586.0);
            let seg = (x1 - x0) / 20.0;
            for i in 0..20 {
                let r = graphene::Rect::new(x0 + i as f32 * seg + 1.2, 40.0, seg - 2.4, 4.5);
                s.push_rounded_clip(&gsk::RoundedRect::from_rect(r, 2.0));
                s.append_color(&self.led(i), &r);
                s.append_color(&highlight(i), &graphene::Rect::new(r.x(), 41.5, r.width(), 1.5));
                s.pop();
            }
        }
    }
}

glib::wrapper! {
    pub struct FlatCard(ObjectSubclass<imp::Flat>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl FlatCard {
    pub fn new(label: &str) -> FlatCard {
        let f: FlatCard = glib::Object::new();
        f.set_hexpand(true);
        f.set_vexpand(true);
        *f.imp().label.borrow_mut() = label.to_uppercase();
        f.update_property(&[gtk::accessible::Property::Label(rigg_core::tr!("Skjermkortets lys, sett forfra"))]);
        f
    }

    pub fn set_mask(&self, mask: Mask) {
        if self.imp().mask.replace(mask) != mask {
            self.imp().card.borrow_mut().take();
            self.queue_draw();
        }
    }

    /// Fargene fra motoren, med pust og sonedemping.
    pub fn set_lights(&self, e: &crate::rgb::Engine, ambient_on: bool) {
        let mut l = [0.0f32; 168];
        for i in 0..56 {
            let c = e.shown(i);
            l[i * 3..i * 3 + 3].copy_from_slice(&c);
        }
        let amb = (e.ambient.unwrap_or([0.0; 3]), e.ambient_a, ambient_on);
        let changed = *self.imp().leds.borrow() != l || self.imp().ambient.get() != amb;
        if changed {
            *self.imp().leds.borrow_mut() = l;
            self.imp().ambient.set(amb);
            self.queue_draw();
        }
    }

    pub fn spin_angle(&self) -> [f32; 2] {
        self.imp().spin.get().angle
    }

    pub fn spin_like(&self, fans: [super::fans::Fan; 2]) {
        let mut spin = self.imp().spin.get();
        spin.set(fans);
        self.imp().spin.set(spin);
    }

    /// Hjulene `dt` sekunder videre. Vinkelen følger hele tiden, også når
    /// bildet bare tegnes hvert `interval` sekund. Gir `true` så lenge noe dreier.
    pub fn advance_fans(&self, dt: f32, moving: bool, interval: f32) -> bool {
        let mut spin = self.imp().spin.get();
        let turning = spin.advance(dt, moving);
        self.imp().spin.set(spin);
        let since = self.imp().since_draw.get() + dt;
        if turning && since >= interval {
            self.imp().since_draw.set(0.0);
            self.queue_draw();
        } else {
            self.imp().since_draw.set(since);
        }
        turning
    }
}
