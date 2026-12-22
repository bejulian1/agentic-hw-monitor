//! GL-delen av PC-modellen: `glow` mot GLES 3.0 i en `GtkGLArea`.
//!
//! Passene i ett bilde:
//! 1. Skyggekart fra hovedlyset (bare når noe har flyttet seg).
//! 2. Ugjennomsiktige deler. Perforerte plater bruker alfa til dekning, så
//!    hullene er rene også på avstand.
//! 3. Gulvet med skygge og målestokk.
//! 4. Støvfilter og glass, bakerst først.
//! 5. Konturen rundt den valgte delen og delen under pekeren, tegnet fra en
//!    egen maske, så delen kan følges også når noe står foran.
//!
//! Plukking tegner bare én piksel med delens nummer.

use super::model::{MATS, MatDef};
use super::textures::{Image, Tex};
use crate::lys3d::mesh::MeshData;
use glam::{Mat3, Mat4, Vec3, Vec4};
use glow::HasContext;
use std::collections::HashMap;

const SHADOW: i32 = 2048;
pub const MAX_LEDS: usize = 8;

fn src(name: &str) -> &'static str {
    match name {
        "main.vert" => include_str!("../../../../data/pc3d/main.vert"),
        "main.frag" => include_str!("../../../../data/pc3d/main.frag"),
        "depth.vert" => include_str!("../../../../data/pc3d/depth.vert"),
        "depth.frag" => include_str!("../../../../data/pc3d/depth.frag"),
        "floor.vert" => include_str!("../../../../data/pc3d/floor.vert"),
        "floor.frag" => include_str!("../../../../data/pc3d/floor.frag"),
        "quad.vert" => include_str!("../../../../data/pc3d/quad.vert"),
        _ => include_str!("../../../../data/pc3d/outline.frag"),
    }
}

fn bytes<T>(v: &[T]) -> &[u8] {
    // SAFETY: brukes bare med f32 og u32, som ikke har utfylling.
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

struct GpuMesh {
    vao: glow::NativeVertexArray,
    bufs: Vec<glow::NativeBuffer>,
    count: i32,
}

/// Lysene (følger kameraets dreining).
#[derive(Clone, Copy)]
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
    pub nmat: Mat3,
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
    pub shadow_dirty: bool,
    pub scale: f32,
}

struct Target {
    fbo: glow::NativeFramebuffer,
    color: glow::NativeRenderbuffer,
    depth: glow::NativeRenderbuffer,
    w: i32,
    h: i32,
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
    lvp: Mat4,
    meshes: Vec<GpuMesh>,
    /// Nettet til hver bit (vifter og minnebrikker deler nett).
    pieces: Vec<usize>,
    /// Den åpnede komponenten, bare lastet opp så lenge den er åpen.
    inner: (Vec<GpuMesh>, Vec<usize>),
    ropes: Vec<GpuMesh>,
    textures: HashMap<Tex, glow::NativeTexture>,
    mats: (Vec<f32>, Vec<f32>),
}

fn compile(gl: &glow::Context, vs: &str, fs: &str) -> Result<Prog, String> {
    // SAFETY: GL-kall med gjeldende kontekst; ressursene eies av Renderer.
    unsafe {
        let p = gl.create_program()?;
        let mut shaders = Vec::new();
        for (ty, s) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
            let sh = gl.create_shader(ty)?;
            gl.shader_source(sh, src(s));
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

fn upload_mesh(gl: &glow::Context, d: &MeshData, usage: u32) -> Result<GpuMesh, String> {
    // SAFETY: GL-kall med gjeldende kontekst; dataene lever under kallene.
    unsafe {
        let vao = gl.create_vertex_array()?;
        gl.bind_vertex_array(Some(vao));
        let mut bufs = Vec::new();
        for (loc, data, size) in [(0u32, &d.pos, 3), (1, &d.nrm, 3), (2, &d.uv, 2), (3, &d.led, 1)] {
            let b = gl.create_buffer()?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(b));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(data), usage);
            gl.enable_vertex_attrib_array(loc);
            gl.vertex_attrib_pointer_f32(loc, size, glow::FLOAT, false, 0, 0);
            bufs.push(b);
        }
        let ib = gl.create_buffer()?;
        gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ib));
        gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(&d.idx), usage);
        bufs.push(ib);
        gl.bind_vertex_array(None);
        Ok(GpuMesh { vao, bufs, count: d.idx.len() as i32 })
    }
}

fn drop_mesh(gl: &glow::Context, m: GpuMesh) {
    // SAFETY: GL-kall med gjeldende kontekst; nettet brukes ikke etterpå.
    unsafe {
        gl.delete_vertex_array(m.vao);
        for b in m.bufs {
            gl.delete_buffer(b);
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
            let samples = gl.get_parameter_i32(glow::MAX_SAMPLES).clamp(0, 4);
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
                lvp: Mat4::IDENTITY,
                meshes: Vec::new(),
                pieces: Vec::new(),
                inner: (Vec::new(), Vec::new()),
                ropes: Vec::new(),
                textures: HashMap::new(),
                mats: (Vec::new(), Vec::new()),
            })
        }
    }

    /// Bytter hele modellen (nytt oppsett) og materialene.
    pub fn set_model(&mut self, meshes: &[MeshData], pieces: &[usize], mats: &[MatDef]) -> Result<(), String> {
        for m in self.meshes.drain(..) {
            drop_mesh(&self.gl, m);
        }
        for d in meshes {
            self.meshes.push(upload_mesh(&self.gl, d, glow::STATIC_DRAW)?);
        }
        self.pieces = pieces.to_vec();
        self.mats = (Vec::with_capacity(MATS * 4), Vec::with_capacity(MATS * 4));
        for m in mats {
            self.mats.0.extend_from_slice(&[m.rgb[0], m.rgb[1], m.rgb[2], m.rough]);
            self.mats.1.extend_from_slice(&[m.metal, m.kind, m.glow, m.tex]);
        }
        Ok(())
    }

    /// Laster opp innsiden av en komponent, eller frigjør den (`&[]`).
    pub fn set_inner(&mut self, meshes: &[MeshData], pieces: Vec<usize>) -> Result<(), String> {
        for m in self.inner.0.drain(..) {
            drop_mesh(&self.gl, m);
        }
        for d in meshes {
            self.inner.0.push(upload_mesh(&self.gl, d, glow::STATIC_DRAW)?);
        }
        self.inner.1 = pieces;
        Ok(())
    }

    pub fn set_ropes(&mut self, ropes: &[MeshData]) -> Result<(), String> {
        for m in self.ropes.drain(..) {
            drop_mesh(&self.gl, m);
        }
        for d in ropes {
            self.ropes.push(upload_mesh(&self.gl, d, glow::DYNAMIC_DRAW)?);
        }
        Ok(())
    }

    /// RGBA8 med mipmaps og anisotropi. Fargene er sRGB og gjøres lineære i skyggeleggeren.
    pub fn set_texture(&mut self, img: &Image) -> Result<(), String> {
        let gl = &self.gl;
        // SAFETY: GL-kall med gjeldende kontekst; dataene lever under kallet.
        unsafe {
            if let Some(old) = self.textures.remove(&img.tex) {
                gl.delete_texture(old);
            }
            let t = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(t));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, img.w, img.h, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&img.rgba)));
            gl.generate_mipmap(glow::TEXTURE_2D);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            if gl.supported_extensions().contains("GL_EXT_texture_filter_anisotropic") {
                let max = gl.get_parameter_f32(glow::MAX_TEXTURE_MAX_ANISOTROPY_EXT);
                gl.tex_parameter_f32(glow::TEXTURE_2D, glow::TEXTURE_MAX_ANISOTROPY_EXT, max.min(8.0));
            }
            self.textures.insert(img.tex, t);
            Ok(())
        }
    }

    fn ensure_targets(&mut self, w: i32, h: i32) {
        let gl = &self.gl;
        // SAFETY: GL-kall med gjeldende kontekst.
        unsafe {
            if self.samples >= 2 && self.msaa.as_ref().is_none_or(|m| m.w != w || m.h != h) {
                if let Some(m) = self.msaa.take() {
                    gl.delete_framebuffer(m.fbo);
                    gl.delete_renderbuffer(m.color);
                    gl.delete_renderbuffer(m.depth);
                }
                if let (Ok(fbo), Ok(color), Ok(depth)) = (gl.create_framebuffer(), gl.create_renderbuffer(), gl.create_renderbuffer()) {
                    gl.bind_renderbuffer(glow::RENDERBUFFER, Some(color));
                    gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, self.samples, glow::RGBA8, w, h);
                    gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth));
                    gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, self.samples, glow::DEPTH_COMPONENT24, w, h);
                    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                    gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, Some(color));
                    gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth));
                    if gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE {
                        self.msaa = Some(Target { fbo, color, depth, w, h });
                    } else {
                        gl.delete_framebuffer(fbo);
                        gl.delete_renderbuffer(color);
                        gl.delete_renderbuffer(depth);
                        self.samples = 0;
                    }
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

    fn mesh(&self, m: MeshRef) -> Option<&GpuMesh> {
        match m {
            MeshRef::Piece(i) => self.pieces.get(i).and_then(|m| self.meshes.get(*m)),
            MeshRef::Inner(i) => self.inner.1.get(i).and_then(|m| self.inner.0.get(*m)),
            MeshRef::Rope(i) => self.ropes.get(i),
        }
    }

    /// Tegner bitene med dybdeprogrammet (skygge, maske og plukking).
    unsafe fn draw_flat<'a>(&self, vp: &Mat4, list: impl Iterator<Item = (&'a Draw, [f32; 3])>) {
        let (gl, p) = (&self.gl, &self.depth);
        // SAFETY: kalleren har gjort konteksten gjeldende.
        unsafe {
            gl.use_program(Some(p.p));
            gl.uniform_matrix_4_f32_slice(p.u("u_vp"), false, &vp.to_cols_array());
            for (d, id) in list {
                let Some(m) = self.mesh(d.mesh) else { continue };
                gl.uniform_matrix_4_f32_slice(p.u("u_model"), false, &d.model.to_cols_array());
                gl.uniform_3_f32_slice(p.u("u_id"), &id);
                gl.bind_vertex_array(Some(m.vao));
                gl.draw_elements(glow::TRIANGLES, m.count, glow::UNSIGNED_INT, 0);
            }
        }
    }

    /// Tegner ett bilde i GLArea-ens buffer (bundet av GTK), `w` × `h` piksler.
    pub fn render(&mut self, f: &Frame, w: i32, h: i32) {
        let target = fbo_binding(&self.gl);
        self.ensure_targets(w, h);
        if f.shadow_dirty {
            let (k, c) = (Vec3::from(f.lights.key), Vec3::from(f.center));
            let up = if k.y.abs() > 0.95 { Vec3::Z } else { Vec3::Y };
            let view = Mat4::look_at_rh(c + k * f.radius * 2.0, c, up);
            self.lvp = Mat4::orthographic_rh_gl(-f.radius, f.radius, -f.radius, f.radius, f.radius * 0.5, f.radius * 3.5) * view;
        }
        let gl = &self.gl;
        // SAFETY: GL-kall med gjeldende kontekst (render-signalet til GLArea).
        unsafe {
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            if f.shadow_dirty {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.shadow_fbo));
                gl.viewport(0, 0, SHADOW, SHADOW);
                gl.depth_mask(true);
                gl.clear(glow::DEPTH_BUFFER_BIT);
                gl.color_mask(false, false, false, false);
                gl.enable(glow::POLYGON_OFFSET_FILL);
                gl.polygon_offset(1.8, 4.0);
                self.draw_flat(&self.lvp, f.draws.iter().filter(|d| d.cast).map(|d| (d, [0.0; 3])));
                gl.disable(glow::POLYGON_OFFSET_FILL);
            }
            let draw_fbo = self.msaa.as_ref().map(|m| m.fbo).or(target);
            gl.bind_framebuffer(glow::FRAMEBUFFER, draw_fbo);
            gl.viewport(0, 0, w, h);
            gl.color_mask(true, true, true, true);
            gl.depth_mask(true);
            gl.clear_color(f.bg[0], f.bg[1], f.bg[2], 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            // Alfa skrives ikke: GTK skal se et ugjennomsiktig bilde.
            gl.color_mask(true, true, true, false);

            let p = &self.main;
            gl.use_program(Some(p.p));
            gl.uniform_matrix_4_f32_slice(p.u("u_vp"), false, &f.view_proj.to_cols_array());
            gl.uniform_matrix_4_f32_slice(p.u("u_lvp"), false, &self.lvp.to_cols_array());
            gl.uniform_4_f32_slice(p.u("u_mA"), &self.mats.0);
            gl.uniform_4_f32_slice(p.u("u_mB"), &self.mats.1);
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
            let n = f.leds.len().min(MAX_LEDS);
            gl.uniform_1_i32(p.u("u_ledN"), n as i32);
            if n > 0 {
                gl.uniform_4_f32_slice(p.u("u_ledPos"), &f.leds[..n].concat());
            }
            for (i, name, t) in [(0, "u_board", Tex::Board), (1, "u_atlas", Tex::Atlas), (2, "u_lcd", Tex::Lcd), (4, "u_tags", Tex::Tags)] {
                gl.uniform_1_i32(p.u(name), i);
                gl.active_texture(glow::TEXTURE0 + i as u32);
                gl.bind_texture(glow::TEXTURE_2D, self.textures.get(&t).copied());
            }
            gl.uniform_1_i32(p.u("u_shadow"), 3);
            gl.uniform_1_f32(p.u("u_shadowTexel"), 1.0 / SHADOW as f32);
            gl.active_texture(glow::TEXTURE3);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.shadow_tex));
            gl.active_texture(glow::TEXTURE0);
            let draw = |d: &Draw| {
                let Some(m) = self.mesh(d.mesh) else { return };
                gl.uniform_matrix_4_f32_slice(p.u("u_model"), false, &d.model.to_cols_array());
                gl.uniform_matrix_3_f32_slice(p.u("u_nmat"), false, &d.nmat.to_cols_array());
                gl.uniform_1_f32(p.u("u_highlight"), d.highlight);
                gl.uniform_1_f32(p.u("u_fade"), d.fade);
                gl.uniform_1_f32(p.u("u_pass"), f32::from(d.pass));
                gl.bind_vertex_array(Some(m.vao));
                gl.draw_elements(glow::TRIANGLES, m.count, glow::UNSIGNED_INT, 0);
            };
            if self.msaa.is_some() {
                gl.enable(glow::SAMPLE_ALPHA_TO_COVERAGE);
            }
            f.draws.iter().filter(|d| d.pass == 0).for_each(draw);
            gl.disable(glow::SAMPLE_ALPHA_TO_COVERAGE);

            // Gulvet
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.depth_mask(false);
            if f.floor.1 > 0.01 {
                let fp = &self.floor;
                gl.use_program(Some(fp.p));
                gl.uniform_matrix_4_f32_slice(fp.u("u_vp"), false, &f.view_proj.to_cols_array());
                gl.uniform_matrix_4_f32_slice(fp.u("u_lvp"), false, &self.lvp.to_cols_array());
                gl.uniform_3_f32_slice(fp.u("u_center"), &f.floor.0);
                gl.uniform_1_f32(fp.u("u_size"), f.floor.2);
                gl.uniform_1_f32(fp.u("u_alpha"), f.floor.1);
                gl.uniform_1_f32(fp.u("u_light"), 1.0);
                gl.uniform_1_i32(fp.u("u_shadow"), 3);
                gl.uniform_1_f32(fp.u("u_shadowTexel"), 1.0 / SHADOW as f32);
                gl.bind_vertex_array(Some(self.quad_vao));
                gl.draw_arrays(glow::TRIANGLES, 0, 6);
                gl.use_program(Some(p.p));
            }
            // Filter og glass
            let mut clear: Vec<&Draw> = f.draws.iter().filter(|d| d.pass > 0).collect();
            clear.sort_by(|a, b| b.depth.total_cmp(&a.depth));
            clear.into_iter().for_each(draw);
            gl.depth_mask(true);
            gl.disable(glow::BLEND);
            gl.color_mask(true, true, true, true);
            if let Some(m) = &self.msaa {
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(m.fbo));
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, target);
                gl.blit_framebuffer(0, 0, w, h, 0, 0, w, h, glow::COLOR_BUFFER_BIT, glow::NEAREST);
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
                let on = |b: bool| if b { 1.0 } else { 0.0 };
                self.draw_flat(&f.view_proj, f.draws.iter().filter(|d| d.selected || d.hovered).map(|d| (d, [on(d.selected), on(d.hovered), 0.0])));
                gl.bind_framebuffer(glow::FRAMEBUFFER, target);
                gl.color_mask(true, true, true, false);
                gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
                let p = &self.outline;
                gl.use_program(Some(p.p));
                gl.bind_texture(glow::TEXTURE_2D, Some(m.tex));
                gl.uniform_1_i32(p.u("u_mask"), 0);
                gl.uniform_2_f32_slice(p.u("u_px"), &[f.scale / w as f32, f.scale / h as f32]);
                gl.uniform_3_f32_slice(p.u("u_col"), &f.accent.map(|v| v.powf(1.0 / 2.2)));
                gl.bind_vertex_array(Some(self.quad_vao));
                gl.draw_arrays(glow::TRIANGLES, 0, 6);
                gl.disable(glow::BLEND);
                gl.color_mask(true, true, true, true);
                gl.enable(glow::DEPTH_TEST);
            }
            gl.bind_vertex_array(None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, target);
        }
    }

    /// Hvilken del ligger under pikselen (px, py), i bufferens piksler (y ned)?
    /// Tegner bare den ene pikselen: projeksjonen forstørres rundt punktet.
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
            self.draw_flat(&vp, f.draws.iter().filter(|d| d.pick > 0).map(|d| (d, [(d.pick & 255) as f32 / 255.0, (d.pick >> 8) as f32 / 255.0, 0.0])));
            gl.read_pixels(0, 0, 1, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut out)));
            gl.bind_vertex_array(None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, target);
        }
        if out[3] > 0 { u32::from(out[0]) | u32::from(out[1]) << 8 } else { 0 }
    }

    /// Frigjør alt (kalles med konteksten gjeldende, i `unrealize`).
    pub fn destroy(mut self) {
        for m in self.meshes.drain(..).chain(self.ropes.drain(..)).chain(self.inner.0.drain(..)) {
            drop_mesh(&self.gl, m);
        }
        let gl = &self.gl;
        // SAFETY: GL-kall med gjeldende kontekst; ingenting brukes etterpå.
        unsafe {
            for (_, t) in self.textures.drain() {
                gl.delete_texture(t);
            }
            if let Some(m) = self.msaa.take() {
                gl.delete_framebuffer(m.fbo);
                gl.delete_renderbuffer(m.color);
                gl.delete_renderbuffer(m.depth);
            }
            if let Some(m) = self.mask.take() {
                gl.delete_framebuffer(m.fbo);
                gl.delete_texture(m.tex);
            }
            for p in [&self.main, &self.depth, &self.floor, &self.outline] {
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
        }
    }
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
        for n in ["main.vert", "main.frag", "depth.vert", "depth.frag", "floor.vert", "floor.frag", "quad.vert", "outline.frag"] {
            let s = src(n);
            assert!(s.is_ascii() && !s.contains('\''), "{n}");
            assert!(s.starts_with("#version 300 es"), "{n}");
        }
        let f = src("main.frag");
        assert!(f.contains(&format!("u_mA[{MATS}]")) && f.contains(&format!("u_mB[{MATS}]")));
        assert!(f.contains(&format!("u_ledPos[{MAX_LEDS}]")));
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
