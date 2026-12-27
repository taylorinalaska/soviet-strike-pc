//! Draws the game with the graphics card at any resolution and width.
//!
//! The software chip keeps the original picture; what it draws is recorded (`chips::gpu::Record`) and drawn again here. The game has
//! two pictures of 320 x 240 in video memory, one shown while the other is drawn; each has a fine twin here.
use chips::gpu::{Corner, Event, Shape};
use std::ops::Range;
use wgpu::*;

type Error = Box<dyn std::error::Error>;
pub const WIDE: i32 = 320;
pub const HIGH: i32 = 240;
/// Where the game's two pictures are in video memory.
const PICTURES: [[i32; 2]; 2] = [[0, 0], [0, 240]];
const COLOURS: TextureFormat = TextureFormat::Rgba8Unorm;
const TEXTURED: u32 = 0x1_0000;
const RAW: u32 = 0x2_0000;
const DIRECT: u32 = 0x4_0000;
const WORLD: u32 = 0x8_0000;
const VERTEX: u64 = 40;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    /// Size of the fine picture.
    pub width: u32,
    pub height: u32,
    /// Smooth edges, and smooth pictures on things in the world.
    pub edges: bool,
    pub pictures: bool,
}
impl Look {
    /// Extra picture on each side, in the original's pixels.
    pub fn margin(&self) -> i32 { ((self.width as f32 * HIGH as f32 / self.height as f32 - WIDE as f32) / 2.0).ceil().max(0.0) as i32 }
}
/// What to put on the window.
pub enum Source<'a> {
    /// The fine twin of picture 0 or 1.
    Fine(usize),
    /// A picture of bytes: width, height, RGB, and whether its pixels stay square.
    Bytes(usize, usize, &'a [u8], bool),
    Black,
}
struct Twin { texture: Texture, view: TextureView, smooth: Option<(Texture, TextureView)>, bind: BindGroup }
#[derive(Clone, Copy, PartialEq)]
enum Paint { Solid, SolidPart, Blend(u8), BlendPart(u8) }
enum Step {
    /// Bytes `at` in the upload buffer to a place in video memory.
    Upload { at: u64, x: u32, y: u32, w: u32, h: u32 },
    Draw { twin: usize, paint: Paint, everywhere: bool, clip: [i32; 4], part: Range<u32> },
    CopyTwin { from: usize, to: usize },
}
pub struct Renderer {
    pub device: Device,
    queue: Queue,
    look: Look,
    memory: Texture,
    uniform: Buffer,
    scene: BindGroup,
    twins: Vec<Twin>,
    paints: Vec<(Paint, RenderPipeline)>,
    shapes: ShaderModule,
    scene_layout: BindGroupLayout,
    show_layout: BindGroupLayout,
    /// For a format: a picture smoothly enlarged, one with square pixels, and one over others.
    formats: Vec<(TextureFormat, [RenderPipeline; 3])>,
    filter: Sampler,
    /// Work the graphics card has not finished, oldest first.
    busy: std::collections::VecDeque<SubmissionIndex>,
    vertices: Vec<u8>,
    uploads: Vec<u8>,
    steps: Vec<Step>,
}

/// What the game drew and no one has shown yet, frame by frame. When the graphics card is slower than the game, frames that a newer one
/// replaces are left out, so that this never grows without end.
#[derive(Default)]
pub struct Pending { frames: std::collections::VecDeque<Vec<Event>>, /** Too much was left out: the renderer must be told everything again. */ pub lost: bool, pub left_out: u64 }
impl Pending {
    /// Frames kept while no one shows them at all, about two seconds.
    const MOST: usize = 120;
    pub fn push(&mut self, new: Vec<Event>) {
        if let Some(k) = whole(&new) {
            for f in &mut self.frames {
                if whole(f) != Some(k) { continue; }
                f.retain(|e| !matches!(e, Event::Shape(_)));
                self.left_out += 1;
            }
        }
        self.frames.push_back(new);
        if self.frames.len() > Self::MOST { self.frames.clear(); self.lost = true; }
    }
    pub fn take(&mut self) -> Vec<Event> { self.frames.drain(..).flatten().collect() }
}
/// The picture that a frame draws anew from edge to edge, as every one in flight does: it has many shapes of the world, all in one picture.
fn whole(f: &[Event]) -> Option<usize> {
    let (mut world, mut at) = (0, None);
    for e in f {
        let Event::Shape(s) = e else { continue };
        let k = PICTURES.iter().position(|p| s.clip[0] >= p[0] && s.clip[1] >= p[1] && s.clip[2] < p[0] + WIDE && s.clip[3] < p[1] + HIGH)?;
        if at.is_some_and(|a| a != k) { return None; }
        at = Some(k);
        world += s.corners.iter().all(|c| c.depth > 0.0) as usize;
    }
    if world >= 100 { at } else { None }
}

impl Renderer {
    /// Wait until the card has at most one picture left to finish. Without this the library takes work without end, and memory with it.
    pub fn catch_up(&mut self) {
        while self.busy.len() > 1 {
            let i = self.busy.pop_front();
            let _ = self.device.poll(PollType::Wait { submission_index: i, timeout: Some(std::time::Duration::from_secs(2)) });
        }
    }
    pub fn new(adapter: &Adapter, look: Look) -> Result<Renderer, Error> {
        let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor { required_limits: Limits { max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d, ..Default::default() }, ..Default::default() }))?;
        let shapes = device.create_shader_module(include_wgsl!("shapes.wgsl"));
        let memory = device.create_texture(&TextureDescriptor { label: Some("video memory"), size: Extent3d { width: 1024, height: 512, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1,
            dimension: TextureDimension::D2, format: TextureFormat::R16Uint, usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST, view_formats: &[], texture_binding_view_dimension: None });
        let uniform = device.create_buffer(&BufferDescriptor { label: Some("target"), size: 16, usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST, mapped_at_creation: false });
        let entry = |binding, visibility, ty| BindGroupLayoutEntry { binding, visibility, ty, count: None };
        let picture = |sample_type| BindingType::Texture { sample_type, view_dimension: TextureViewDimension::D2, multisampled: false };
        let scene_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor { label: Some("scene"), entries: &[
            entry(0, ShaderStages::VERTEX_FRAGMENT, BindingType::Buffer { ty: BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
            entry(1, ShaderStages::FRAGMENT, picture(TextureSampleType::Uint))] });
        let show_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor { label: Some("show"), entries: &[
            entry(0, ShaderStages::FRAGMENT, picture(TextureSampleType::Float { filterable: true })), entry(1, ShaderStages::FRAGMENT, BindingType::Sampler(SamplerBindingType::Filtering))] });
        let view = memory.create_view(&Default::default());
        let scene = device.create_bind_group(&BindGroupDescriptor { label: Some("scene"), layout: &scene_layout, entries: &[
            BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }, BindGroupEntry { binding: 1, resource: BindingResource::TextureView(&view) }] });
        let filter = device.create_sampler(&SamplerDescriptor { mag_filter: FilterMode::Linear, min_filter: FilterMode::Linear, ..Default::default() });
        let mut r = Renderer { device, queue, look, memory, uniform, scene, twins: vec![], paints: vec![], shapes, scene_layout, show_layout, formats: vec![], filter, busy: Default::default(), vertices: vec![], uploads: vec![], steps: vec![] };
        r.set_up();
        Ok(r)
    }
    pub fn look(&self) -> Look { self.look }
    /// Change size or smoothness. What was drawn is kept, stretched to fit, until the game draws its next picture.
    pub fn change(&mut self, look: Look) {
        if look == self.look { return; }
        let (old, was) = (std::mem::take(&mut self.twins), self.look);
        self.look = look;
        self.set_up();
        // The middle 320 x 240 stays in the middle.
        let k = look.height as f32 / was.height as f32;
        let (w, h) = (was.width as f32 * k, look.height as f32);
        let mut e = self.device.create_command_encoder(&Default::default());
        self.pipeline(COLOURS);
        for (a, b) in old.iter().zip(&self.twins) { self.put(&mut e, &a.bind, &b.view, COLOURS, [(look.width as f32 - w) / 2.0, 0.0, w, h], 0); }
        self.queue.submit([e.finish()]);
    }
    fn set_up(&mut self) {
        let samples = if self.look.edges { 4 } else { 1 };
        self.twins = (0..2).map(|_| self.twin()).collect();
        let l = self.look;
        let mut u = vec![];
        // Whole pixels around the middle, whatever the width.
        for v in [l.width as f32 * HIGH as f32 / l.height as f32, HIGH as f32, (l.width as f32 * HIGH as f32 / l.height as f32 - WIDE as f32) / 2.0] { u.extend(v.to_le_bytes()); }
        u.extend((l.pictures as u32).to_le_bytes());
        self.queue.write_buffer(&self.uniform, 0, &u);
        let layout = self.device.create_pipeline_layout(&PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&self.scene_layout)], immediate_size: 0 });
        let mut all = vec![Paint::Solid, Paint::SolidPart];
        for k in 0..4 { all.extend([Paint::Blend(k), Paint::BlendPart(k)]); }
        self.paints = all.into_iter().map(|p| {
            let (part, blend) = match p { Paint::Solid => (0.0, None), Paint::SolidPart => (1.0, None), Paint::Blend(b) => (0.0, Some(b)), Paint::BlendPart(b) => (2.0, Some(b)) };
            // Half and half, sum, difference, a quarter added.
            let alpha = match blend { Some(0) => 0.5, Some(3) => 0.25, _ => 1.0 };
            let blend = blend.map(|b| {
                let color = match b {
                    0 => BlendComponent { src_factor: BlendFactor::SrcAlpha, dst_factor: BlendFactor::OneMinusSrcAlpha, operation: BlendOperation::Add },
                    2 => BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::One, operation: BlendOperation::ReverseSubtract },
                    _ => BlendComponent { src_factor: BlendFactor::SrcAlpha, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
                };
                BlendState { color, alpha: BlendComponent::REPLACE }
            });
            let attributes = vertex_attr_array![0 => Float32x3, 1 => Unorm8x4, 2 => Float32x2, 3 => Uint8x4, 4 => Uint32x3];
            let options = [("PART", part), ("ALPHA", alpha)];
            let pipeline = self.device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some("shapes"), layout: Some(&layout),
                vertex: VertexState { module: &self.shapes, entry_point: Some("corner"), compilation_options: Default::default(), buffers: &[Some(VertexBufferLayout { array_stride: VERTEX, step_mode: VertexStepMode::Vertex, attributes: &attributes })] },
                primitive: Default::default(), depth_stencil: None, multisample: MultisampleState { count: samples, ..Default::default() },
                fragment: Some(FragmentState { module: &self.shapes, entry_point: Some("paint"), compilation_options: PipelineCompilationOptions { constants: &options, ..Default::default() },
                    targets: &[Some(ColorTargetState { format: COLOURS, blend, write_mask: ColorWrites::COLOR })] }),
                multiview_mask: None, cache: None });
            (p, pipeline)
        }).collect();
    }
    fn texture(&self, w: u32, h: u32, samples: u32, usage: TextureUsages) -> Texture {
        self.device.create_texture(&TextureDescriptor { label: None, size: Extent3d { width: w, height: h, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: samples, dimension: TextureDimension::D2,
            format: COLOURS, usage, view_formats: &[], texture_binding_view_dimension: None })
    }
    fn twin(&self) -> Twin {
        let (w, h) = (self.look.width, self.look.height);
        let texture = self.texture(w, h, 1, TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC | TextureUsages::COPY_DST);
        let view = texture.create_view(&Default::default());
        let smooth = self.look.edges.then(|| { let t = self.texture(w, h, 4, TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST); let v = t.create_view(&Default::default()); (t, v) });
        let bind = self.to_show(&view);
        Twin { texture, view, smooth, bind }
    }
    fn to_show(&self, view: &TextureView) -> BindGroup {
        self.device.create_bind_group(&BindGroupDescriptor { label: Some("show"), layout: &self.show_layout, entries: &[
            BindGroupEntry { binding: 0, resource: BindingResource::TextureView(view) }, BindGroupEntry { binding: 1, resource: BindingResource::Sampler(&self.filter) }] })
    }

    /// Draw what the game drew.
    pub fn draw(&mut self, events: &[Event]) {
        for e in events { self.take(e); }
        self.submit();
    }
    fn take(&mut self, e: &Event) {
        match e {
            Event::Texture { x, y, w, h, data } => self.upload(*x, *y, *w, *h, data),
            Event::Shape(s) => self.shape(s),
            Event::Fill { x, y, w, h, rgb } => {
                let (x, y, w, h) = (*x as i32, *y as i32, *w as i32, *h as i32);
                for k in 0..2 {
                    let [px, py] = PICTURES[k];
                    if x >= px + WIDE || x + w <= px || y >= py + HIGH || y + h <= py { continue; }
                    let corners = corners([x - px, y - py, w, h], [0; 2]).map(|c| Corner { rgb: *rgb, ..c });
                    self.quad(k, &corners, Paint::Solid, 0, 0, 0, [0; 4], [px, py, px + WIDE - 1, py + HIGH - 1]);
                }
            }
            Event::Image { x, y, w, h, data } => {
                if (0..2).any(|k| meets(k, *x, *y, *w, *h)) { self.upload(*x, *y, *w, *h, data); self.direct([*x, *y], [*x, *y], *w, *h); }
            }
            Event::Copy { from, to, w, h } => {
                let place = |p: &[u32; 2]| PICTURES.iter().position(|q| [q[0] as u32, q[1] as u32] == *p);
                match (place(from), place(to)) {
                    (Some(a), Some(b)) if (*w, *h) == (WIDE as u32, HIGH as u32) => self.steps.push(Step::CopyTwin { from: a, to: b }),
                    _ => self.direct(*from, *to, *w, *h),
                }
            }
        }
    }
    fn upload(&mut self, x: u32, y: u32, w: u32, h: u32, data: &[u16]) {
        if x + w > 1024 || y + h > 512 { return; }
        while self.uploads.len() % COPY_BYTES_PER_ROW_ALIGNMENT as usize != 0 { self.uploads.push(0); }
        let at = self.uploads.len() as u64;
        for row in data.chunks_exact(w as usize) {
            for v in row { self.uploads.extend(v.to_le_bytes()); }
            while self.uploads.len() % COPY_BYTES_PER_ROW_ALIGNMENT as usize != 0 { self.uploads.push(0); }
        }
        self.steps.push(Step::Upload { at, x, y, w, h });
    }
    /// Put a part of video memory on the pictures it lands on.
    fn direct(&mut self, from: [u32; 2], to: [u32; 2], w: u32, h: u32) {
        for k in 0..2 {
            if !meets(k, to[0], to[1], w, h) { continue; }
            let [px, py] = PICTURES[k];
            let c = corners([to[0] as i32 - px, to[1] as i32 - py, w as i32, h as i32], [from[0] as i32, from[1] as i32]);
            self.beside(k, [c[0].at, c[3].at]);
            self.quad(k, &c, Paint::Solid, TEXTURED | RAW | DIRECT, 0, 0, [0; 4], [px, py, px + WIDE - 1, py + HIGH - 1]);
        }
    }
    /// An opaque flat picture that reaches the edge of the original's covers what a wide picture has beside it: black there.
    /// `at`: its first and last corner. Small things at the edge are left alone.
    fn beside(&mut self, k: usize, at: [[f32; 2]; 2]) {
        let m = self.look.margin() as f32 + 1.0;
        let ([x0, y0], [x1, y1]) = (at[0], at[1]);
        if m <= 1.0 || y1 - y0 < 32.0 { return; }
        let py = PICTURES[k][1];
        for (on, a, b) in [(x0 <= 0.0, -m, 0.0), (x1 >= (WIDE - 1) as f32, WIDE as f32, WIDE as f32 + m)] {
            if !on { continue; }
            let c = [[a, y0], [b, y0], [a, y1], [b, y1]].map(|at| Corner { at, ..Default::default() });
            self.quad(k, &c, Paint::Solid, 0, 0, 0, [0; 4], [i32::MIN, py, i32::MAX, py + HIGH - 1]);
        }
    }
    fn shape(&mut self, s: &Shape) {
        let Some(k) = PICTURES.iter().position(|p| s.clip[0] >= p[0] && s.clip[1] >= p[1] && s.clip[2] < p[0] + WIDE && s.clip[3] < p[1] + HIGH) else { return };
        let [px, py] = PICTURES[k].map(|v| v as f32);
        let world = s.corners.iter().all(|c| c.depth > 0.0);
        let mut c: Vec<Corner> = s.corners.iter().map(|c| Corner { at: [c.at[0] - px, c.at[1] - py], depth: if world { c.depth } else { 1.0 }, ..*c }).collect();
        if c.len() == 2 { c = line(c[0], c[1]); }
        let least = |g: fn(&Corner) -> f32| c.iter().map(g).fold(f32::MAX, f32::min);
        let most = |g: fn(&Corner) -> f32| c.iter().map(g).fold(f32::MIN, f32::max);
        let (u0, u1, v0, v1) = (least(|c| c.uv[0]), most(|c| c.uv[0]), least(|c| c.uv[1]), most(|c| c.uv[1]));
        let (x0, x1) = (least(|c| c.at[0]), most(|c| c.at[0]));
        let (y0, y1) = (least(|c| c.at[1]), most(|c| c.at[1]));
        let mut limits = [0; 4];
        if s.textured {
            // Things in the world show each point's nearest place, as the original; flat things are pixel for pixel, their last place
            // just outside.
            let ([bu, du], [bv, dv]) = if world { ([0.5, 0.0], [0.5, 0.0]) } else { (way(&c, 0), way(&c, 1)) };
            limits = [u0, v0, (u1 - du).max(u0), (v1 - dv).max(v0)].map(|v| v.clamp(0.0, 255.0) as u8);
            if s.window[0] | s.window[1] != 0 { limits = [0, 0, 255, 255]; }
            for k in &mut c { k.uv[0] += bu; k.uv[1] += bv; }
        }
        // Whole-width dimming and backgrounds reach the edges of a wide picture.
        let mut everywhere = world;
        if !world && s.side == 0 && !s.textured && x0 <= 0.0 && x1 >= (WIDE - 1) as f32 {
            everywhere = true;
            let m = self.look.margin() as f32 + 1.0;
            for k in &mut c { if k.at[0] == x0 { k.at[0] -= m; } if k.at[0] == x1 { k.at[0] += m; } }
        }
        if !world && s.side == 0 && s.textured && s.blend.is_none() { self.beside(k, [[x0, y0], [x1, y1]]); }
        let flags = s.page & 0x1ff | if s.textured { TEXTURED } else { 0 } | if s.raw { RAW } else { 0 } | if world { WORLD } else { 0 };
        let window = s.window[0] | s.window[1] << 5 | s.window[2] << 10 | s.window[3] << 15;
        // Readouts at the edges of a wide picture.
        if !world && s.side != 0 {
            everywhere = true;
            let m = (self.look.width as f32 * HIGH as f32 / self.look.height as f32 - WIDE as f32).max(0.0) / 2.0 * s.side as f32;
            for k in &mut c { k.at[0] += m; }
        }
        let clip = if everywhere { [i32::MIN, s.clip[1], i32::MAX, s.clip[3]] } else { s.clip };
        match s.blend {
            None => self.quad(k, &c, Paint::Solid, flags, s.palette, window, limits, clip),
            Some(b) if !s.textured => self.quad(k, &c, Paint::Blend(b), flags, 0, 0, limits, clip),
            Some(b) => { self.quad(k, &c, Paint::SolidPart, flags, s.palette, window, limits, clip); self.quad(k, &c, Paint::BlendPart(b), flags, s.palette, window, limits, clip); }
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn quad(&mut self, twin: usize, c: &[Corner], paint: Paint, flags: u32, palette: u32, window: u32, limits: [u8; 4], clip: [i32; 4]) {
        let from = (self.vertices.len() as u64 / VERTEX) as u32;
        for k in [0, 1, 2, 1, 2, 3].into_iter().take(if c.len() == 4 { 6 } else { 3 }) {
            let v = &c[k];
            for f in [v.at[0], v.at[1], if v.depth > 0.0 { v.depth } else { 1.0 }] { self.vertices.extend(f.to_le_bytes()); }
            self.vertices.extend([v.rgb[0], v.rgb[1], v.rgb[2], 255]);
            for f in v.uv { self.vertices.extend(f.to_le_bytes()); }
            self.vertices.extend(limits);
            for i in [flags, palette, window] { self.vertices.extend(i.to_le_bytes()); }
        }
        let to = (self.vertices.len() as u64 / VERTEX) as u32;
        let everywhere = clip[0] == i32::MIN;
        if let Some(Step::Draw { twin: t, paint: p, clip: c, part, .. }) = self.steps.last_mut() { if (*t, *p, *c) == (twin, paint, clip) { part.end = to; return; } }
        self.steps.push(Step::Draw { twin, paint, everywhere, clip, part: from..to });
    }
    fn submit(&mut self) {
        if self.steps.is_empty() { return; }
        let buffer = |data: &[u8], usage| { let b = self.device.create_buffer(&BufferDescriptor { label: None, size: (data.len().max(4) as u64 + 3) & !3, usage: usage | BufferUsages::COPY_DST, mapped_at_creation: false }); self.queue.write_buffer(&b, 0, data); b };
        let vertices = buffer(&self.vertices, BufferUsages::VERTEX);
        let uploads = buffer(&self.uploads, BufferUsages::COPY_SRC);
        let mut e = self.device.create_command_encoder(&Default::default());
        let steps = std::mem::take(&mut self.steps);
        let mut drawn = [false; 2];
        let mut i = 0;
        while i < steps.len() {
            match &steps[i] {
                Step::Upload { at, x, y, w, h } => {
                    let row = (w * 2).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT);
                    e.copy_buffer_to_texture(TexelCopyBufferInfo { buffer: &uploads, layout: TexelCopyBufferLayout { offset: *at, bytes_per_row: Some(row), rows_per_image: Some(*h) } },
                        TexelCopyTextureInfo { texture: &self.memory, mip_level: 0, origin: Origin3d { x: *x, y: *y, z: 0 }, aspect: TextureAspect::All }, Extent3d { width: *w, height: *h, depth_or_array_layers: 1 });
                    i += 1;
                }
                Step::CopyTwin { from, to } => {
                    let (a, b) = (&self.twins[*from], &self.twins[*to]);
                    let (a, b) = match (&a.smooth, &b.smooth) { (Some(a), Some(b)) => (&a.0, &b.0), _ => (&a.texture, &b.texture) };
                    e.copy_texture_to_texture(a.as_image_copy(), b.as_image_copy(), a.size());
                    drawn[*to] = true;
                    i += 1;
                }
                Step::Draw { twin, .. } => {
                    let t = &self.twins[*twin];
                    drawn[*twin] = true;
                    let mut p = pass(&mut e, t.smooth.as_ref().map_or(&t.view, |s| &s.1), None, LoadOp::Load);
                    p.set_bind_group(0, &self.scene, &[]);
                    p.set_vertex_buffer(0, vertices.slice(..));
                    while let Some(Step::Draw { twin: k, paint, everywhere, clip, part }) = steps.get(i) {
                        if k != twin { break; }
                        let [x, y, w, h] = self.scissor(*twin, *everywhere, *clip);
                        if w > 0 && h > 0 {
                            p.set_scissor_rect(x, y, w, h);
                            p.set_pipeline(&self.paints.iter().find(|p| p.0 == *paint).unwrap().1);
                            p.draw(part.clone(), 0..1);
                        }
                        i += 1;
                    }
                }
            }
        }
        for (k, t) in self.twins.iter().enumerate() { if let (true, Some(s)) = (drawn[k], &t.smooth) { drop(pass(&mut e, &s.1, Some(&t.view), LoadOp::Load)); } }
        self.queue.submit([e.finish()]);
        self.vertices.clear();
        self.uploads.clear();
    }
    fn scissor(&self, twin: usize, everywhere: bool, clip: [i32; 4]) -> [u32; 4] {
        let (w, h) = (self.look.width, self.look.height);
        let k = h as f32 / HIGH as f32;
        let [px, py] = PICTURES[twin];
        let left = (w as f32 - WIDE as f32 * k) / 2.0;
        let x = |v: i32| (left + (v - px) as f32 * k).round().clamp(0.0, w as f32) as u32;
        let y = |v: i32| ((v - py) as f32 * k).round().clamp(0.0, h as f32) as u32;
        let (x0, x1) = if everywhere { (0, w) } else { (x(clip[0]), x(clip[2] + 1)) };
        let (y0, y1) = (y(clip[1]), y(clip[3] + 1));
        [x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0)]
    }

    /// Show a picture in the middle of a window's surface, as large as fits.
    pub fn present(&mut self, to: &TextureView, format: TextureFormat, size: [u32; 2], source: Source, over: Option<&[u8]>) {
        let mut e = self.device.create_command_encoder(&Default::default());
        drop(pass(&mut e, to, None, LoadOp::Clear(Color::BLACK)));
        let fit = |w: f32, h: f32| { let k = (size[0] as f32 / w).min(size[1] as f32 / h); [(size[0] as f32 - w * k) / 2.0, (size[1] as f32 - h * k) / 2.0, w * k, h * k] };
        match source {
            Source::Black => {}
            Source::Fine(k) => {
                self.pipeline(format);
                self.put(&mut e, &self.twins[k].bind, to, format, fit(self.look.width as f32, self.look.height as f32), 0);
            }
            Source::Bytes(w, h, rgb, crisp) => {
                self.pipeline(format);
                let data: Vec<u8> = rgb.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect();
                let bind = self.picture(w as u32, h as u32, &data);
                self.put(&mut e, &bind, to, format, fit(WIDE as f32, HIGH as f32), if crisp { 1 } else { 0 });
            }
        }
        if let Some(d) = over {
            self.pipeline(format);
            let bind = self.picture(WIDE as u32, HIGH as u32, d);
            let at = fit(WIDE as f32, HIGH as f32);
            self.put(&mut e, &bind, to, format, at, 2);
        }
        let done = self.queue.submit([e.finish()]);
        self.busy.extend(done);
    }
    pub fn show(&mut self, t: SurfaceTexture) { self.queue.present(t) }
    fn picture(&self, w: u32, h: u32, data: &[u8]) -> BindGroup {
        let t = self.texture(w, h, 1, TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST);
        self.queue.write_texture(t.as_image_copy(), data, TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None }, t.size());
        self.to_show(&t.create_view(&Default::default()))
    }
    fn pipeline(&mut self, format: TextureFormat) {
        if self.formats.iter().any(|p| p.0 == format) { return; }
        let layout = self.device.create_pipeline_layout(&PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&self.show_layout)], immediate_size: 0 });
        let pipelines = [("show", None), ("crisp", None), ("over", Some(BlendState::ALPHA_BLENDING))].map(|(how, blend)| self.device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("show"), layout: Some(&layout), vertex: VertexState { module: &self.shapes, entry_point: Some("whole"), compilation_options: Default::default(), buffers: &[] },
            primitive: PrimitiveState { topology: PrimitiveTopology::TriangleStrip, ..Default::default() }, depth_stencil: None, multisample: Default::default(),
            fragment: Some(FragmentState { module: &self.shapes, entry_point: Some(how), compilation_options: Default::default(), targets: &[Some(ColorTargetState { format, blend, write_mask: ColorWrites::ALL })] }), multiview_mask: None, cache: None }));
        self.formats.push((format, pipelines));
    }
    fn put(&self, e: &mut CommandEncoder, from: &BindGroup, to: &TextureView, format: TextureFormat, at: [f32; 4], how: usize) {
        let Some((_, pipelines)) = self.formats.iter().find(|p| p.0 == format) else { return };
        let mut p = pass(e, to, None, LoadOp::Load);
        p.set_pipeline(&pipelines[how]);
        p.set_bind_group(0, from, &[]);
        p.set_viewport(at[0], at[1], at[2], at[3], 0.0, 1.0);
        p.draw(0..4, 0..1);
    }
    /// The fine twin of a picture as RGB bytes, for tests.
    pub fn grab(&mut self, k: usize) -> Vec<u8> {
        let (w, h) = (self.look.width, self.look.height);
        let row = (w * 4).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT);
        let b = self.device.create_buffer(&BufferDescriptor { label: None, size: (row * h) as u64, usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut e = self.device.create_command_encoder(&Default::default());
        e.copy_texture_to_buffer(self.twins[k].texture.as_image_copy(), TexelCopyBufferInfo { buffer: &b, layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } }, self.twins[k].texture.size());
        self.queue.submit([e.finish()]);
        b.map_async(MapMode::Read, .., |r| r.expect("picture"));
        self.device.poll(PollType::wait_indefinitely()).expect("graphics card");
        let d = b.get_mapped_range(..).expect("picture");
        (0..h as usize).flat_map(|y| d[y * row as usize..][..w as usize * 4].chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect::<Vec<_>>()).collect()
    }
}
fn pass<'e>(e: &'e mut CommandEncoder, view: &TextureView, resolve: Option<&TextureView>, load: LoadOp<Color>) -> RenderPass<'e> {
    e.begin_render_pass(&RenderPassDescriptor { color_attachments: &[Some(RenderPassColorAttachment { view, depth_slice: None, resolve_target: resolve, ops: Operations { load, store: StoreOp::Store } })], ..Default::default() })
}
fn meets(k: usize, x: u32, y: u32, w: u32, h: u32) -> bool {
    let [px, py] = PICTURES[k];
    let (x, y, w, h) = (x as i32, y as i32, w as i32, h as i32);
    x < px + WIDE && x + w > px && y < py + HIGH && y + h > py
}
fn corners([x, y, w, h]: [i32; 4], [u, v]: [i32; 2]) -> [Corner; 4] {
    [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| Corner { at: [(x + i * w) as f32, (y + j * h) as f32], depth: 1.0, rgb: [255; 3], uv: [(u + i * w) as f32, (v + j * h) as f32] })
}
/// A line covers whole pixels of the original, so it becomes a strip one of them wide.
fn line(a: Corner, b: Corner) -> Vec<Corner> {
    let flat = (b.at[0] - a.at[0]).abs() >= (b.at[1] - a.at[1]).abs();
    let i = if flat { 0 } else { 1 };
    let (mut a, mut b) = if a.at[i] <= b.at[i] { (a, b) } else { (b, a) };
    b.at[i] += 1.0;
    let (mut c, mut d) = (a, b);
    c.at[1 - i] += 1.0;
    d.at[1 - i] += 1.0;
    a.depth = 1.0; b.depth = 1.0; c.depth = 1.0; d.depth = 1.0;
    vec![a, b, c, d]
}
/// For a flat shape, along texture axis `k`: what to add to its places, and how far the last one is outside. When the picture is
/// mirrored, places count down from the far side of the first.
fn way(c: &[Corner], k: usize) -> [f32; 2] {
    let (mut up, mut down) = (false, false);
    for a in 0..c.len() { for b in 0..a {
        let d = c[a].uv[k] - c[b].uv[k];
        for i in 0..2 {
            if c[a].at[1 - i] != c[b].at[1 - i] { continue; }
            let s = d * (c[a].at[i] - c[b].at[i]);
            up |= s > 0.0; down |= s < 0.0;
        }
    } }
    if down && !up { [0.999, 0.0] } else { [0.0, 1.0] }
}
/// The graphics card to use, able to show on `surface` if there is one.
/// The card named `wanted`, or else the fastest. For a window that should be the card its screen is connected to: in a computer with two,
/// pictures of the other one are copied across, and in a window that was seen to stand still for half a second about once a second.
pub fn find_card(instance: &Instance, surface: Option<&Surface>, wanted: Option<&str>) -> Result<Adapter, Error> {
    if let Some(name) = wanted {
        let mut all = pollster::block_on(instance.enumerate_adapters(Backends::all()));
        // DirectX first: an Intel UHD's Vulkan driver took every picture, reported no error and showed a white window.
        all.sort_by_key(|a| a.get_info().backend != Backend::Dx12);
        if let Some(a) = all.into_iter().find(|a| a.get_info().name.contains(name) && surface.is_none_or(|s| a.is_surface_supported(s))) { return Ok(a); }
    }
    let ask = |force_fallback_adapter| pollster::block_on(instance.request_adapter(&RequestAdapterOptions { power_preference: PowerPreference::HighPerformance, force_fallback_adapter, compatible_surface: surface, ..Default::default() }));
    Ok(ask(false).or_else(|_| ask(true))?)
}
pub fn instance(display: Option<Box<dyn wgt::WgpuHasDisplayHandle>>) -> Instance {
    // Drawn through the composition of Windows. The plain way allows one chain of pictures for a window, and the graphics library makes a new
    // one for every size: Windows then refused it, for seconds or for good, when the window changed between full screen and not.
    let backend_options = BackendOptions { dx12: Dx12BackendOptions { presentation_system: Dx12SwapchainKind::DxgiFromVisual, ..Default::default() }, ..Default::default() };
    Instance::new(InstanceDescriptor { backends: Backends::from_env().filter(|b| !b.is_empty()).unwrap_or(Backends::DX12 | Backends::VULKAN), flags: InstanceFlags::default(), memory_budget_thresholds: Default::default(), backend_options, display })
}
