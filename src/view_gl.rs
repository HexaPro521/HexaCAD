//! The same drawing as `view.rs`, with WebGL, for browsers without WebGPU. wgpu's own WebGL
//! drawing stays empty in Safari on the iPhone simulator.

use crate::geom::DVec3;
use crate::view::{Camera, Draws, Line, Vertex};
use eframe::egui::{Color32, Painter, PaintCallback, Rect};
use eframe::egui_glow::CallbackFn;
use eframe::glow::{self, HasContext as _};
use std::sync::{Arc, Mutex};

const HEAD: &str = "#version 300 es
precision highp float;
uniform mat4 m; uniform vec3 target; uniform vec3 right; uniform vec3 up; uniform vec3 back; uniform vec3 size; uniform vec4 cut;
";
const SOLID: &str = "
layout(location = 0) in vec3 at; layout(location = 1) in vec3 normal; layout(location = 2) in vec4 color;
out vec4 c; out vec3 n; out vec3 world;
void main() {
    gl_Position = m * vec4(at - target, 1.0);
    // Depth goes from -1 to 1 here.
    gl_Position.z = gl_Position.z * 2.0 - gl_Position.w;
    c = color; n = vec3(dot(normal, right), dot(normal, up), dot(normal, back)); world = at - target;
}";
const SHADE: &str = "
in vec4 c; in vec3 n; in vec3 world; out vec4 o;
void main() {
    if (dot(world, cut.xyz) > cut.w) discard;
    if (!gl_FrontFacing && cut.xyz != vec3(0.0)) { o = vec4(mix(c.rgb, vec3(1.0, 0.45, 0.3), 0.55) * 0.8, 1.0); return; }
    vec3 q = normalize(n);
    float light = 0.30 + 0.48 * max(dot(q, vec3(-0.35, 0.62, 0.70)), 0.0) + 0.26 * max(q.z, 0.0);
    o = vec4(min(c.rgb * light, vec3(1.0)), 1.0);
}";
const LINE: &str = "
layout(location = 0) in vec3 a; layout(location = 1) in vec3 b; layout(location = 2) in vec4 color; layout(location = 3) in float width;
out vec4 c; out vec3 world;
void main() {
    vec4 p = m * vec4(a - target, 1.0), q = m * vec4(b - target, 1.0);
    const float least = 0.01;
    if (p.w < least && q.w >= least) p = mix(q, p, (q.w - least) / (q.w - p.w));
    if (q.w < least && p.w >= least) q = mix(p, q, (p.w - least) / (p.w - q.w));
    vec2 s = (q.xy / q.w - p.xy / p.w) * size.xy;
    vec2 d = s / max(length(s), 1e-6);
    int i = gl_VertexID;
    float side = (i == 1 || i == 3 || i == 5) ? 1.0 : -1.0;
    bool second = i == 2 || i == 4 || i == 5;
    vec4 e = second ? q : p;
    e = vec4(e.xy + vec2(-d.y, d.x) * side * width / size.xy * e.w, e.z - size.z * e.w, e.w);
    gl_Position = vec4(e.xy, e.z * 2.0 - e.w, e.w);
    c = color; world = (second ? b : a) - target;
}";
const PLAIN: &str = "
in vec4 c; in vec3 world; out vec4 o;
void main() { if (dot(world, cut.xyz) > cut.w) discard; o = vec4(c.rgb * c.a, c.a); }";

/// Puts the finished picture into the window: browsers do not let it be copied there.
const WHOLE: &str = "
out vec2 uv;
void main() { uv = vec2(gl_VertexID == 1 ? 2.0 : 0.0, gl_VertexID == 2 ? 2.0 : 0.0); gl_Position = vec4(uv * 2.0 - 1.0, 0.0, 1.0); }";
const COPY: &str = "
uniform sampler2D shot; in vec2 uv; out vec4 o;
void main() { o = texture(shot, uv); }";

/// What the next picture shows.
#[derive(Clone, Copy)]
struct Shot {
    m: [[f32; 4]; 4],
    /// Target, right, up, back, and size in pixels with how far lines are in front.
    v: [[f32; 3]; 5],
    cut: [f32; 4],
    clear: [f32; 3],
}
struct Part {
    program: glow::Program,
    array: glow::VertexArray,
    buffer: glow::Buffer,
    count: i32,
}
struct Target {
    size: [i32; 2],
    /// Drawn into with smooth edges, and without.
    frames: [glow::Framebuffer; 2],
    stores: [glow::Renderbuffer; 2],
    texture: glow::Texture,
}
#[derive(Default)]
struct Inner {
    parts: Option<[Part; 2]>,
    copy: Option<Part>,
    /// Triangles and lines that are not on the graphics card yet.
    fresh: [Option<Vec<u8>>; 2],
    target: Option<Target>,
    failed: bool,
}
#[derive(Default)]
pub struct Renderer(Arc<Mutex<Inner>>);

impl Draws for Renderer {
    fn set_mesh(&mut self, v: &[Vertex]) {
        self.0.lock().unwrap().fresh[0] = Some(bytemuck::cast_slice(v).to_vec());
    }
    fn set_lines(&mut self, v: &[Line]) {
        self.0.lock().unwrap().fresh[1] = Some(bytemuck::cast_slice(v).to_vec());
    }
    fn paint(&mut self, painter: &Painter, r: Rect, cam: &Camera, reach: f64, back: Color32, cut: Option<(DVec3, f64)>) {
        let scale = painter.ctx().pixels_per_point();
        let px = [r.width(), r.height()].map(|s| (s * scale).round().max(1.0));
        let v3 = |v: DVec3| [v.x as f32, v.y as f32, v.z as f32];
        let [x, y, z] = cam.axes();
        let shot = Shot {
            m: cam.matrix(px[0] as f64 / px[1] as f64, reach),
            v: [v3(cam.target), v3(x), v3(y), v3(z), [px[0], px[1], cam.front(reach)]],
            cut: cam.cut(cut),
            clear: [back.r(), back.g(), back.b()].map(|c| c as f32 / 255.0),
        };
        let inner = self.0.clone();
        painter.add(PaintCallback {
            rect: r,
            callback: Arc::new(CallbackFn::new(move |info, p| {
                let at = info.viewport_in_pixels();
                let Ok(mut i) = inner.lock() else { return };
                if i.failed {
                    return;
                }
                if let Err(e) = unsafe { i.draw(p.gl(), &shot, [at.left_px, at.from_bottom_px, at.width_px, at.height_px]) } {
                    web_sys::console::error_1(&e.into());
                    i.failed = true;
                }
            })),
        });
    }
}

unsafe fn part(gl: &glow::Context, vs: &str, fs: &str, stride: i32, fields: &[(i32, u32, i32)], each: bool) -> Result<Part, String> {
    unsafe {
        let program = gl.create_program()?;
        for (kind, text) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
            let s = gl.create_shader(kind)?;
            gl.shader_source(s, &format!("{HEAD}{text}"));
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) {
                return Err(gl.get_shader_info_log(s));
            }
            gl.attach_shader(program, s);
            gl.delete_shader(s);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(gl.get_program_info_log(program));
        }
        let (array, buffer) = (gl.create_vertex_array()?, gl.create_buffer()?);
        gl.bind_vertex_array(Some(array));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
        for (i, (n, kind, from)) in fields.iter().enumerate() {
            gl.enable_vertex_attrib_array(i as u32);
            gl.vertex_attrib_pointer_f32(i as u32, *n, *kind, *kind == glow::UNSIGNED_BYTE, stride, *from);
            if each {
                gl.vertex_attrib_divisor(i as u32, 1);
            }
        }
        Ok(Part { program, array, buffer, count: 0 })
    }
}
impl Inner {
    unsafe fn draw(&mut self, gl: &glow::Context, s: &Shot, at: [i32; 4]) -> Result<(), String> {
        unsafe {
            let size = [at[2].max(1), at[3].max(1)];
            if self.parts.is_none() {
                let (f, b) = (glow::FLOAT, glow::UNSIGNED_BYTE);
                self.parts = Some([part(gl, SOLID, SHADE, 28, &[(3, f, 0), (3, f, 12), (4, b, 24)], false)?, part(gl, LINE, PLAIN, 32, &[(3, f, 0), (3, f, 12), (4, b, 24), (1, f, 28)], true)?]);
                self.copy = Some(part(gl, WHOLE, COPY, 0, &[], false)?);
            }
            let parts = self.parts.as_mut().unwrap();
            for ((p, new), each) in parts.iter_mut().zip(&mut self.fresh).zip([28, 32]) {
                if let Some(b) = new.take() {
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(p.buffer));
                    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &b, glow::DYNAMIC_DRAW);
                    p.count = (b.len() / each) as i32;
                }
            }
            if self.target.as_ref().is_none_or(|t| t.size != size) {
                if let Some(t) = self.target.take() {
                    t.free(gl);
                }
                self.target = Some(Target::new(gl, size)?);
            }
            let t = self.target.as_ref().unwrap();
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.frames[0]));
            gl.viewport(0, 0, size[0], size[1]);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::CULL_FACE);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.depth_mask(true);
            gl.color_mask(true, true, true, true);
            gl.clear_color(s.clear[0], s.clear[1], s.clear[2], 1.0);
            gl.clear_depth_f32(1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            for (i, p) in parts.iter().enumerate().filter(|p| p.1.count > 0) {
                gl.use_program(Some(p.program));
                let place = |n: &str| gl.get_uniform_location(p.program, n);
                gl.uniform_matrix_4_f32_slice(place("m").as_ref(), false, bytemuck::cast_slice(&s.m));
                for (n, v) in ["target", "right", "up", "back", "size"].iter().zip(&s.v) {
                    gl.uniform_3_f32_slice(place(n).as_ref(), v);
                }
                gl.uniform_4_f32_slice(place("cut").as_ref(), &s.cut);
                gl.bind_vertex_array(Some(p.array));
                if i == 0 {
                    gl.disable(glow::BLEND);
                    gl.draw_arrays(glow::TRIANGLES, 0, p.count);
                } else {
                    gl.enable(glow::BLEND);
                    gl.blend_equation(glow::FUNC_ADD);
                    gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
                    gl.depth_mask(false);
                    gl.draw_arrays_instanced(glow::TRIANGLES, 0, 6, p.count);
                    gl.depth_mask(true);
                }
            }
            gl.disable(glow::DEPTH_TEST);
            // First the smooth edges, then into the window.
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(t.frames[0]));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(t.frames[1]));
            let [w, h] = size;
            gl.blit_framebuffer(0, 0, w, h, 0, 0, w, h, glow::COLOR_BUFFER_BIT, glow::NEAREST);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.enable(glow::SCISSOR_TEST);
            gl.viewport(at[0], at[1], w, h);
            gl.disable(glow::BLEND);
            let c = self.copy.as_ref().unwrap();
            gl.use_program(Some(c.program));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(t.texture));
            gl.uniform_1_i32(gl.get_uniform_location(c.program, "shot").as_ref(), 0);
            gl.bind_vertex_array(Some(c.array));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            gl.bind_texture(glow::TEXTURE_2D, None);
            Ok(())
        }
    }
}
impl Target {
    unsafe fn new(gl: &glow::Context, size: [i32; 2]) -> Result<Target, String> {
        unsafe {
            let samples = gl.get_parameter_i32(glow::MAX_SAMPLES).min(4);
            let (frames, stores) = ([gl.create_framebuffer()?, gl.create_framebuffer()?], [gl.create_renderbuffer()?, gl.create_renderbuffer()?]);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(frames[0]));
            for (i, format, to) in [(0, glow::RGBA8, glow::COLOR_ATTACHMENT0), (1, glow::DEPTH_COMPONENT24, glow::DEPTH_ATTACHMENT)] {
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(stores[i]));
                gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, samples, format, size[0], size[1]);
                gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, to, glow::RENDERBUFFER, Some(stores[i]));
            }
            let texture = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::RGBA8, size[0], size[1]);
            for k in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, k, glow::NEAREST as i32);
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(frames[1]));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
            for f in frames {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(f));
                let s = gl.check_framebuffer_status(glow::FRAMEBUFFER);
                if s != glow::FRAMEBUFFER_COMPLETE {
                    gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                    return Err(format!("The 3D view cannot be drawn: {s:#x}"));
                }
            }
            Ok(Target { size, frames, stores, texture })
        }
    }
    unsafe fn free(self, gl: &glow::Context) {
        unsafe {
            self.frames.into_iter().for_each(|f| gl.delete_framebuffer(f));
            self.stores.into_iter().for_each(|r| gl.delete_renderbuffer(r));
            gl.delete_texture(self.texture);
        }
    }
}
