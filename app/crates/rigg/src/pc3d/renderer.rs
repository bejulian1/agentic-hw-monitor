//! GL-delen av PC-modellen: `glow` mot GLES 3.0 i en `GtkGLArea`.
//!
//! Passene i ett bilde:
//! 1. Skyggekart fra hovedlyset, bare når lyset eller en del som kaster skygge
//!    har flyttet seg. Zoom, vipping og vifter gir ikke et nytt.
//! 2. Ugjennomsiktige deler. Perforerte plater bruker alfa til dekning, så
//!    hullene er rene også på avstand. I den termiske visningen skinner de
//!    målte delene svakt gjennom det som står foran.
//! 3. Gulvet med skygge og målestokk.
//! 4. Støvfilter og glass, bakerst først.
//! 5. Luftstrømmen, svakere der den går bak noe.
//! 6. Konturen rundt den valgte delen og delen under pekeren, tegnet fra en
//!    egen maske, så delen kan følges også når noe står foran.
//!
//! Alle bitene ligger i noen få buffere (`batch`), og matrisene deres i én
//! tabell. Plukking tegner bare én piksel med delens nummer.

use super::batch::{self, Batch, SLOTS, Shared, Span, Vertex};
use super::model::{MATS, MatDef};
use super::textures::{Image, Tex};
use super::{flow, heat};
use glam::{Mat4, Vec3, Vec4};
use glow::HasContext;
use std::collections::HashMap;

const SHADOW: i32 = 2048;
pub const MAX_LEDS: usize = 8;

// Flaggene i `look.w` (pieces.glsl): hvilke pass biten er med i.
const SOLID: u32 = 1;
const HEAT: u32 = 2;
const CLEAR: u32 = 4;
const CAST: u32 = 8;
const MARK: u32 = 16;
const PICK: u32 = 32;
const SELECTED: u32 = 64;
const HOVERED: u32 = 128;

/// Formen på varmen gjennom det som står foran: hvor mye den dekker.
const XRAY: f32 = 0.42;

fn src(name: &str) -> String {
    let s = match name {
        "main.vert" => include_str!("../../../../data/pc3d/main.vert"),
        "main.frag" => include_str!("../../../../data/pc3d/main.frag"),
        "depth.vert" => include_str!("../../../../data/pc3d/depth.vert"),
        "depth.frag" => include_str!("../../../../data/pc3d/depth.frag"),
        "floor.vert" => include_str!("../../../../data/pc3d/floor.vert"),
        "floor.frag" => include_str!("../../../../data/pc3d/floor.frag"),
        "quad.vert" => include_str!("../../../../data/pc3d/quad.vert"),
        "flow.vert" => include_str!("../../../../data/pc3d/flow.vert"),
        "flow.frag" => include_str!("../../../../data/pc3d/flow.frag"),
        _ => include_str!("../../../../data/pc3d/outline.frag"),
    };
    s.replace("#include pieces.glsl\n", include_str!("../../../../data/pc3d/pieces.glsl"))
}

fn bytes<T>(v: &[T]) -> &[u8] {
    // SAFETY: brukes bare med f32, u32 og `Vertex`, som ikke har utfylling.
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast::<u8>(), std::mem::size_of_val(v)) }
}

struct Prog {
    p: glow::NativeProgram,
    u: HashMap<String, glow::UniformLocation>,
}

impl Prog {
    fn u(&self, n: &str) -> Option<&glow::UniformLocation> {
        self.u.get(n)
    }
}

/// Et sett med biter i ett hjørnebuffer (`batch`).
struct Geo {
    vao: glow::NativeVertexArray,
    vbo: glow::NativeBuffer,
    ibo: glow::NativeBuffer,
    spans: Vec<Span>,
    /// Nett flere biter deler, med hver sin liste over plasser.
    shared: Vec<(glow::NativeVertexArray, glow::NativeBuffer, Shared)>,
}

/// Lysene (følger kameraets dreining).
#[derive(Clone, Copy, PartialEq)]
pub struct Lights {
    pub key: [f32; 3],
    pub key_col: [f32; 3],
    pub fill: [f32; 3],
    pub fill_col: [f32; 3],
    pub rim: [f32; 3],
    pub rim_col: [f32; 3],
    pub sky: [f32; 3],
    pub ground: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MeshRef {
    Piece(usize),
    /// En bit av komponenten som er åpnet.
    Inner(usize),
    /// Slangene og kablene, som lages på nytt når delene glir.
    Rope(usize),
}

pub struct Draw {
    pub mesh: MeshRef,
    pub model: Mat4,
    /// Matrisen uten viftas omdreining, og skiven den går i: radius og
    /// utstrekning langs aksen. Skyggen og endringene måles mot disse.
    pub still: Mat4,
    pub disc: Option<[f32; 3]>,
    /// Fargen til den målte temperaturen (lineær). Fjerde tall er 1 når delen
    /// er målt.
    pub heat: [f32; 4],
    /// 0 ugjennomsiktig, 1 filter, 2 glass.
    pub pass: u8,
    /// Synlighet 0–1 mens delen tones inn eller ut.
    pub fade: f32,
    pub highlight: f32,
    pub depth: f32,
    /// Delens nummer + 1, eller 0 for det som ikke kan pekes på.
    pub pick: u32,
    pub cast: bool,
    pub selected: bool,
    pub hovered: bool,
}

pub struct Frame {
    pub draws: Vec<Draw>,
    pub view_proj: Mat4,
    pub cam: [f32; 3],
    pub lights: Lights,
    pub accent: [f32; 3],
    /// Aksentlyset (lineært) og punktene det sitter i, med rekkevidde.
    pub led: [f32; 3],
    pub leds: Vec<[f32; 4]>,
    pub floor: ([f32; 3], f32, f32),
    pub bg: [f32; 3],
    pub center: [f32; 3],
    pub radius: f32,
    pub scale: f32,
    /// Hvor langt den termiske visningen er tonet inn (0–1).
    pub heat: f32,
    /// Det samme for luftstrømmen, og hvor langt pilene har gått (mm).
    pub flow: f32,
    pub phase: f32,
}

/// Hva som må tegnes på nytt siden forrige bilde.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Redraw {
    Nothing,
    /// Bare viftene har gått videre: rektangelet rundt dem (x, y, bredde,
    /// høyde, y nedenfra som i GL).
    Part([i32; 4]),
    All,
}

impl Frame {
    /// Sammenligner med bildet som sist ble tegnet i samme størrelse.
    pub fn since(&self, old: &Frame, w: i32, h: i32) -> Redraw {
        let same = self.view_proj == old.view_proj
            && self.cam == old.cam
            && self.lights == old.lights
            && self.accent == old.accent
            && self.led == old.led
            && self.leds == old.leds
            && self.floor == old.floor
            && self.bg == old.bg
            && (self.center, self.radius, self.scale) == (old.center, old.radius, old.scale)
            && (self.heat, self.flow) == (old.heat, old.flow)
            // Pilene går gjennom hele bildet.
            && (self.flow <= 0.0 || self.phase == old.phase)
            && self.draws.len() == old.draws.len();
        if !same {
            return Redraw::All;
        }
        let (mut lo, mut hi) = (glam::Vec2::INFINITY, glam::Vec2::NEG_INFINITY);
        for (a, b) in self.draws.iter().zip(&old.draws) {
            let look = |d: &Draw| (d.mesh, d.still, d.disc, d.heat, d.pass, d.fade, d.highlight, d.pick, d.cast, d.selected, d.hovered);
            if look(a) != look(b) {
                return Redraw::All;
            }
            if a.model == b.model {
                continue;
            }
            let Some([r, z0, z1]) = a.disc else { return Redraw::All };
            let m = self.view_proj * a.still;
            for i in 0..8 {
                let c = m * Vec4::new(if i & 1 == 0 { -r } else { r }, if i & 2 == 0 { -r } else { r }, if i & 4 == 0 { z0 } else { z1 }, 1.0);
                // Bak kameraet: ingen trygg ramme.
                if c.w < 1e-3 {
                    return Redraw::All;
                }
                let p = glam::Vec2::new((c.x / c.w * 0.5 + 0.5) * w as f32, (c.y / c.w * 0.5 + 0.5) * h as f32);
                (lo, hi) = (lo.min(p), hi.max(p));
            }
        }
        if lo.x > hi.x {
            return Redraw::Nothing;
        }
        // Plass til kantutjevningen og konturen rundt en valgt del.
        let pad = 3.0 + 6.0 * self.scale;
        let x0 = ((lo.x - pad).floor().max(0.0) as i32).min(w);
        let y0 = ((lo.y - pad).floor().max(0.0) as i32).min(h);
        let x1 = ((hi.x + pad).ceil().min(w as f32) as i32).max(x0);
        let y1 = ((hi.y + pad).ceil().min(h as f32) as i32).max(y0);
        if x1 == x0 || y1 == y0 { Redraw::Nothing } else { Redraw::Part([x0, y0, x1 - x0, y1 - y0]) }
    }
}

struct Target {
    fbo: glow::NativeFramebuffer,
    color: glow::NativeRenderbuffer,
    depth: glow::NativeRenderbuffer,
    w: i32,
    h: i32,
}

/// Tabellen over bitene, slik skyggeleggeren leser den (std140).
#[repr(C)]
#[derive(Clone, Copy)]
struct Slot {
    rows: [[f32; 4]; 3],
    look: [f32; 4],
    heat: [f32; 4],
}

const EMPTY: Slot = Slot { rows: [[0.0; 4]; 3], look: [0.0; 4], heat: [0.0; 4] };

/// Det skyggekartet sist ble tegnet av.
#[derive(PartialEq)]
pub(super) struct Cast {
    lvp: Mat4,
    /// Hvilke nett som var lastet opp.
    version: u32,
    draws: Vec<(MeshRef, Mat4)>,
}

impl Cast {
    pub(super) fn of(f: &Frame, version: u32) -> Cast {
        let (k, c) = (Vec3::from(f.lights.key), Vec3::from(f.center));
        let up = if k.y.abs() > 0.95 { Vec3::Z } else { Vec3::Y };
        let view = Mat4::look_at_rh(c + k * f.radius * 2.0, c, up);
        let lvp = Mat4::orthographic_rh_gl(-f.radius, f.radius, -f.radius, f.radius, f.radius * 0.5, f.radius * 3.5) * view;
        // Viftene kaster den samme skyggen hele runden rundt.
        Cast { lvp, version, draws: f.draws.iter().filter(|d| d.cast).map(|d| (d.mesh, d.still)).collect() }
    }
}

struct Mask {
    fbo: glow::NativeFramebuffer,
    tex: glow::NativeTexture,
    w: i32,
    h: i32,
}

pub struct Renderer {
    gl: glow::Context,
    main: Prog,
    depth: Prog,
    floor: Prog,
    outline: Prog,
    shadow_tex: glow::NativeTexture,
    shadow_fbo: glow::NativeFramebuffer,
    pick_fbo: glow::NativeFramebuffer,
    pick_rb: [glow::NativeRenderbuffer; 2],
    quad_vao: glow::NativeVertexArray,
    quad_buf: glow::NativeBuffer,
    msaa: Option<Target>,
    mask: Option<Mask>,
    samples: i32,
    /// Eget mål når bildet leses tilbake til GTK (`screen`).
    own: Option<Target>,
    flow: Prog,
    flow_vao: glow::NativeVertexArray,
    flow_buf: [glow::NativeBuffer; 2],
    flow_n: i32,
    ubo: glow::NativeBuffer,
    slots: Vec<Slot>,
    flags: Vec<u32>,
    lvp: Mat4,
    cast: Option<Cast>,
    version: u32,
    /// Skyggekart tegnet siden start (tester og måling).
    pub shadows: u32,
    /// Øker hver gang noe lastes opp, så et eldre bilde ikke lenger gjelder.
    pub changes: u32,
    /// Maskinen, slangene og den åpnede komponenten, i tegnerekkefølge. Den
    /// siste er bare lastet opp så lenge den er åpen.
    geo: [Option<Geo>; 3],
    textures: HashMap<Tex, (glow::NativeTexture, i32, i32)>,
    /// Kan bildet leses rett ut som BGRA (cairos rekkefølge)?
    pub bgra: bool,
}

fn compile(gl: &glow::Context, vs: &str, fs: &str) -> Result<Prog, String> {
    // SAFETY: GL-kall med gjeldende kontekst; ressursene eies av Renderer.
    unsafe {
        let p = gl.create_program()?;
        let mut shaders = Vec::new();
        for (ty, s) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
            let sh = gl.create_shader(ty)?;
            gl.shader_source(sh, &src(s));
            gl.compile_shader(sh);
            if !gl.get_shader_compile_status(sh) {
                return Err(format!("{s}: {}", gl.get_shader_info_log(sh)));
            }
            gl.attach_shader(p, sh);
            shaders.push(sh);
        }
        gl.link_program(p);
        if !gl.get_program_link_status(p) {
            return Err(format!("{vs}+{fs}: {}", gl.get_program_info_log(p)));
        }
        for sh in shaders {
            gl.detach_shader(p, sh);
            gl.delete_shader(sh);
        }
        if let Some(i) = gl.get_uniform_block_index(p, "Pieces") {
            gl.uniform_block_binding(p, i, 0);
        }
        let mut u = HashMap::new();
        for i in 0..gl.get_active_uniforms(p) {
            if let Some(a) = gl.get_active_uniform(p, i)
                && let Some(loc) = gl.get_uniform_location(p, &a.name)
            {
                u.insert(a.name.trim_end_matches("[0]").to_string(), loc);
            }
        }
        Ok(Prog { p, u })
    }
}

/// Peker ut feltene i [`Vertex`] for bufferet som er bundet.
unsafe fn attributes(gl: &glow::Context) {
    let size = std::mem::size_of::<Vertex>() as i32;
    // SAFETY: kalleren har bundet et VAO og bufferet; feltene er de i Vertex.
    unsafe {
        gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, size, 0);
        gl.vertex_attrib_pointer_f32(1, 4, glow::SHORT, true, size, 12);
        gl.vertex_attrib_pointer_f32(2, 2, glow::FLOAT, false, size, 20);
        gl.vertex_attrib_pointer_i32(3, 1, glow::UNSIGNED_SHORT, size, 28);
        gl.vertex_attrib_pointer_i32(4, 1, glow::UNSIGNED_SHORT, size, 30);
        (0..5).for_each(|i| gl.enable_vertex_attrib_array(i));
    }
}

fn upload(gl: &glow::Context, b: &Batch, usage: u32) -> Result<Geo, String> {
    // SAFETY: GL-kall med gjeldende kontekst; dataene lever under kallene.
    unsafe {
        let (vao, vbo, ibo) = (gl.create_vertex_array()?, gl.create_buffer()?, gl.create_buffer()?);
        gl.bind_vertex_array(Some(vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&b.verts), usage);
        attributes(gl);
        gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ibo));
        gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(&b.idx), usage);
        let mut shared = Vec::with_capacity(b.shared.len());
        for s in &b.shared {
            let (va, list) = (gl.create_vertex_array()?, gl.create_buffer()?);
            gl.bind_vertex_array(Some(va));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            attributes(gl);
            // Plassen kommer fra listen, én per instans.
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(list));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&s.slots), glow::STATIC_DRAW);
            gl.vertex_attrib_pointer_i32(4, 1, glow::UNSIGNED_INT, 0, 0);
            gl.vertex_attrib_divisor(4, 1);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ibo));
            shared.push((va, list, s.clone()));
        }
        gl.bind_vertex_array(None);
        Ok(Geo { vao, vbo, ibo, spans: b.spans.clone(), shared })
    }
}

fn drop_geo(gl: &glow::Context, g: Geo) {
    // SAFETY: GL-kall med gjeldende kontekst; bufferne brukes ikke etterpå.
    unsafe {
        gl.delete_vertex_array(g.vao);
        gl.delete_buffer(g.vbo);
        gl.delete_buffer(g.ibo);
        for (va, b, _) in g.shared {
            gl.delete_vertex_array(va);
            gl.delete_buffer(b);
        }
    }
}

fn drop_target(gl: &glow::Context, t: Target) {
    // SAFETY: GL-kall med gjeldende kontekst; målet brukes ikke etterpå.
    unsafe {
        gl.delete_framebuffer(t.fbo);
        gl.delete_renderbuffer(t.color);
        gl.delete_renderbuffer(t.depth);
    }
}

/// Et mål med farge, dybde og sjablong, med `samples` prøver per piksel.
fn target(gl: &glow::Context, w: i32, h: i32, samples: i32) -> Option<Target> {
    // SAFETY: GL-kall med gjeldende kontekst.
    unsafe {
        let (fbo, color, depth) = (gl.create_framebuffer().ok()?, gl.create_renderbuffer().ok()?, gl.create_renderbuffer().ok()?);
        for (rb, format) in [(color, glow::RGBA8), (depth, glow::DEPTH24_STENCIL8)] {
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(rb));
            gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, samples, format, w, h);
        }
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, Some(color));
        gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_STENCIL_ATTACHMENT, glow::RENDERBUFFER, Some(depth));
        let t = Target { fbo, color, depth, w, h };
        if gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE {
            Some(t)
        } else {
            drop_target(gl, t);
            None
        }
    }
}

fn fbo_binding(gl: &glow::Context) -> Option<glow::NativeFramebuffer> {
    // SAFETY: lesing av GL-tilstand med gjeldende kontekst.
    let id = unsafe { gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING) };
    std::num::NonZeroU32::new(id as u32).map(glow::NativeFramebuffer)
}

impl Renderer {
    /// Lager programmene og bufferne. Feiler hvis skyggeleggerne ikke kompilerer.
    pub fn new(gl: glow::Context) -> Result<Renderer, String> {
        // Lages midt i et bilde: målet GTK har bundet, må stå igjen etterpå,
        // ellers havner det første bildet i feil buffer.
        let target = fbo_binding(&gl);
        // SAFETY: GL-kall med gjeldende kontekst.
        unsafe {
            let main = compile(&gl, "main.vert", "main.frag")?;
            let depth = compile(&gl, "depth.vert", "depth.frag")?;
            let floor = compile(&gl, "floor.vert", "floor.frag")?;
            let outline = compile(&gl, "quad.vert", "outline.frag")?;
            let flow = compile(&gl, "flow.vert", "flow.frag")?;
            let shadow_tex = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(shadow_tex));
            gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::DEPTH_COMPONENT24, SHADOW, SHADOW);
            for (k, v) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_COMPARE_MODE, glow::COMPARE_REF_TO_TEXTURE),
                (glow::TEXTURE_COMPARE_FUNC, glow::LEQUAL),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
            }
            let shadow_fbo = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(shadow_fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::TEXTURE_2D, Some(shadow_tex), 0);
            gl.draw_buffers(&[glow::NONE]);
            gl.read_buffer(glow::NONE);
            let pc = gl.create_renderbuffer()?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(pc));
            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, 1, 1);
            let pd = gl.create_renderbuffer()?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(pd));
            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, 1, 1);
            let pick_fbo = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(pick_fbo));
            gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, Some(pc));
            gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(pd));
            gl.bind_framebuffer(glow::FRAMEBUFFER, target);
            let quad_vao = gl.create_vertex_array()?;
            gl.bind_vertex_array(Some(quad_vao));
            let quad_buf = gl.create_buffer()?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(quad_buf));
            let q: [f32; 12] = [-1.0, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 1.0];
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&q), glow::STATIC_DRAW);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 0, 0);
            gl.bind_vertex_array(None);
            let flow_vao = gl.create_vertex_array()?;
            let flow_buf = [gl.create_buffer()?, gl.create_buffer()?];
            gl.bind_vertex_array(Some(flow_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(flow_buf[0]));
            let size = (flow::STRIDE * 4) as i32;
            for (i, n, at) in [(0, 3, 0), (1, 3, 12), (2, 4, 24)] {
                gl.vertex_attrib_pointer_f32(i, n, glow::FLOAT, false, size, at);
                gl.enable_vertex_attrib_array(i);
            }
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(flow_buf[1]));
            gl.bind_vertex_array(None);
            let ubo = gl.create_buffer()?;
            // Dette endrer seg aldri, så det settes bare her.
            gl.use_program(Some(main.p));
            for (i, name) in [(0, "u_board"), (1, "u_atlas"), (2, "u_lcd"), (3, "u_shadow"), (4, "u_tags")] {
                gl.uniform_1_i32(main.u(name), i);
            }
            gl.uniform_1_f32(main.u("u_shadowTexel"), 1.0 / SHADOW as f32);
            gl.use_program(Some(floor.p));
            gl.uniform_1_i32(floor.u("u_shadow"), 3);
            gl.uniform_1_f32(floor.u("u_shadowTexel"), 1.0 / SHADOW as f32);
            gl.uniform_1_f32(floor.u("u_light"), 1.0);
            gl.use_program(Some(outline.p));
            gl.uniform_1_i32(outline.u("u_mask"), 0);
            gl.use_program(Some(flow.p));
            gl.uniform_3_f32_slice(flow.u("u_air"), &[heat::air(0.0), heat::air(0.5), heat::air(1.0)].concat());
            gl.uniform_1_f32(flow.u("u_half"), flow::HALF);
            gl.uniform_1_f32(flow.u("u_gap"), flow::SPACING);
            let samples = gl.get_parameter_i32(glow::MAX_SAMPLES).clamp(0, 4);
            let bgra = gl.supported_extensions().contains("GL_EXT_read_format_bgra");
            Ok(Renderer {
                gl,
                main,
                depth,
                floor,
                outline,
                shadow_tex,
                shadow_fbo,
                pick_fbo,
                pick_rb: [pc, pd],
                quad_vao,
                quad_buf,
                msaa: None,
                mask: None,
                samples,
                own: None,
                flow,
                flow_vao,
                flow_buf,
                flow_n: 0,
                ubo,
                slots: vec![EMPTY; SLOTS],
                flags: vec![0; SLOTS],
                lvp: Mat4::IDENTITY,
                cast: None,
                version: 0,
                shadows: 0,
                changes: 0,
                geo: [None, None, None],
                textures: HashMap::new(),
                bgra,
            })
        }
    }

    fn set_geo(&mut self, i: usize, b: &Batch, usage: u32) -> Result<(), String> {
        self.version = self.version.wrapping_add(1);
        self.changes = self.changes.wrapping_add(1);
        if let Some(g) = self.geo[i].take() {
            drop_geo(&self.gl, g);
        }
        if !b.idx.is_empty() {
            self.geo[i] = Some(upload(&self.gl, b, usage)?);
        }
        Ok(())
    }

    /// Bytter hele modellen (nytt oppsett) og materialene.
    pub fn set_model(&mut self, b: &Batch, mats: &[MatDef]) -> Result<(), String> {
        self.set_geo(0, b, glow::STATIC_DRAW)?;
        let (mut a, mut c) = (Vec::with_capacity(MATS * 4), Vec::with_capacity(MATS * 4));
        for m in mats {
            a.extend_from_slice(&[m.rgb[0], m.rgb[1], m.rgb[2], m.rough]);
            c.extend_from_slice(&[m.metal, m.kind, m.glow, m.tex]);
        }
        // SAFETY: GL-kall med gjeldende kontekst; dataene lever under kallene.
        unsafe {
            self.gl.use_program(Some(self.main.p));
            self.gl.uniform_4_f32_slice(self.main.u("u_mA"), &a);
            self.gl.uniform_4_f32_slice(self.main.u("u_mB"), &c);
        }
        Ok(())
    }

    /// Laster opp innsiden av en komponent, eller frigjør den (tom).
    pub fn set_inner(&mut self, b: &Batch) -> Result<(), String> {
        self.set_geo(2, b, glow::STATIC_DRAW)
    }

    /// Slangene og kablene, som får ny form når delene glir. Bufferne brukes
    /// om igjen.
    pub fn set_ropes(&mut self, b: &Batch) -> Result<(), String> {
        let Some(g) = self.geo[1].as_mut().filter(|_| !b.idx.is_empty()) else { return self.set_geo(1, b, glow::DYNAMIC_DRAW) };
        self.version = self.version.wrapping_add(1);
        self.changes = self.changes.wrapping_add(1);
        // SAFETY: GL-kall med gjeldende kontekst; dataene lever under kallene.
        unsafe {
            self.gl.bind_vertex_array(None);
            self.gl.bind_buffer(glow::ARRAY_BUFFER, Some(g.vbo));
            self.gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&b.verts), glow::DYNAMIC_DRAW);
            // Trekantene er de samme så lenge oppsettet er det samme.
            if g.spans != b.spans {
                self.gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(g.ibo));
                self.gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(&b.idx), glow::DYNAMIC_DRAW);
                g.spans.clone_from(&b.spans);
            }
        }
        Ok(())
    }

    /// Strømningslinjene (`flow::ribbons`).
    pub fn set_flow(&mut self, verts: &[f32], idx: &[u32]) {
        self.flow_n = idx.len() as i32;
        self.changes = self.changes.wrapping_add(1);
        // SAFETY: GL-kall med gjeldende kontekst; dataene lever under kallene.
        unsafe {
            self.gl.bind_vertex_array(None);
            self.gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.flow_buf[0]));
            self.gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(verts), glow::DYNAMIC_DRAW);
            self.gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.flow_buf[1]));
            self.gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(idx), glow::DYNAMIC_DRAW);
        }
    }

    /// RGBA8 med mipmaps og anisotropi. Fargene er sRGB og gjøres lineære i
    /// skyggeleggeren. Et bilde i samme størrelse skrives i teksturen som er der.
    pub fn set_texture(&mut self, img: &Image) -> Result<(), String> {
        self.changes = self.changes.wrapping_add(1);
        let gl = &self.gl;
        let data = glow::PixelUnpackData::Slice(Some(&img.rgba));
        // SAFETY: GL-kall med gjeldende kontekst; dataene lever under kallet.
        unsafe {
            gl.active_texture(glow::TEXTURE0);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            if let Some((t, w, h)) = self.textures.get(&img.tex)
                && (*w, *h) == (img.w, img.h)
            {
                gl.bind_texture(glow::TEXTURE_2D, Some(*t));
                gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, img.w, img.h, glow::RGBA, glow::UNSIGNED_BYTE, data);
                gl.generate_mipmap(glow::TEXTURE_2D);
                return Ok(());
            }
            if let Some((old, ..)) = self.textures.remove(&img.tex) {
                gl.delete_texture(old);
            }
            let t = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(t));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, img.w, img.h, 0, glow::RGBA, glow::UNSIGNED_BYTE, data);
            gl.generate_mipmap(glow::TEXTURE_2D);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            if gl.supported_extensions().contains("GL_EXT_texture_filter_anisotropic") {
                let max = gl.get_parameter_f32(glow::MAX_TEXTURE_MAX_ANISOTROPY_EXT);
                gl.tex_parameter_f32(glow::TEXTURE_2D, glow::TEXTURE_MAX_ANISOTROPY_EXT, max.min(8.0));
            }
            self.textures.insert(img.tex, (t, img.w, img.h));
            Ok(())
        }
    }

    fn ensure_targets(&mut self, w: i32, h: i32) {
        let gl = &self.gl;
        // SAFETY: GL-kall med gjeldende kontekst.
        unsafe {
            if self.samples >= 2 && self.msaa.as_ref().is_none_or(|m| m.w != w || m.h != h) {
                if let Some(m) = self.msaa.take() {
                    drop_target(gl, m);
                }
                self.msaa = target(gl, w, h, self.samples);
                if self.msaa.is_none() {
                    self.samples = 0;
                }
            }
            if self.mask.as_ref().is_none_or(|m| m.w != w || m.h != h) {
                if let Some(m) = self.mask.take() {
                    gl.delete_framebuffer(m.fbo);
                    gl.delete_texture(m.tex);
                }
                if let (Ok(fbo), Ok(tex)) = (gl.create_framebuffer(), gl.create_texture()) {
                    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                    gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::RGBA8, w, h);
                    for (k, v) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
                        gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
                    }
                    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                    gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
                    self.mask = Some(Mask { fbo, tex, w, h });
                }
            }
        }
    }

    /// Fyller tabellen med matrisene og utseendet til bitene i bildet.
    fn fill(&mut self, f: &Frame) {
        self.slots.fill(EMPTY);
        self.flags.fill(0);
        for d in &f.draws {
            let Some(i) = slot(d.mesh) else { continue };
            let on = |b: bool, v: u32| if b { v } else { 0 };
            let kind = match (d.pass, f.heat > 0.0 && d.heat[3] > 0.5) {
                (0, false) => SOLID,
                (0, true) => HEAT,
                _ => CLEAR,
            };
            let flags = kind | on(d.cast, CAST) | on(d.selected, MARK | SELECTED) | on(d.hovered, MARK | HOVERED) | on(d.pick > 0, PICK);
            let m = d.model;
            self.flags[i] = flags;
            self.slots[i] = Slot { rows: [m.row(0).to_array(), m.row(1).to_array(), m.row(2).to_array()], look: [d.highlight, d.fade, d.pick as f32, flags as f32], heat: d.heat };
        }
        // SAFETY: GL-kall med gjeldende kontekst; tabellen lever under kallet.
        unsafe {
            self.gl.bind_buffer(glow::UNIFORM_BUFFER, Some(self.ubo));
            self.gl.buffer_data_u8_slice(glow::UNIFORM_BUFFER, std::slice::from_raw_parts(self.slots.as_ptr().cast::<u8>(), std::mem::size_of_val(&self.slots[..])), glow::STREAM_DRAW);
            self.gl.bind_buffer_base(glow::UNIFORM_BUFFER, 0, Some(self.ubo));
        }
    }

    /// Tegner alle bitene som har et av flaggene i `want`, i rekkefølge.
    unsafe fn draw_set(&self, p: &Prog, want: u32) {
        let gl = &self.gl;
        let on = |i: usize| self.flags[i] & want != 0;
        // SAFETY: kalleren har gjort konteksten og programmet gjeldende.
        unsafe {
            gl.uniform_1_i32(p.u("u_want"), want as i32);
            for g in self.geo.iter().flatten() {
                let list = batch::runs(&g.spans, on);
                if !list.is_empty() {
                    gl.bind_vertex_array(Some(g.vao));
                }
                for (first, count) in list {
                    gl.draw_elements(glow::TRIANGLES, count as i32, glow::UNSIGNED_INT, first as i32 * 4);
                }
                for (va, _, s) in g.shared.iter().filter(|s| s.2.slots.iter().any(|i| on(*i as usize))) {
                    gl.bind_vertex_array(Some(*va));
                    gl.draw_elements_instanced(glow::TRIANGLES, s.count as i32, glow::UNSIGNED_INT, s.first as i32 * 4, s.slots.len() as i32);
                }
            }
        }
    }

    /// Bitene med dybdeprogrammet (skygge, maske, varme og plukking).
    unsafe fn draw_flat(&self, vp: &Mat4, want: u32, mode: i32, alpha: f32) {
        let (gl, p) = (&self.gl, &self.depth);
        // SAFETY: kalleren har gjort konteksten gjeldende.
        unsafe {
            gl.use_program(Some(p.p));
            gl.uniform_matrix_4_f32_slice(p.u("u_vp"), false, &vp.to_cols_array());
            gl.uniform_1_i32(p.u("u_mode"), mode);
            gl.uniform_1_f32(p.u("u_alpha"), alpha);
            self.draw_set(p, want);
        }
    }

    /// Skyggekartet, når noe det er laget av, har endret seg.
    fn shadow(&mut self, f: &Frame) {
        let next = Cast::of(f, self.version);
        if self.cast.as_ref() == Some(&next) {
            return;
        }
        self.lvp = next.lvp;
        self.cast = Some(next);
        self.shadows += 1;
        let gl = &self.gl;
        // SAFETY: GL-kall med gjeldende kontekst.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.shadow_fbo));
            gl.viewport(0, 0, SHADOW, SHADOW);
            gl.depth_mask(true);
            gl.clear(glow::DEPTH_BUFFER_BIT);
            gl.color_mask(false, false, false, false);
            gl.enable(glow::POLYGON_OFFSET_FILL);
            gl.polygon_offset(1.8, 4.0);
            self.draw_flat(&self.lvp, CAST, 0, 1.0);
            gl.disable(glow::POLYGON_OFFSET_FILL);
        }
    }

    /// Tegner ett bilde i GLArea-ens buffer (bundet av GTK), `w` × `h` piksler.
    pub fn render(&mut self, f: &Frame, w: i32, h: i32) {
        let target = fbo_binding(&self.gl);
        self.ensure_targets(w, h);
        self.paint(f, w, h, target, None);
    }

    /// Tegner i et eget mål som [`Renderer::read`] kan lese. `part` begrenser
    /// tegningen til et rektangel; resten av bildet står fra forrige gang.
    pub fn render_own(&mut self, f: &Frame, w: i32, h: i32, part: Option<[i32; 4]>) -> Result<(), String> {
        let bound = fbo_binding(&self.gl);
        let mut part = part;
        if self.own.as_ref().is_none_or(|m| m.w != w || m.h != h) {
            if let Some(m) = self.own.take() {
                drop_target(&self.gl, m);
            }
            self.own = target(&self.gl, w, h, 0);
            part = None;
        }
        let own = self.own.as_ref().map(|t| t.fbo).ok_or("framebuffer")?;
        self.ensure_targets(w, h);
        self.paint(f, w, h, Some(own), part);
        // SAFETY: GL-kall med gjeldende kontekst.
        unsafe { self.gl.bind_framebuffer(glow::FRAMEBUFFER, bound) };
        Ok(())
    }

    /// Leser et rektangel av bildet fra [`Renderer::render_own`], nederste rad
    /// først, i BGRA når driveren kan det (`bgra`), ellers RGBA.
    pub fn read(&self, [x, y, w, h]: [i32; 4], out: &mut [u8]) {
        assert!(out.len() >= (w * h * 4) as usize);
        let (Some(t), gl) = (&self.own, &self.gl) else { return };
        let bound = fbo_binding(gl);
        // SAFETY: bufferen er stor nok (over), og konteksten er gjeldende.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.fbo));
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
            gl.read_pixels(x, y, w, h, if self.bgra { glow::BGRA } else { glow::RGBA }, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(out)));
            gl.bind_framebuffer(glow::FRAMEBUFFER, bound);
        }
    }

    fn paint(&mut self, f: &Frame, w: i32, h: i32, target: Option<glow::NativeFramebuffer>, part: Option<[i32; 4]>) {
        self.fill(f);
        // SAFETY: GL-kall med gjeldende kontekst.
        unsafe {
            let gl = &self.gl;
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.disable(glow::STENCIL_TEST);
        }
        self.shadow(f);
        let gl = &self.gl;
        let hot = f.heat > 0.0 && self.flags.iter().any(|v| v & HEAT != 0);
        // SAFETY: GL-kall med gjeldende kontekst (render-signalet til GLArea).
        unsafe {
            if let Some([x, y, w, h]) = part {
                gl.enable(glow::SCISSOR_TEST);
                gl.scissor(x, y, w, h);
            }
            let draw_fbo = self.msaa.as_ref().map(|m| m.fbo).or(target);
            gl.bind_framebuffer(glow::FRAMEBUFFER, draw_fbo);
            gl.viewport(0, 0, w, h);
            gl.color_mask(true, true, true, true);
            gl.depth_mask(true);
            gl.stencil_mask(0xff);
            gl.clear_stencil(0);
            gl.clear_color(f.bg[0], f.bg[1], f.bg[2], 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT | glow::STENCIL_BUFFER_BIT);
            // Alfa skrives ikke: GTK skal se et ugjennomsiktig bilde.
            gl.color_mask(true, true, true, false);

            let p = &self.main;
            gl.use_program(Some(p.p));
            gl.uniform_matrix_4_f32_slice(p.u("u_vp"), false, &f.view_proj.to_cols_array());
            gl.uniform_matrix_4_f32_slice(p.u("u_lvp"), false, &self.lvp.to_cols_array());
            let l = &f.lights;
            for (n, v) in [
                ("u_cam", f.cam),
                ("u_keyDir", l.key),
                ("u_keyCol", l.key_col),
                ("u_fillDir", l.fill),
                ("u_fillCol", l.fill_col),
                ("u_rimDir", l.rim),
                ("u_rimCol", l.rim_col),
                ("u_sky", l.sky),
                ("u_ground", l.ground),
                ("u_accent", f.accent),
                ("u_led", f.led),
            ] {
                gl.uniform_3_f32_slice(p.u(n), &v);
            }
            gl.uniform_1_f32(p.u("u_heat"), f.heat);
            let n = f.leds.len().min(MAX_LEDS);
            gl.uniform_1_i32(p.u("u_ledN"), n as i32);
            if n > 0 {
                gl.uniform_4_f32_slice(p.u("u_ledPos"), &f.leds[..n].concat());
            }
            // GTK bruker de samme plassene mellom bildene.
            for (i, t) in [(0, Tex::Board), (1, Tex::Atlas), (2, Tex::Lcd), (4, Tex::Tags)] {
                gl.active_texture(glow::TEXTURE0 + i);
                gl.bind_texture(glow::TEXTURE_2D, self.textures.get(&t).map(|t| t.0));
            }
            gl.active_texture(glow::TEXTURE3);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.shadow_tex));
            gl.active_texture(glow::TEXTURE0);
            if self.msaa.is_some() {
                gl.enable(glow::SAMPLE_ALPHA_TO_COVERAGE);
            }
            gl.uniform_1_f32(p.u("u_pass"), 0.0);
            if hot {
                // Sjablongen husker hvor en målt del er synlig.
                gl.enable(glow::STENCIL_TEST);
                gl.stencil_op(glow::KEEP, glow::KEEP, glow::REPLACE);
                gl.stencil_func(glow::ALWAYS, 0, 0xff);
                self.draw_set(p, SOLID);
                gl.stencil_func(glow::ALWAYS, 1, 0xff);
                self.draw_set(p, HEAT);
            } else {
                self.draw_set(p, SOLID | HEAT);
            }
            gl.disable(glow::SAMPLE_ALPHA_TO_COVERAGE);

            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.depth_mask(false);
            if hot {
                // Den delen av en målt komponent som står bak noe, skinner
                // svakt gjennom, én gang per piksel.
                gl.stencil_func(glow::NOTEQUAL, 1, 0xff);
                gl.depth_func(glow::GREATER);
                self.draw_flat(&f.view_proj, HEAT, 3, XRAY * f.heat);
                gl.depth_func(glow::LEQUAL);
                gl.disable(glow::STENCIL_TEST);
            }

            // Gulvet
            if f.floor.1 > 0.01 {
                let fp = &self.floor;
                gl.use_program(Some(fp.p));
                gl.uniform_matrix_4_f32_slice(fp.u("u_vp"), false, &f.view_proj.to_cols_array());
                gl.uniform_matrix_4_f32_slice(fp.u("u_lvp"), false, &self.lvp.to_cols_array());
                gl.uniform_3_f32_slice(fp.u("u_center"), &f.floor.0);
                gl.uniform_1_f32(fp.u("u_size"), f.floor.2);
                gl.uniform_1_f32(fp.u("u_alpha"), f.floor.1);
                gl.bind_vertex_array(Some(self.quad_vao));
                gl.draw_arrays(glow::TRIANGLES, 0, 6);
            }
            // Filter og glass
            let mut clear: Vec<&Draw> = f.draws.iter().filter(|d| d.pass > 0).collect();
            clear.sort_by(|a, b| b.depth.total_cmp(&a.depth));
            if !clear.is_empty() {
                gl.use_program(Some(p.p));
                gl.uniform_1_i32(p.u("u_want"), CLEAR as i32);
                for d in clear {
                    let Some((g, s)) = slot(d.mesh).and_then(|i| self.geo.iter().flatten().find_map(|g| g.spans.iter().find(|s| s.slot == i).map(|s| (g, s)))) else { continue };
                    gl.uniform_1_f32(p.u("u_pass"), f32::from(d.pass));
                    gl.bind_vertex_array(Some(g.vao));
                    gl.draw_elements(glow::TRIANGLES, s.count as i32, glow::UNSIGNED_INT, s.first as i32 * 4);
                }
            }
            if f.flow > 0.0 && self.flow_n > 0 {
                let p = &self.flow;
                gl.use_program(Some(p.p));
                gl.uniform_matrix_4_f32_slice(p.u("u_vp"), false, &f.view_proj.to_cols_array());
                gl.uniform_3_f32_slice(p.u("u_cam"), &f.cam);
                gl.uniform_1_f32(p.u("u_px"), 2.0 * (super::FOV / 2.0).tan() / h as f32 * f.scale);
                gl.uniform_1_f32(p.u("u_phase"), f.phase);
                gl.bind_vertex_array(Some(self.flow_vao));
                for (func, a) in [(glow::GREATER, 0.3), (glow::LEQUAL, 1.0)] {
                    gl.depth_func(func);
                    gl.uniform_1_f32(p.u("u_alpha"), f.flow * a);
                    gl.draw_elements(glow::TRIANGLES, self.flow_n, glow::UNSIGNED_INT, 0);
                }
            }
            gl.depth_mask(true);
            gl.disable(glow::BLEND);
            gl.color_mask(true, true, true, true);
            if let Some(m) = &self.msaa {
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(m.fbo));
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, target);
                let [x, y, w, h] = part.unwrap_or([0, 0, w, h]);
                gl.blit_framebuffer(x, y, x + w, y + h, x, y, x + w, y + h, glow::COLOR_BUFFER_BIT, glow::NEAREST);
            }

            // Konturen, over det ferdige bildet
            if let Some(m) = &self.mask
                && f.draws.iter().any(|d| d.selected || d.hovered)
            {
                gl.disable(glow::DEPTH_TEST);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(m.fbo));
                gl.clear_color(0.0, 0.0, 0.0, 0.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
                gl.enable(glow::BLEND);
                gl.blend_func(glow::ONE, glow::ONE);
                self.draw_flat(&f.view_proj, MARK, 1, 1.0);
                gl.bind_framebuffer(glow::FRAMEBUFFER, target);
                gl.color_mask(true, true, true, false);
                gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
                let p = &self.outline;
                gl.use_program(Some(p.p));
                gl.bind_texture(glow::TEXTURE_2D, Some(m.tex));
                gl.uniform_2_f32_slice(p.u("u_px"), &[f.scale / w as f32, f.scale / h as f32]);
                gl.uniform_3_f32_slice(p.u("u_col"), &f.accent.map(|v| v.powf(1.0 / 2.2)));
                gl.bind_vertex_array(Some(self.quad_vao));
                gl.draw_arrays(glow::TRIANGLES, 0, 6);
                gl.disable(glow::BLEND);
                gl.color_mask(true, true, true, true);
                gl.enable(glow::DEPTH_TEST);
            }
            gl.depth_func(glow::LEQUAL);
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_vertex_array(None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, target);
        }
    }

    /// Hvilken del ligger under pikselen (px, py), i bufferens piksler (y ned)?
    /// Tegner bare den ene pikselen: projeksjonen forstørres rundt punktet.
    /// `f` må være bildet som sist ble tegnet; tabellen over bitene er dens.
    pub fn pick(&self, f: &Frame, px: i32, py: i32, w: i32, h: i32) -> u32 {
        let target = fbo_binding(&self.gl);
        let vp = pick_matrix(px, py, w, h) * f.view_proj;
        let gl = &self.gl;
        let mut out = [0u8; 4];
        // SAFETY: GL-kall med gjeldende kontekst.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.pick_fbo));
            gl.viewport(0, 0, 1, 1);
            gl.color_mask(true, true, true, true);
            gl.depth_mask(true);
            gl.disable(glow::BLEND);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            gl.enable(glow::DEPTH_TEST);
            self.draw_flat(&vp, PICK, 2, 1.0);
            gl.read_pixels(0, 0, 1, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut out)));
            gl.bind_vertex_array(None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, target);
        }
        if out[3] > 0 { u32::from(out[0]) | u32::from(out[1]) << 8 } else { 0 }
    }

    /// Frigjør alt (kalles med konteksten gjeldende, i `unrealize`).
    pub fn destroy(mut self) {
        for g in self.geo.iter_mut().filter_map(Option::take) {
            drop_geo(&self.gl, g);
        }
        for t in [self.msaa.take(), self.own.take()].into_iter().flatten() {
            drop_target(&self.gl, t);
        }
        let gl = &self.gl;
        // SAFETY: GL-kall med gjeldende kontekst; ingenting brukes etterpå.
        unsafe {
            for (_, (t, ..)) in self.textures.drain() {
                gl.delete_texture(t);
            }
            if let Some(m) = self.mask.take() {
                gl.delete_framebuffer(m.fbo);
                gl.delete_texture(m.tex);
            }
            for p in [&self.main, &self.depth, &self.floor, &self.outline, &self.flow] {
                gl.delete_program(p.p);
            }
            gl.delete_texture(self.shadow_tex);
            gl.delete_framebuffer(self.shadow_fbo);
            gl.delete_framebuffer(self.pick_fbo);
            for r in self.pick_rb {
                gl.delete_renderbuffer(r);
            }
            gl.delete_vertex_array(self.quad_vao);
            gl.delete_buffer(self.quad_buf);
            gl.delete_vertex_array(self.flow_vao);
            gl.delete_buffer(self.ubo);
            self.flow_buf.into_iter().for_each(|b| gl.delete_buffer(b));
        }
    }
}

/// Plassen til en bit i tabellen.
fn slot(m: MeshRef) -> Option<usize> {
    let (base, i, end) = match m {
        MeshRef::Piece(i) => (0, i, batch::INNER),
        MeshRef::Inner(i) => (batch::INNER, i, batch::ROPES),
        MeshRef::Rope(i) => (batch::ROPES, i, SLOTS),
    };
    Some(base + i).filter(|i| *i < end)
}

/// Forstørrer pikselen (px, py) til hele visningsfeltet.
pub fn pick_matrix(px: i32, py: i32, w: i32, h: i32) -> Mat4 {
    let (wf, hf) = (w.max(1) as f32, h.max(1) as f32);
    let nx = (px as f32 + 0.5) / wf * 2.0 - 1.0;
    let ny = 1.0 - (py as f32 + 0.5) / hf * 2.0;
    Mat4::from_cols(Vec4::new(wf, 0.0, 0.0, 0.0), Vec4::new(0.0, hf, 0.0, 0.0), Vec4::Z, Vec4::new(-nx * wf, -ny * hf, 0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skyggeleggerne_er_ascii_og_foelger_materialtabellen() {
        for n in ["main.vert", "main.frag", "depth.vert", "depth.frag", "floor.vert", "floor.frag", "quad.vert", "outline.frag", "flow.vert", "flow.frag"] {
            let s = src(n);
            assert!(s.is_ascii() && !s.contains('\''), "{n}");
            assert!(s.starts_with("#version 300 es"), "{n}");
        }
        let f = src("main.frag");
        assert!(f.contains(&format!("u_mA[{MATS}]")) && f.contains(&format!("u_mB[{MATS}]")));
        assert!(f.contains(&format!("u_ledPos[{MAX_LEDS}]")));
        for n in ["main.vert", "depth.vert"] {
            assert!(src(n).contains(&format!("u_piece[{SLOTS}]")) && !src(n).contains("#include"), "{n}");
        }
        assert!(std::mem::size_of::<Slot>() * SLOTS <= 16384, "GLES 3.0 lover bare 16 KB i en tabell");
    }

    #[test]
    fn plukkmatrisen_sentrerer_pikselen() {
        let (w, h) = (800, 600);
        for (px, py) in [(0, 0), (400, 300), (799, 599), (123, 456)] {
            let m = pick_matrix(px, py, w, h);
            let ndc = Vec3::new((px as f32 + 0.5) / 400.0 - 1.0, 1.0 - (py as f32 + 0.5) / 300.0, 0.3);
            let p = m.project_point3(ndc);
            assert!(p.x.abs() < 1e-2 && p.y.abs() < 1e-2 && (p.z - 0.3).abs() < 1e-5, "{px},{py}: {p}");
        }
    }
}
