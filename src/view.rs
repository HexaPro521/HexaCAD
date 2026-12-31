//! The 3D view: a camera, and drawing solids and lines on the graphics card into a picture.

use crate::geom::DVec3;
use eframe::egui::{Color32, Painter, Pos2, Rect, TextureId, Vec2, vec2};
use eframe::egui_wgpu::RenderState;
use eframe::wgpu;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// The point in the middle of the view.
    pub target: DVec3,
    /// Around Z and up, in radians. 0 and 0 look from the front.
    pub yaw: f64,
    pub pitch: f64,
    /// How many mm fit into the height of the view, at the target.
    pub height: f64,
    pub perspective: bool,
}
impl Default for Camera {
    fn default() -> Self {
        Camera { target: DVec3::new(0.0, 0.0, 10.0), yaw: ISO.0, pitch: ISO.1, height: 90.0, perspective: false }
    }
}
/// The usual view from the front, the right and above.
pub const ISO: (f64, f64) = (0.6, 0.5);
/// Half the opening angle of the perspective view, as a tangent.
const OPEN: f64 = 0.3;

impl Camera {
    /// Right, up, and towards the viewer.
    pub fn axes(&self) -> [DVec3; 3] {
        let ((sy, cy), (sp, cp)) = (self.yaw.sin_cos(), self.pitch.sin_cos());
        let right = DVec3::new(cy, sy, 0.0);
        let back = DVec3::new(sy * cp, -cy * cp, sp);
        [right, back.cross(right), back]
    }
    fn distance(&self) -> f64 {
        self.height / 2.0 / OPEN
    }
    pub fn turn(&mut self, d: Vec2) {
        self.yaw = (self.yaw - d.x as f64 * 0.008) % std::f64::consts::TAU;
        self.pitch = (self.pitch + d.y as f64 * 0.008).clamp(-std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
    }
    pub fn pan(&mut self, d: Vec2, r: Rect) {
        let [x, y, _] = self.axes();
        let k = self.height / r.height() as f64;
        self.target += (y * d.y as f64 - x * d.x as f64) * k;
    }
    /// Zooms so that the point under the pointer stays where it is.
    pub fn zoom(&mut self, by: f64, at: Pos2, r: Rect) {
        let new = (self.height / by).clamp(0.05, 1e6);
        let [x, y, _] = self.axes();
        let k = (self.height - new) / r.height() as f64;
        let d = at - r.center();
        self.target += (x * d.x as f64 - y * d.y as f64) * k;
        self.height = new;
    }
    /// Shows everything between two corners.
    pub fn fit(&mut self, (a, b): (DVec3, DVec3), aspect: f64) {
        self.target = (a + b) / 2.0;
        self.height = ((b - a).length() * 1.15 / aspect.min(1.0)).max(1.0);
    }
    /// Looks straight at a plane with its `y` pointing up as far as possible.
    pub fn face(&mut self, z: DVec3) {
        self.pitch = z.z.clamp(-1.0, 1.0).asin();
        self.yaw = if z.z.abs() > 0.9999 { 0.0 } else { z.x.atan2(-z.y) };
    }
    /// Where a point is on the screen. None behind the viewer.
    pub fn project(&self, p: DVec3, r: Rect) -> Option<Pos2> {
        let [x, y, z] = self.axes();
        let d = p - self.target;
        let mut k = r.height() as f64 / self.height;
        if self.perspective {
            let w = 1.0 - d.dot(z) / self.distance();
            if w < 0.01 {
                return None;
            }
            k /= w;
        }
        Some(r.center() + vec2((d.dot(x) * k) as f32, (-d.dot(y) * k) as f32))
    }
    /// The line of sight through a point of the screen: a start before everything, and a direction.
    pub fn ray(&self, at: Pos2, r: Rect, size: f64) -> (DVec3, DVec3) {
        let [x, y, z] = self.axes();
        let k = self.height / r.height() as f64;
        let d = at - r.center();
        let p = self.target + (x * d.x as f64 - y * d.y as f64) * k;
        if self.perspective {
            let eye = self.target + z * self.distance();
            (eye, (p - eye).normalize())
        } else {
            (p + z * (size + self.height) * 4.0, -z)
        }
    }
    /// The matrix for the graphics card, by columns, for points relative to the target.
    /// `size` is how far the farthest thing is from the target.
    pub(crate) fn matrix(&self, aspect: f64, size: f64) -> [[f32; 4]; 4] {
        let [x, y, z] = self.axes();
        let (sy, sx) = (2.0 / self.height, 2.0 / self.height / aspect);
        // Depth goes from 0 in front to 1 behind. With perspective, w grows with the distance.
        let (a, b, w) = if self.perspective {
            let dist = self.distance();
            // In units of the distance to the target.
            let (near, far) = ((1.0 - size / dist).max(0.01), 1.0 + size / dist);
            let k = far / (far - near);
            (-k / dist, k * (1.0 - near), -1.0 / dist)
        } else {
            (-0.5 / size, 0.5, 0.0)
        };
        let col = |i: usize| [(x[i] * sx) as f32, (y[i] * sy) as f32, (z[i] * a) as f32, (z[i] * w) as f32];
        [col(0), col(1), col(2), [0.0, 0.0, b as f32, 1.0]]
    }
    /// Lines are drawn a little in front of the faces they lie on.
    pub(crate) fn front(&self, reach: f64) -> f32 {
        if self.perspective { 3e-4 } else { (self.height / reach * 1.5e-3).min(0.01) as f32 }
    }
    /// The plane of a section, seen from the target like everything on the graphics card.
    pub(crate) fn cut(&self, cut: Option<(DVec3, f64)>) -> [f32; 4] {
        cut.map_or([0.0, 0.0, 0.0, 1.0], |(n, d)| [n.x as f32, n.y as f32, n.z as f32, (d - n.dot(self.target)) as f32])
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub at: [f32; 3],
    pub normal: [f32; 3],
    pub color: [u8; 4],
}
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Line {
    pub a: [f32; 3],
    pub b: [f32; 3],
    pub color: [u8; 4],
    /// In pixels.
    pub width: f32,
}
impl Line {
    pub fn new(a: DVec3, b: DVec3, c: Color32, width: f32) -> Line {
        Line { a: a.as_vec3().to_array(), b: b.as_vec3().to_array(), color: c.to_srgba_unmultiplied(), width }
    }
}

const SHADER: &str = "
struct View { m: mat4x4f, target_: vec4f, right: vec4f, up: vec4f, back: vec4f, size: vec4f, cut: vec4f }
@group(0) @binding(0) var<uniform> u: View;
struct Out { @builtin(position) at: vec4f, @location(0) color: vec4f, @location(1) normal: vec3f, @location(2) world: vec3f }
// Beyond the plane of the section, nothing is drawn.
fn gone(p: vec3f) -> bool { return dot(p, u.cut.xyz) > u.cut.w; }
fn place(p: vec3f) -> vec4f { return u.m * vec4f(p - u.target_.xyz, 1.0); }
@vertex fn solid(@location(0) at: vec3f, @location(1) normal: vec3f, @location(2) color: vec4f) -> Out {
    return Out(place(at), color, vec3f(dot(normal, u.right.xyz), dot(normal, u.up.xyz), dot(normal, u.back.xyz)), at - u.target_.xyz);
}
@fragment fn shade(i: Out, @builtin(front_facing) front: bool) -> @location(0) vec4f {
    if gone(i.world) { discard; }
    // Seen through the cut, the inside of a body looks like solid, flat material.
    if !front && any(u.cut.xyz != vec3f(0.0)) { return vec4f(mix(i.color.rgb, vec3f(1.0, 0.45, 0.3), 0.55) * 0.8, 1.0); }
    let n = normalize(i.normal);
    let light = 0.30 + 0.48 * max(dot(n, vec3f(-0.35, 0.62, 0.70)), 0.0) + 0.26 * max(n.z, 0.0);
    return vec4f(min(i.color.rgb * light, vec3f(1.0)), 1.0);
}
// Each line is a strip as wide as wanted, that always faces the viewer.
@vertex fn line(@builtin(vertex_index) i: u32, @location(0) a: vec3f, @location(1) b: vec3f, @location(2) color: vec4f, @location(3) width: f32) -> Out {
    var p = place(a);
    var q = place(b);
    let least = 0.01;
    if p.w < least && q.w >= least { p = mix(q, p, (q.w - least) / (q.w - p.w)); }
    if q.w < least && p.w >= least { q = mix(p, q, (p.w - least) / (p.w - q.w)); }
    let s = (q.xy / q.w - p.xy / p.w) * u.size.xy;
    let d = s / max(length(s), 1e-6);
    let side = select(-1.0, 1.0, i == 1u || i == 3u || i == 5u);
    let second = i == 2u || i == 4u || i == 5u;
    var o = p;
    var at = a;
    if second { o = q; at = b; }
    o = vec4f(o.xy + vec2f(-d.y, d.x) * side * width / u.size.xy * o.w, o.z - u.size.z * o.w, o.w);
    return Out(o, color, vec3f(0.0), at - u.target_.xyz);
}
@fragment fn plain(i: Out) -> @location(0) vec4f {
    if gone(i.world) { discard; }
    return vec4f(i.color.rgb * i.color.a, i.color.a);
}
";
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;

/// Draws solids and lines, with wgpu or (`view_gl.rs`) WebGL.
pub trait Draws {
    fn set_mesh(&mut self, v: &[Vertex]);
    fn set_lines(&mut self, v: &[Line]);
    /// Draws everything. `reach` is how far the farthest thing is from the target of the camera.
    /// `cut`: only what is behind this plane is drawn, given by its direction and place.
    fn paint(&mut self, p: &Painter, r: Rect, cam: &Camera, reach: f64, back: Color32, cut: Option<(DVec3, f64)>);
}
/// With what the window is drawn with.
pub fn renderer(cc: &eframe::CreationContext) -> Option<Box<dyn Draws>> {
    if let Some(s) = &cc.wgpu_render_state {
        return Some(Box::new(Renderer::new(s)));
    }
    #[cfg(target_arch = "wasm32")]
    if cc.gl.is_some() {
        return Some(Box::new(crate::view_gl::Renderer::default()));
    }
    None
}

struct Buffer {
    data: Option<wgpu::Buffer>,
    room: u64,
    count: u32,
}

pub struct Renderer {
    gpu: RenderState,
    solid: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    mesh: Buffer,
    lines: Buffer,
    target: Option<([u32; 2], [wgpu::TextureView; 3])>,
    id: Option<TextureId>,
}

impl Renderer {
    pub fn new(gpu: &RenderState) -> Renderer {
        let d = &gpu.device;
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("view"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("view"),
            entries: &[wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None }],
        });
        let both = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("view"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let make = |vs, fs, buffer: wgpu::VertexBufferLayout, blend, write| {
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vs),
                layout: Some(&both),
                vertex: wgpu::VertexState { module: &module, entry_point: Some(vs), compilation_options: Default::default(), buffers: &[Some(buffer)] },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(write), depth_compare: Some(wgpu::CompareFunction::LessEqual), stencil: Default::default(), bias: Default::default() }),
                multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(fs), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend, write_mask: wgpu::ColorWrites::ALL })] }),
                multiview_mask: None,
                cache: None,
            })
        };
        let solid = make("solid", "shade", wgpu::VertexBufferLayout { array_stride: 28, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Unorm8x4] }, None, true);
        let line = make("line", "plain", wgpu::VertexBufferLayout { array_stride: 32, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Unorm8x4, 3 => Float32] }, Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), false);
        let uniform = d.create_buffer(&wgpu::BufferDescriptor { label: Some("view"), size: 160, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("view"), layout: &layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }] });
        let empty = || Buffer { data: None, room: 0, count: 0 };
        Renderer { gpu: gpu.clone(), solid, line, uniform, bind, mesh: empty(), lines: empty(), target: None, id: None }
    }

    fn fill(gpu: &RenderState, b: &mut Buffer, bytes: &[u8], each: usize) {
        // Whole items only, if there is more than the graphics card takes.
        let most = gpu.device.limits().max_buffer_size as usize / (each * 3) * (each * 3);
        let bytes = &bytes[..bytes.len().min(most)];
        if b.room < bytes.len() as u64 {
            b.room = (bytes.len() as u64 * 3 / 2).min(most as u64);
            b.data = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor { label: Some("view"), size: b.room, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }));
        }
        if let Some(d) = &b.data
            && !bytes.is_empty()
        {
            gpu.queue.write_buffer(d, 0, bytes);
        }
        b.count = (bytes.len() / each) as u32;
    }
    fn draw(&mut self, cam: &Camera, size: Vec2, scale: f32, reach: f64, back: Color32, cut: Option<(DVec3, f64)>) -> TextureId {
        let d = &self.gpu.device;
        let most = d.limits().max_texture_dimension_2d;
        let px = [size.x, size.y].map(|s| ((s * scale).round() as u32).clamp(1, most));
        if self.target.as_ref().is_none_or(|t| t.0 != px) {
            let make = |format, samples, usage| {
                d.create_texture(&wgpu::TextureDescriptor { label: Some("view"), size: wgpu::Extent3d { width: px[0], height: px[1], depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: samples, dimension: wgpu::TextureDimension::D2, format, usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage, view_formats: &[] })
                    .create_view(&Default::default())
            };
            let none = wgpu::TextureUsages::empty();
            let views = [make(COLOR, SAMPLES, none), make(DEPTH, SAMPLES, none), make(COLOR, 1, wgpu::TextureUsages::TEXTURE_BINDING)];
            let mut r = self.gpu.renderer.write();
            match self.id {
                Some(id) => r.update_egui_texture_from_wgpu_texture(d, &views[2], wgpu::FilterMode::Linear, id),
                None => self.id = Some(r.register_native_texture(d, &views[2], wgpu::FilterMode::Linear)),
            }
            self.target = Some((px, views));
        }
        let v3 = |v: DVec3| [v.x as f32, v.y as f32, v.z as f32, 0.0];
        let [x, y, z] = cam.axes();
        let m = cam.matrix(px[0] as f64 / px[1] as f64, reach);
        let (front, cut) = (cam.front(reach), cam.cut(cut));
        let u = [m[0], m[1], m[2], m[3], v3(cam.target), v3(x), v3(y), v3(z), [px[0] as f32, px[1] as f32, front, 0.0], cut];
        self.gpu.queue.write_buffer(&self.uniform, 0, bytemuck::cast_slice(&u));
        let [color, depth, out] = &self.target.as_ref().unwrap().1;
        let c = |v: u8| v as f64 / 255.0;
        let mut e = d.create_command_encoder(&Default::default());
        {
            let mut p = e.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("view"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: color, depth_slice: None, resolve_target: Some(out), ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: c(back.r()), g: c(back.g()), b: c(back.b()), a: 1.0 }), store: wgpu::StoreOp::Discard } })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }), stencil_ops: None }),
                ..Default::default()
            });
            p.set_bind_group(0, &self.bind, &[]);
            if let Some(b) = self.mesh.data.as_ref().filter(|_| self.mesh.count > 0) {
                p.set_pipeline(&self.solid);
                p.set_vertex_buffer(0, b.slice(..));
                p.draw(0..self.mesh.count, 0..1);
            }
            if let Some(b) = self.lines.data.as_ref().filter(|_| self.lines.count > 0) {
                p.set_pipeline(&self.line);
                p.set_vertex_buffer(0, b.slice(..));
                p.draw(0..6, 0..self.lines.count);
            }
        }
        self.gpu.queue.submit([e.finish()]);
        self.id.unwrap()
    }
}
impl Draws for Renderer {
    fn set_mesh(&mut self, v: &[Vertex]) {
        Self::fill(&self.gpu, &mut self.mesh, bytemuck::cast_slice(v), 28);
    }
    fn set_lines(&mut self, v: &[Line]) {
        Self::fill(&self.gpu, &mut self.lines, bytemuck::cast_slice(v), 32);
    }
    fn paint(&mut self, p: &Painter, r: Rect, cam: &Camera, reach: f64, back: Color32, cut: Option<(DVec3, f64)>) {
        let id = self.draw(cam, r.size(), p.ctx().pixels_per_point(), reach, back, cut);
        p.image(id, r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    }
}
impl Drop for Renderer {
    fn drop(&mut self) {
        if let Some(id) = &self.id {
            self.gpu.renderer.write().free_texture(id);
        }
    }
}

/// The distance between grid lines: 1, 10, 100… mm, as fits the zoom.
pub fn grid_step(cam: &Camera) -> f64 {
    10f64.powf((cam.height / 25.0).log10().ceil()).max(0.01)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rays_go_through_the_points_they_were_made_from() {
        let r = Rect::from_min_size(Pos2::new(100.0, 50.0), vec2(800.0, 600.0));
        for perspective in [false, true] {
            let mut c = Camera { perspective, ..Default::default() };
            c.turn(vec2(50.0, -30.0));
            c.zoom(3.0, Pos2::new(200.0, 400.0), r);
            let p = DVec3::new(5.0, -7.0, 12.0);
            let at = c.project(p, r).unwrap();
            let (from, dir) = c.ray(at, r, 100.0);
            assert!((p - from).cross(dir).length() < 1e-3, "{perspective}");
            assert!((p - from).dot(dir) > 0.0);
            // The graphics card gets the same place.
            let m = c.matrix(800.0 / 600.0, 200.0);
            let q = p - c.target;
            let v: Vec<f64> = (0..4).map(|i| m[0][i] as f64 * q.x + m[1][i] as f64 * q.y + m[2][i] as f64 * q.z + m[3][i] as f64).collect();
            let s = r.center() + vec2((v[0] / v[3] * 400.0) as f32, (-v[1] / v[3] * 300.0) as f32);
            assert!((s - at).length() < 0.05, "{s} {at}");
            assert!((0.0..1.0).contains(&(v[2] / v[3])));
        }
    }

    #[test]
    fn zoom_keeps_the_point_under_the_pointer() {
        let r = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let mut c = Camera::default();
        let at = Pos2::new(150.0, 480.0);
        let (from, _) = c.ray(at, r, 0.0);
        c.zoom(4.0, at, r);
        assert!((c.project(from, r).unwrap() - at).length() < 1e-2);
    }

    #[test]
    fn faces_are_seen_upright() {
        let mut c = Camera::default();
        for (z, x) in [(DVec3::Z, DVec3::X), (-DVec3::Y, DVec3::X), (DVec3::X, DVec3::Y), (-DVec3::X, -DVec3::Y)] {
            c.face(z);
            assert!((c.axes()[2] - z).length() < 1e-9 && (c.axes()[0] - x).length() < 1e-9, "{z}");
        }
    }
}
