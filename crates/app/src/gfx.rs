//! Draws the settings window on the graphics card. Exists only while the window is open.
use crate::areas::*;
use crate::backdrop::{self, Picture};
use crate::paint::{Paint, Scene};
use crate::skin::{Quality, Skin, TABLE, UNIFORM};
use crate::text::{GlyphKey, Style, Text};
use bytemuck::{Pod, Zeroable};
use raw_window_handle::{RawWindowHandle, Win32WindowHandle};
use rustc_hash::FxHashMap;
use std::num::NonZeroIsize;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default, Debug)]
pub struct Quad {
    pub rect: [f32; 4],
    /// left, top, right, bottom
    pub clip: [f32; 4],
    pub color: [f32; 4],
    /// Glass: the sizes of the two drops that flow into one, zeros for one plain pane.
    pub color2: [f32; 4],
    /// radius, border, softness, kind (0 shape, 1 letter, 2 glass, 3 picture, 4 line); the border of
    /// glass is its glow under a finger, plus 2 when it carries no letters
    pub a: [f32; 4],
    pub b: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    size: [f32; 2],
    time: f32,
    light: f32,
    mouse: [f32; 2],
    scale: f32,
    pad: f32,
    drift: [f32; 4],
    /// kind of background, dimming of the picture, its level of detail, 1 for own colours
    look: [f32; 4],
    /// part of the picture that is seen: across, down; brightness and softness of the background
    fit: [f32; 4],
    /// own colours, see `backdrop::tones`
    tones: [[f32; 4]; 4],
    /// The look of the glass, as `glass.wgsl` explains.
    look_of_glass: [[f32; 4]; UNIFORM],
}

/// What is behind the panes.
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Back {
    #[default]
    Silk,
    Flat,
    Gradient,
    Photo,
}

/// The person's own picture on the graphics card.
struct Photo {
    bind: wgpu::BindGroup,
    size: (u32, u32),
    generation: u32,
}

/// What one frame looks like.
#[derive(Default)]
pub struct Frame {
    pub quads: Vec<Quad>,
    /// Positions in `quads` before which the picture below must be photographed again.
    pub snaps: Vec<u32>,
}

/// What the processor draws with and on: the letters, the picture and whether it is what was sent.
struct Easel {
    window: isize,
    paint: Paint,
    letters: Vec<u8>,
    px: Vec<u32>,
}

impl Easel {
    /// Put the finished picture into the window.
    fn show(&self, w: u32, h: u32) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Gdi::*;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                // From the top down.
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let window = HWND(self.window as *mut _);
        unsafe {
            let dc = GetDC(Some(window));
            SetDIBitsToDevice(dc, 0, 0, w, h, 0, 0, 0, h, self.px.as_ptr().cast(), &info, DIB_RGB_COLORS);
            ReleaseDC(Some(window), dc);
        }
    }
}

/// Failures matter only while developing; the caller tries the next graphics system.
fn note(e: impl std::fmt::Debug) {
    if cfg!(debug_assertions) {
        eprintln!("graphics: {e:?}");
    }
}

const ATLAS: u32 = 1024;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
/// The small background keeps fine steps: eight bits enlarged would show as lines.
const FINE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

const SHARE: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::Constant,
    dst_factor: wgpu::BlendFactor::OneMinusConstant,
    operation: wgpu::BlendOperation::Add,
};

struct Tex {
    tex: wgpu::Texture,
    view: wgpu::TextureView,
    w: u32,
    h: u32,
}

struct Targets {
    back: Tex,
    scene: Tex,
    snap: Tex,
    chain: Vec<Tex>,
    bind_back: wgpu::BindGroup,
    bind_scene: wgpu::BindGroup,
    bind_snap: wgpu::BindGroup,
    bind_chain: Vec<wgpu::BindGroup>,
    /// What the glass reads, for each step at which the blur may stop on its way back up.
    bind_glass: Vec<wgpu::BindGroup>,
    /// The picture below the glass, a little blurred. As fine as half the points of the window.
    mid: Tex,
    /// The silk made softer: where to, what the pass reads and what is shown.
    soft: Option<(Tex, wgpu::BindGroup)>,
    /// On a slow computer: the blurred background, kept until the background is drawn anew, and
    /// the glass that reads it.
    kept: Option<(Tex, wgpu::BindGroup)>,
    /// The halving `mid` is as large as.
    middle: usize,
    /// The blur of the background alone, kept while the background stands.
    bare: Option<Bare>,
}

/// Copies of the two blurred pictures the glass over the background reads; the sharp one is cheap
/// to draw anew.
struct Bare {
    blur: Tex,
    mid: Tex,
    bind: wgpu::BindGroup,
    /// The halving `blur` is a copy of.
    stop: usize,
}

/// Seconds between two pictures of a moving background, as usual and on a slow computer.
const STEP: f64 = 0.028;
const SLOW_STEP: f64 = 0.19;
/// Where the processor draws, every new background takes all its cores: fewer of them.
const PROCESSOR_STEP: f64 = 0.33;

pub struct Gfx {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    samp: wgpu::Sampler,
    tex_layout: wgpu::BindGroupLayout,
    globals: wgpu::Buffer,
    bind_globals: wgpu::BindGroup,
    background: wgpu::RenderPipeline,
    silk: wgpu::RenderPipeline,
    copy: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    quads: wgpu::RenderPipeline,
    buffer: wgpu::Buffer,
    capacity: usize,
    atlas: Tex,
    image: Tex,
    glyphs: FxHashMap<GlyphKey, Option<Slot>>,
    pen: (u32, u32, u32),
    t: Targets,
    back_drawn: f64,
    back_light: f32,
    eco: bool,
    skin: Skin,
    /// The profile of the edge and how far it reaches, worked out when the look changes.
    edge: [[f32; 4]; TABLE],
    furthest: f32,
    /// How finely glass was drawn last.
    level: u8,
    kind: Back,
    /// The silk stands: medium graphics.
    frozen: bool,
    dim: f32,
    blur: f32,
    photo: Option<Photo>,
    photo_pipe: wgpu::RenderPipeline,
    /// Made when the silk is first asked to be softer: the window need not wait for it.
    soften: Option<wgpu::RenderPipeline>,
    shader: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    /// Own colours of the background.
    tones: Option<[[f32; 4]; 4]>,
    /// The quads that are in `buffer` and on the scene, and where its first glass over shapes is.
    prev: Vec<Quad>,
    prev_base: usize,
    prev_mouse: [f32; 2],
    prev_scale: f32,
    /// More than one and a half pixels to a point.
    fine: bool,
    /// The scene must be painted anew from the background up.
    whole: bool,
    /// Where `Targets::bare` holds the blur of the background as it is now.
    bare_read: Vec<Area>,
    /// Where all the glass over the background looked when it was last missed there.
    bare_wanted: Vec<Area>,
    /// Grows with every change of the one picture: who keeps its place in it knows when to send again.
    pub pictures: u64,
    /// The finished picture can be copied to the window without a pass of its own.
    copies: bool,
    /// The processor draws: there is no fit graphics card.
    software: bool,
    /// Then our own code draws, many times faster than Windows would with the shaders.
    easel: Option<Easel>,
    /// A slow computer: a smaller background that moves in fewer steps.
    coarse: bool,
    /// Something on the page is moving.
    pub animating: bool,
    /// A test draws to its window like the program does.
    #[cfg(test)]
    present: bool,
}

#[derive(Clone, Copy)]
struct Slot {
    uv: [f32; 4],
    left: f32,
    top: f32,
    w: f32,
    h: f32,
}

impl Gfx {
    pub fn new(hwnd: isize, hinst: isize, w: u32, h: u32, eco: bool) -> Option<Gfx> {
        // DirectX is on every Windows 10 and 11; without a fit graphics card the processor draws.
        Self::with(wgpu::Backends::DX12, false, hwnd, hinst, w, h, eco)
            .or_else(|| Self::with(wgpu::Backends::DX12, true, hwnd, hinst, w, h, eco))
    }

    fn with(backends: wgpu::Backends, software: bool, hwnd: isize, hinst: isize, w: u32, h: u32, eco: bool) -> Option<Gfx> {
        let mut d = wgpu::InstanceDescriptor::new_without_display_handle();
        d.backends = backends;
        let instance = wgpu::Instance::new(d);
        let mut win = Win32WindowHandle::new(NonZeroIsize::new(hwnd)?);
        win.hinstance = NonZeroIsize::new(hinst);
        let surface = unsafe {
            instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: Some(raw_window_handle::RawDisplayHandle::Windows(
                        raw_window_handle::WindowsDisplayHandle::new(),
                    )),
                    raw_window_handle: RawWindowHandle::Win32(win),
                })
                .map_err(note)
                .ok()?
        };
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            // Tests and debugging can ask for the processor of a computer without a graphics card.
            force_fallback_adapter: software || cfg!(any(test, debug_assertions)) && std::env::var_os("AXELKEYS_WARP").is_some(),
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .map_err(note)
        .ok()?;
        let software = adapter.get_info().device_type == wgpu::DeviceType::Cpu;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))
        .map_err(note)
        .ok()?;
        let mut config = surface.get_default_config(&adapter, w.max(1), h.max(1))?;
        config.format = FORMAT;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        config.desired_maximum_frame_latency = 1;
        let copies = surface.get_capabilities(&adapter).usages.contains(wgpu::TextureUsages::COPY_DST);
        if copies {
            config.usage |= wgpu::TextureUsages::COPY_DST;
        }
        // Tests can ask for the shaders on the processor too, to compare.
        let own = software && !(cfg!(test) && std::env::var_os("AXELKEYS_WARP").is_some_and(|v| v == "shaders"));
        // Our own picture goes straight to the window: a chain of pictures would only stand in between.
        if !own {
            surface.configure(&device, &config);
        }

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(match std::env::var("AXELKEYS_SHADER") {
                // Tests can try another shader without a new build.
                Ok(p) if cfg!(test) => std::fs::read_to_string(p).unwrap_or_default().into(),
                _ => include_str!("glass.wgsl").into(),
            }),
        });
        let glob_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let tex = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                tex(1),
                tex(2),
                tex(3),
                tex(4),
                tex(5),
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&glob_layout), Some(&tex_layout)],
            immediate_size: 0,
        });
        let pipe = |fs: &str| pipeline(&device, &layout, &shader, fs);
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_globals = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &glob_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }],
        });
        let samp = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            // Only the person's picture has levels of detail.
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let atlas = texture(&device, ATLAS, ATLAS, wgpu::TextureFormat::R8Unorm);
        let image = picture(&device, 4, 4);
        let capacity = 4096;
        let buffer = quad_buffer(&device, capacity);
        let t = targets(&device, &tex_layout, &samp, [&atlas, &image], config.width, config.height, eco, eco || own, false, false, false);
        // The graphics compiler is most of the wait for the window: the two large pipelines are
        // each made on a thread of their own, the small ones on a third.
        let (background, quads, rest) = std::thread::scope(|scope| {
            if own {
                // Only the finished picture is copied to the window.
                let copy = pipeline(&device, &layout, &shader, "fs_copy");
                return (Some(copy.clone()), copy.clone(), Some(std::array::from_fn(|_| copy.clone())));
            }
            let pipe = &pipe;
            let background = scope.spawn(move || pipe("fs_background"));
            let rest = scope.spawn(move || {
                ["fs_silk", "fs_copy", "fs_down", "fs_up", "fs_photo"].map(pipe)
            });
            let quads = pipe("fs_quad");
            (background.join().ok(), quads, rest.join().ok())
        });
        let (background, [silk, copy, down, up, photo_pipe]) = (background?, rest?);
        Some(Gfx {
            background,
            silk,
            copy,
            down,
            up,
            quads,
            photo_pipe,
            soften: None,
            shader,
            layout,
            surface,
            device,
            queue,
            config,
            samp,
            tex_layout,
            globals,
            bind_globals,
            buffer,
            capacity,
            atlas,
            image,
            glyphs: FxHashMap::default(),
            pen: (1, 1, 0),
            t,
            back_drawn: -1.0,
            back_light: 0.0,
            eco,
            skin: Skin::default(),
            edge: Skin::default().table(),
            furthest: Skin::default().furthest(),
            level: 0,
            kind: Back::Silk,
            frozen: false,
            dim: 0.0,
            blur: 0.0,
            photo: None,
            tones: None,
            prev: vec![],
            prev_base: 0,
            prev_mouse: [0.0; 2],
            prev_scale: 0.0,
            fine: false,
            whole: true,
            bare_read: vec![],
            bare_wanted: vec![],
            pictures: 0,
            copies,
            software,
            easel: own.then(|| Easel {
                window: hwnd,
                paint: Paint::new(w.max(1) as usize, h.max(1) as usize, 1.0),
                letters: vec![0; (ATLAS * ATLAS) as usize],
                px: vec![0; (w.max(1) * h.max(1)) as usize],
            }),
            coarse: false,
            animating: false,
            #[cfg(test)]
            present: false,
        })
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        if w == 0 || h == 0 || (w, h) == (self.config.width, self.config.height) {
            return;
        }
        (self.config.width, self.config.height) = (w, h);
        if self.easel.is_none() {
            self.surface.configure(&self.device, &self.config);
        }
        self.rebuild_targets();
    }

    pub fn set_eco(&mut self, eco: bool) {
        if self.eco != eco {
            self.eco = eco;
            if eco {
                // The effect preview is hidden; release its previous full-size image.
                self.image = picture(&self.device, 4, 4);
                self.pictures += 1;
            }
            self.rebuild_targets();
        }
    }

    /// Windows threw the picture away: without a graphics card it has to be put back whole.
    pub fn expose(&mut self) {
        self.whole = true;
    }

    fn rebuild_targets(&mut self) {
        if self.softened() && self.soften.is_none() && self.easel.is_none() {
            self.soften = Some(pipeline(&self.device, &self.layout, &self.shader, "fs_soften"));
        }
        let (w, h) = (self.config.width, self.config.height);
        self.t = targets(&self.device, &self.tex_layout, &self.samp, [&self.atlas, &self.image], w, h, self.eco, self.eco || !self.skin.glass || self.easel.is_some(), self.softened(), self.coarse, self.fine);
        self.back_drawn = -1.0;
        self.whole = true;
    }

    /// The silk is shown softer than it is drawn.
    fn softened(&self) -> bool {
        self.skin.back_blur > 0.0 && !self.eco
    }

    /// A new look: only numbers for the shader change, unless glass goes or comes.
    pub fn set_skin(&mut self, skin: &Skin) {
        if *skin == self.skin {
            return;
        }
        let was = (self.skin.glass, self.softened());
        self.skin = skin.tidy();
        (self.edge, self.furthest) = (self.skin.table(), self.skin.furthest());
        if was != (self.skin.glass, self.softened()) {
            self.rebuild_targets();
        }
        self.back_drawn = -1.0;
        self.whole = true;
    }

    /// How finely glass is drawn here: 2 with parting colours, 1 with one look, 0 with no bending.
    pub fn level(&self) -> u8 {
        match self.skin.quality {
            Quality::Full => 2,
            Quality::Medium => 1,
            Quality::Simple => 0,
            Quality::Auto if self.easel.as_ref().is_some_and(|e| e.paint.slow()) || self.easel.is_none() && (self.software || self.coarse) => 0,
            Quality::Auto if self.frozen => 1,
            Quality::Auto => 2,
        }
    }

    /// Halvings of the blur under the glass, no more than this window has pictures for.
    fn halvings(&self, scale: f32) -> f32 {
        self.skin.halvings(scale).min(self.t.chain.len() as f32)
    }

    /// Where the small blurs are fetched from: the halving that has two pixels to a point, and the
    /// one where the way back up may stop. A strong blur is smooth enough to be enlarged from there;
    /// the old glass goes all the way, as it did.
    fn stops(&self, asked: f32) -> (usize, usize) {
        let mid = self.t.middle;
        let enough = !self.skin.classic && asked >= mid as f32 + 2.5;
        (mid, if enough { mid + 1 } else { 0 })
    }

    /// Spare a slow computer: the background is drawn half as fine and moves in fewer steps,
    /// stands still for the moment something else on the page moves, and its blur behind the panes
    /// is worked out once for each of those steps.
    pub fn set_coarse(&mut self, coarse: bool) {
        if self.coarse != coarse {
            self.coarse = coarse;
            self.rebuild_targets();
        }
    }

    pub fn set_back(&mut self, kind: Back, frozen: bool, dim: f32, blur: f32) {
        if (kind, frozen) != (self.kind, self.frozen) {
            self.back_drawn = -1.0;
        }
        self.whole = true;
        (self.kind, self.frozen, self.dim, self.blur) = (kind, frozen, dim.clamp(0.0, 0.9), blur.clamp(0.0, 1.0));
    }

    /// Paint the background with the person's colours; none is black and white.
    pub fn set_colours(&mut self, base: Option<[u8; 3]>, silk: Option<[u8; 3]>) {
        let tones = backdrop::tones(base, silk);
        if tones != self.tones {
            (self.tones, self.back_drawn, self.whole) = (tones, -1.0, true);
        }
    }

    /// The background changes by itself and needs new frames.
    pub fn moves(&self) -> bool {
        !self.eco && !self.frozen && self.skin.back_speed > 0.0 && self.shown() == Back::Silk
    }

    /// A picture that could not be read is replaced by the silk.
    fn shown(&self) -> Back {
        if self.kind == Back::Photo && self.photo.is_none() { Back::Silk } else { self.kind }
    }

    pub fn photo_generation(&self) -> Option<u32> {
        self.photo.as_ref().map(|p| p.generation)
    }

    /// Put the picture with all its halves on the card, or free it.
    pub fn set_photo(&mut self, picture: Option<Picture>, generation: u32) {
        self.photo = None;
        self.whole = true;
        if let Some(e) = &mut self.easel {
            let p = picture.as_ref();
            e.paint.set_photo(p.map_or(0, |p| p.w as usize), p.map_or(0, |p| p.h as usize), p.map_or(&[], |p| &p.px));
        }
        let Some(mut picture) = picture else { return };
        if self.easel.is_some() {
            // The card only needs to know that there is one.
            picture = Picture { w: 1, h: 1, px: vec![0; 4] };
        }
        if picture.w.max(picture.h) > self.device.limits().max_texture_dimension_2d {
            return;
        }
        let levels = backdrop::mips(picture);
        let size = (levels[0].w, levels[0].h);
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        for (i, l) in levels.iter().enumerate() {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: i as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &l.px,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(l.w * 4), rows_per_image: None },
                wgpu::Extent3d { width: l.w, height: l.h, depth_or_array_layers: 1 },
            );
        }
        let view = tex.create_view(&Default::default());
        let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Sampler(&self.samp) }];
        entries.extend((1..=5).map(|binding| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(&view) }));
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.tex_layout, entries: &entries });
        self.photo = Some(Photo { bind, size, generation });
        if self.easel.is_some() {
            self.queue.submit([]);
        }
    }

    /// Add a line of text; `y` is the baseline. Returns its width.
    pub fn text(
        &mut self,
        out: &mut Vec<Quad>,
        t: &mut Text,
        s: &str,
        st: Style,
        x: f32,
        y: f32,
        color: [f32; 4],
        clip: [f32; 4],
    ) -> f32 {
        let (fx, whole) = (x.fract(), x.floor());
        let line = t.line(s, st);
        for &(k, at) in &line.0 {
            let at = at as f32;
            let slot = match self.glyphs.get(&k) {
                Some(s) => *s,
                None => {
                    let s = self.place(t, k);
                    self.glyphs.insert(k, s);
                    s
                }
            };
            if let Some(g) = slot {
                out.push(Quad {
                    rect: [whole + at + g.left + fx.round(), y.round() - g.top, g.w, g.h],
                    clip,
                    color,
                    color2: color,
                    a: [0.0, 0.0, 0.0, 1.0],
                    b: g.uv,
                });
            }
        }
        line.1
    }

    fn place(&mut self, t: &mut Text, k: GlyphKey) -> Option<Slot> {
        let g = t.draw(k)?;
        if g.w == 0 || g.h == 0 {
            return None;
        }
        let (mut x, mut y, mut row) = self.pen;
        if x + g.w + 1 > ATLAS {
            (x, y, row) = (1, y + row + 1, 0);
        }
        if y + g.h + 1 > ATLAS {
            // Full: start over. Letters used later in this frame are drawn again on demand.
            self.glyphs.clear();
            (x, y, row) = (1, 1, 0);
            // A kept quad may now point at another letter.
            self.whole = true;
        }
        // The processor has letters of its own; what is sent to a card that never draws would pile up.
        if let Some(e) = &mut self.easel {
            for (i, line) in g.alpha.chunks_exact(g.w as usize).enumerate() {
                let at = (y as usize + i) * ATLAS as usize + x as usize;
                e.letters[at..at + line.len()].copy_from_slice(line);
            }
        } else {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas.tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &g.alpha,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(g.w), rows_per_image: None },
                wgpu::Extent3d { width: g.w, height: g.h, depth_or_array_layers: 1 },
            );
        }
        self.pen = (x + g.w + 1, y, row.max(g.h));
        let s = ATLAS as f32;
        Some(Slot {
            uv: [x as f32 / s, y as f32 / s, (x + g.w) as f32 / s, (y + g.h) as f32 / s],
            left: g.left as f32,
            top: g.top as f32,
            w: g.w as f32,
            h: g.h as f32,
        })
    }

    /// Keep a picture for this frame; returns the part of the texture it takes.
    pub fn upload(&mut self, w: u32, h: u32, px: &[u32]) -> [f32; 2] {
        self.pictures += 1;
        if px.len() != (w * h) as usize || w == 0 || h == 0 || w.max(h) > 2048 {
            return [0.0; 2];
        }
        if let Some(e) = &mut self.easel {
            e.paint.set_image(w as usize, h as usize, px);
            return [1.0; 2];
        }
        if self.image.w < w || self.image.h < h {
            self.image = picture(&self.device, w.next_multiple_of(256), h.next_multiple_of(64));
            self.rebuild_targets();
        }
        self.queue.write_texture(
            self.image.tex.as_image_copy(),
            bytemuck::cast_slice(px),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        [w as f32 / self.image.w as f32, h as f32 / self.image.h as f32]
    }

    /// The moving background is to be drawn again.
    fn due(&self, time: f64) -> bool {
        // The clock of the silk runs as fast as the silk.
        let age = (time - self.back_drawn).abs() / f64::from(self.skin.back_speed.max(0.01));
        if !self.coarse {
            age > STEP
        } else {
            // Not in the middle of another movement: that one should be smooth.
            let step = if self.software { PROCESSOR_STEP } else { SLOW_STEP };
            age > step && (!self.animating || age > 0.8)
        }
    }

    /// Show a frame; `fresh`: its shapes differ from the last one. False when the window is covered and nothing was drawn.
    pub fn draw(&mut self, f: &Frame, time: f64, light: f32, mouse: [f32; 2], scale: f32, fresh: bool) -> bool {
        use wgpu::CurrentSurfaceTexture as C;
        if (scale >= 1.5) != self.fine {
            self.fine = !self.fine;
            self.rebuild_targets();
        }
        // Without its light the pointer changes nothing in the picture.
        let mouse = if self.skin.near > 0.0 && self.skin.glass && !self.eco { mouse } else { [-1e4; 2] };
        let level = self.level();
        if level != self.level {
            (self.level, self.whole) = (level, true);
        }
        // The window keeps the picture it was sent: with nothing new there is nothing to draw or send.
        let stands = !self.whole && mouse == self.prev_mouse && light == self.back_light && scale == self.prev_scale
            && !(self.moves() && self.due(time));
        if stands && !(fresh && differs(&self.prev, &f.quads)) {
            return true;
        }
        if self.easel.is_some() {
            return self.draw_by_processor(f, time, light, mouse, scale);
        }
        #[cfg(test)]
        let off_screen = !self.present;
        #[cfg(not(test))]
        let off_screen = false;
        let out = if off_screen {
            None // Draw the same scene off screen. No window needs to be shown on the desktop.
        } else { Some(match self.surface.get_current_texture() {
            C::Success(t) | C::Suboptimal(t) => t,
            C::Outdated | C::Lost => {
                self.surface.configure(&self.device, &self.config);
                return true;
            }
            _ => return false,
        }) };
        if f.quads.len() > self.capacity {
            self.capacity = f.quads.len().next_power_of_two();
            self.buffer = quad_buffer(&self.device, self.capacity);
            self.prev.clear();
            self.whole = true;
        }
        let size = (self.config.width, self.config.height);
        let total = f.quads.len() as u32;
        // The first glass with shapes beneath it: what is drawn from there on reads them.
        let base = f.snaps.iter().copied().find(|&s| s > 0).unwrap_or(total) as usize;
        // The pattern of the folds repeats after 64.
        let moves = self.moves();
        let at = if moves { time } else { 0.0 };
        let drift = |speed: f64| (at * speed % 64.0) as f32;
        let kind = self.shown();
        let (mut fit, mut level) = ([1.0; 2], 0.0);
        if let (Back::Photo, Some(p)) = (kind, &self.photo) {
            (fit, level) = (backdrop::cover(size, p.size), backdrop::level(size, p.size, self.blur));
        }
        let look = [match kind {
            Back::Flat => 1.0,
            Back::Gradient => 2.0,
            _ => 0.0,
        }, self.dim, level, if self.tones.is_some() { 1.0 } else { 0.0 }];
        let globals = Globals {
            size: [size.0 as f32, size.1 as f32],
            time: 0.0,
            light,
            mouse,
            scale,
            pad: drift(0.03),
            drift: [0.11, 0.09, 0.05, 0.06].map(drift),
            look,
            fit: [fit[0], fit[1], self.skin.back_bright, self.skin.back_blur],
            tones: self.tones.unwrap_or_default(),
            look_of_glass: self.skin.uniform(self.level, self.halvings(scale).min(1.0), &self.edge),
        };
        // The background moves slowly; thirty pictures a second are plenty. A standing one
        // is drawn again only when the theme or the size changes.
        let step = self.due(time);
        let painted = !self.eco && kind != Back::Photo;
        let repaint = painted && (self.back_drawn < 0.0 || light != self.back_light || moves && step);
        // A slow computer keeps the folds where the small picture has them until it is drawn again.
        if !self.coarse || repaint || !painted {
            self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        } else {
            let after = std::mem::offset_of!(Globals, look);
            let bytes = bytemuck::bytes_of(&globals);
            self.queue.write_buffer(&self.globals, 0, &bytes[..std::mem::offset_of!(Globals, pad)]);
            self.queue.write_buffer(&self.globals, after as u64, &bytes[after..]);
        }
        let whole = self.whole || repaint || light != self.back_light || scale != self.prev_scale || self.eco;
        if whole {
            self.bare_read.clear();
        }
        // Clear glass has no blur to keep; a slow computer with flat glass keeps its own, `kept`.
        if !self.eco && self.halvings(scale) > 0.0 && f.snaps.contains(&0) && (self.t.kept.is_none() || self.level > 0) {
            self.make_bare(self.stops(self.halvings(scale)).1);
        }
        // Nothing at all has changed: the scene is the picture already.
        // A list that is only shorter differs too: what was closed must not stay on the screen.
        let same = !whole && mouse == self.prev_mouse
            && !(fresh && differs(&self.prev, &f.quads));
        let damaged = if same {
            vec![]
        } else if whole {
            vec![[0, 0, size.0, size.1]]
        } else {
            let (old, now) = (&self.prev, if fresh { &f.quads } else { &self.prev });
            damage(old, now, self.prev_base, base, (mouse != self.prev_mouse).then_some(scale), size)
        };
        if (fresh || self.prev.is_empty()) && !f.quads.is_empty() {
            // Only what has changed goes to the card.
            if let Some((from, to)) = changed(&self.prev, &f.quads) {
                let offset = (from * size_of::<Quad>()) as u64;
                self.queue.write_buffer(&self.buffer, offset, bytemuck::cast_slice(&f.quads[from..to]));
            }
            self.prev.clone_from(&f.quads);
        }
        (self.prev_base, self.prev_mouse, self.prev_scale, self.back_light) = (base, mouse, scale, light);
        let mut e = self.device.create_command_encoder(&Default::default());
        if self.eco {
            let gray = 0.055 + 0.875 * f64::from(light);
            let mut clear = wgpu::Color { r: gray, g: gray, b: gray, a: 1.0 };
            // No silk here, but the base colour still shows.
            if let Some([dark, _, pale, _]) = self.tones {
                let at = |i: usize| f64::from(dark[i] + (pale[i] - dark[i]) * light);
                clear = wgpu::Color { r: at(0), g: at(1), b: at(2), a: 1.0 };
            }
            self.shapes(&mut e, 0..total, wgpu::LoadOp::Clear(clear), &self.t.bind_glass[0], &damaged);
        } else {
            if repaint {
                self.back_drawn = time.max(0.0);
                self.full(&mut e, &self.background, &self.t.bind_scene_free(), &self.t.back.view);
                if let (Some((soft, _)), Some(pipe)) = (&self.t.soft, &self.soften) {
                    self.full(&mut e, pipe, &self.t.bind_back, &soft.view);
                }
            }
            self.below(&mut e, &self.t.scene.view, &damaged);
            let mut at = 0;
            let mut snaps = f.snaps.iter().copied().chain([total]).peekable();
            let (_, stop) = self.stops(self.halvings(scale));
            let mut glass = &self.t.bind_glass[stop];
            while let Some(s) = snaps.next() {
                self.shapes(&mut e, at..s, wgpu::LoadOp::Load, glass, &damaged);
                at = s;
                if s < total {
                    let until = snaps.peek().copied().unwrap_or(total);
                    let read = under_glass(&f.quads[s as usize..until as usize], &damaged, &self.reach(scale), size);
                    if !read.is_empty() {
                        match &self.t.kept {
                            // The background alone lies beneath: its blur is made once and kept.
                            // Bent glass looks at the picture between as well, which is not kept.
                            Some((blur, bind)) if s == 0 && self.level == 0 => {
                                if whole {
                                    let all = [[0, 0, size.0, size.1]];
                                    self.photograph(&mut e, &all, false, scale);
                                    // Enlarged from where the blur stopped.
                                    let from = &self.t.bind_chain[stop];
                                    self.full(&mut e, &self.copy, from, &blur.view);
                                } else {
                                    self.below(&mut e, &self.t.snap.view, &read);
                                }
                                glass = bind;
                            }
                            _ => {
                                let bare = self.t.bare.as_ref().filter(|_| s == 0);
                                match bare {
                                    // The background has not changed: its blur is there already.
                                    Some(bare) if !whole && within(&read, &self.bare_read) => {
                                        let n = self.halvings(scale).ceil() as usize;
                                        let full = (self.t.scene.w, self.t.scene.h);
                                        let sharp: Vec<Area> = read.iter().map(|&a| grow(a, around_sharp(n), full)).collect();
                                        self.below(&mut e, &self.t.snap.view, &sharp);
                                        glass = &bare.bind;
                                    }
                                    _ => {
                                        let mut taken = read;
                                        let mut keep = whole && bare.is_some();
                                        if !whole && bare.is_some() {
                                            // Panes have moved since the blur was kept. Once they
                                            // stand again, the blur for all of them is kept anew.
                                            let all = under_glass(&f.quads[s as usize..until as usize], &[[0, 0, size.0, size.1]], &self.reach(scale), size);
                                            if all == self.bare_wanted && within(&taken, &all) {
                                                (taken, keep) = (all, true);
                                            } else {
                                                self.bare_wanted = all;
                                            }
                                        }
                                        self.photograph(&mut e, &taken, s > 0, scale);
                                        glass = &self.t.bind_glass[stop];
                                        if let Some(bare) = bare.filter(|_| keep) {
                                            let from = &self.t.chain[bare.stop].tex;
                                            e.copy_texture_to_texture(from.as_image_copy(), bare.blur.tex.as_image_copy(), from.size());
                                            e.copy_texture_to_texture(self.t.mid.tex.as_image_copy(), bare.mid.tex.as_image_copy(), self.t.mid.tex.size());
                                            self.bare_read = taken;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        self.whole = false;
        if let Some(out) = &out {
            if self.copies {
                e.copy_texture_to_texture(self.t.scene.tex.as_image_copy(), out.texture.as_image_copy(), self.t.scene.tex.size());
            } else {
                let screen = out.texture.create_view(&Default::default());
                self.full(&mut e, &self.copy, &self.t.bind_scene, &screen);
            }
        }
        self.queue.submit([e.finish()]);
        if let Some(out) = out {
            self.queue.present(out);
        }
        true
    }

    /// Make room for the kept blur of the background, if there is none yet.
    fn make_bare(&mut self, stop: usize) {
        if self.t.bare.as_ref().is_some_and(|b| b.stop == stop) {
            return;
        }
        self.bare_read.clear();
        let usage = wgpu::TextureUsages::COPY_DST;
        let like = |t: &Tex| make(&self.device, t.w, t.h, FORMAT, usage);
        let (blur, mid) = (like(&self.t.chain[stop]), like(&self.t.mid));
        let bind = glass_bind(&self.device, &self.tex_layout, &self.samp, [&self.atlas, &self.image], [&self.t.snap, &blur, &mid]);
        self.t.bare = Some(Bare { blur, mid, bind, stop });
    }

    /// The same on the processor.
    fn draw_by_processor(&mut self, f: &Frame, time: f64, light: f32, mouse: [f32; 2], scale: f32) -> bool {
        let scene = Scene {
            skin: self.skin,
            eco: self.eco,
            kind: match self.shown() {
                Back::Silk => 0,
                Back::Flat => 1,
                Back::Gradient => 2,
                Back::Photo => 3,
            },
            frozen: self.frozen,
            dim: self.dim,
            blur: self.blur,
            tones: self.tones,
            light,
            scale,
        };
        let (w, h) = (self.config.width, self.config.height);
        let Some(e) = &mut self.easel else { return true };
        if !e.paint.is_for(w as usize, h as usize, scale) {
            let old = std::mem::replace(&mut e.paint, Paint::new(1, 1, 1.0));
            e.paint = old.resized(w as usize, h as usize, scale);
            e.px = vec![0; (w * h) as usize];
        }
        let drawn = e.paint.draw(f, &e.letters, &scene, mouse, time, &mut e.px);
        if drawn || self.whole {
            #[cfg(test)]
            if !self.present {
                // Looked at by a test, not by a person.
                self.queue.write_texture(
                    self.t.scene.tex.as_image_copy(),
                    bytemuck::cast_slice(&e.px),
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None },
                    self.t.scene.tex.size(),
                );
                self.queue.submit([]);
            }
            #[cfg(test)]
            let shown = self.present;
            #[cfg(not(test))]
            let shown = true;
            if shown {
                e.show(w, h);
            }
        }
        self.whole = false;
        if differs(&self.prev, &f.quads) {
            self.prev.clone_from(&f.quads);
        }
        (self.prev_mouse, self.prev_scale, self.back_light) = (mouse, scale, light);
        self.back_drawn = time.max(0.0);
        true
    }

    /// How far from a pixel its glass looks at the picture below.
    fn reach(&self, scale: f32) -> Reach {
        Reach {
            edge: self.skin.edge * scale,
            furthest: if self.level == 0 { 0.0 } else { self.furthest },
            classic: self.skin.classic,
        }
    }

    /// Send every frame to the window, as the program does.
    #[cfg(test)]
    pub fn send_to_window(&mut self) {
        self.present = true;
    }

    /// Bytes of graphics memory in use.
    #[cfg(test)]
    pub fn memory(&self) -> u64 {
        self.device.generate_allocator_report().map_or(0, |r| r.total_allocated_bytes)
    }

    /// The letters as they lie on the card, for a test that draws them itself.
    #[cfg(test)]
    pub fn letters(&self) -> Vec<u8> {
        let size = u64::from(ATLAS * ATLAS);
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut e = self.device.create_command_encoder(&Default::default());
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(ATLAS), rows_per_image: None };
        e.copy_texture_to_buffer(self.atlas.tex.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buf, layout }, self.atlas.tex.size());
        self.queue.submit([e.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        self.wait();
        buf.slice(..).get_mapped_range().unwrap().to_vec()
    }

    /// Wait until the card has drawn everything sent to it.
    #[cfg(test)]
    pub fn wait(&self) {
        self.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    }

    #[cfg(test)]
    pub fn bgra(&self) -> Vec<u8> {
        let t = &self.t.scene;
        let stride = (t.w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (stride * t.h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            t.tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0, bytes_per_row: Some(stride), rows_per_image: Some(t.h),
                },
            },
            t.tex.size(),
        );
        self.queue.submit([encoder.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |result| result.unwrap());
        self.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let view = buf.slice(..).get_mapped_range().unwrap();
        let mut rows = Vec::with_capacity((t.w * t.h * 4) as usize);
        for row in view.chunks(stride as usize) {
            rows.extend_from_slice(&row[..(t.w * 4) as usize]);
        }
        rows
    }

    /// Draw quads `r` into the parts `areas` of the scene. The parts must not overlap: see-through
    /// shapes would be laid twice.
    fn shapes(
        &self,
        e: &mut wgpu::CommandEncoder,
        r: std::ops::Range<u32>,
        load: wgpu::LoadOp<wgpu::Color>,
        glass: &wgpu::BindGroup,
        areas: &[Area],
    ) {
        if matches!(load, wgpu::LoadOp::Load) && (r.is_empty() || areas.is_empty()) {
            return;
        }
        let mut p = pass(e, &self.t.scene.view, load);
        p.set_pipeline(&self.quads);
        p.set_bind_group(0, &self.bind_globals, &[]);
        p.set_bind_group(1, glass, &[]);
        p.set_vertex_buffer(0, self.buffer.slice(..));
        for a in areas {
            p.set_scissor_rect(a[0], a[1], a[2] - a[0], a[3] - a[1]);
            p.draw(0..4, r.clone());
        }
    }

    /// What is behind all the panes: the background enlarged, or the person's picture.
    fn below(&self, e: &mut wgpu::CommandEncoder, to: &wgpu::TextureView, areas: &[Area]) {
        let (pipe, from) = match (self.shown(), &self.photo) {
            (Back::Photo, Some(p)) => (&self.photo_pipe, &p.bind),
            _ => (&self.silk, self.t.soft.as_ref().map_or(&self.t.bind_back, |s| &s.1)),
        };
        self.parts(e, pipe, from, to, (self.t.scene.w, self.t.scene.h), areas, 0, 1.0);
    }

    /// Keep a sharp and a blurred copy of what is drawn so far, where `read` of it will be looked
    /// at. `shapes`: something lies on the background already.
    fn photograph(&self, e: &mut wgpu::CommandEncoder, read: &[Area], shapes: bool, scale: f32) {
        let t = &self.t;
        let full = (t.scene.w, t.scene.h);
        let asked = self.halvings(scale);
        // Clear glass needs no blurred copy.
        let n = asked.ceil() as usize;
        let sharp: Vec<Area> = read.iter().map(|&a| grow(a, if n == 0 { 0 } else { around_sharp(n) }, full)).collect();
        if shapes {
            for &[x0, y0, x1, y1] in &sharp {
                let origin = wgpu::Origin3d { x: x0, y: y0, z: 0 };
                let from = wgpu::TexelCopyTextureInfo { origin, ..t.scene.tex.as_image_copy() };
                let to = wgpu::TexelCopyTextureInfo { origin, ..t.snap.tex.as_image_copy() };
                e.copy_texture_to_texture(from, to, wgpu::Extent3d { width: x1 - x0, height: y1 - y0, depth_or_array_layers: 1 });
            }
        } else {
            self.below(e, &t.snap.view, &sharp);
        }
        for i in 0..n {
            let to = &t.chain[i];
            let from = if i == 0 { &t.bind_snap } else { &t.bind_chain[i - 1] };
            self.parts(e, &self.down, from, &to.view, (to.w, to.h), read, around_down(i, n), 1.0);
        }
        // The way back begins twice: early, for the glass between clear and frosted, and from the
        // last halving. Glass that does not bend has nothing between.
        let (mid, stop) = self.stops(asked);
        if self.level > 0 && n > 0 {
            let to = (t.mid.w, t.mid.h);
            if n > mid + 1 {
                self.parts(e, &self.up, &t.bind_chain[mid + 1], &t.mid.view, to, read, around_up(mid), 1.0);
            } else {
                self.parts(e, &self.copy, &t.bind_chain[n - 1], &t.mid.view, to, read, around_up(mid), 1.0);
            }
        }
        for i in (stop + 1..n).rev() {
            let to = &t.chain[i - 1];
            let share = f64::from(asked - i as f32).min(1.0);
            self.parts(e, &self.up, &t.bind_chain[i], &to.view, (to.w, to.h), read, around_up(i - 1), share);
        }
    }

    /// A full-screen pass over only the parts `areas` of the window, grown by `around`, of a target
    /// that is `size` large. The rest of the target keeps what it had.
    #[allow(clippy::too_many_arguments)]
    fn parts(
        &self,
        e: &mut wgpu::CommandEncoder,
        p: &wgpu::RenderPipeline,
        src: &wgpu::BindGroup,
        to: &wgpu::TextureView,
        size: (u32, u32),
        areas: &[Area],
        around: u32,
        share: f64,
    ) {
        let window = (self.t.scene.w, self.t.scene.h);
        let areas: Vec<Area> = areas.iter().map(|&a| scaled(grow(a, around, window), window, size)).collect();
        if share == 1.0 && areas == [[0, 0, size.0, size.1]] {
            return self.full(e, p, src, to);
        }
        if areas.is_empty() {
            return;
        }
        let mut r = pass(e, to, wgpu::LoadOp::Load);
        r.set_pipeline(p);
        r.set_bind_group(0, &self.bind_globals, &[]);
        r.set_bind_group(1, src, &[]);
        r.set_blend_constant(wgpu::Color { r: share, g: share, b: share, a: share });
        for a in areas {
            r.set_scissor_rect(a[0], a[1], a[2] - a[0], a[3] - a[1]);
            r.draw(0..3, 0..1);
        }
    }

    fn full(
        &self,
        e: &mut wgpu::CommandEncoder,
        p: &wgpu::RenderPipeline,
        src: &wgpu::BindGroup,
        to: &wgpu::TextureView,
    ) {
        let mut r = pass(e, to, wgpu::LoadOp::DontCare(unsafe { wgpu::LoadOpDontCare::enabled() }));
        r.set_pipeline(p);
        r.set_bind_group(0, &self.bind_globals, &[]);
        r.set_bind_group(1, src, &[]);
        r.set_blend_constant(wgpu::Color::WHITE);
        r.draw(0..3, 0..1);
    }
}

/// Each of `areas` is covered by the parts `kept`, which do not overlap.
fn within(areas: &[Area], kept: &[Area]) -> bool {
    areas.iter().all(|&a| {
        let inside = kept.iter().map(|k| {
            let both = [a[0].max(k[0]), a[1].max(k[1]), a[2].min(k[2]), a[3].min(k[3])];
            if both[0] < both[2] && both[1] < both[3] { surface_of(both) } else { 0 }
        });
        inside.sum::<u64>() == surface_of(a)
    })
}

/// The textures a shader reads: the two of its own, the letters, the ready picture and the middle blur.
fn glass_bind(d: &wgpu::Device, l: &wgpu::BindGroupLayout, s: &wgpu::Sampler, fixed: [&Tex; 2], of: [&Tex; 3]) -> wgpu::BindGroup {
    let [a, b, m] = of;
    fn view(binding: u32, t: &Tex) -> wgpu::BindGroupEntry<'_> {
        wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(&t.view) }
    }
    d.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: l,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Sampler(s) },
            view(1, a),
            view(2, b),
            view(3, fixed[0]),
            view(4, fixed[1]),
            view(5, m),
        ],
    })
}

impl Targets {
    /// Any texture that is not being drawn to; the background shader does not read it.
    fn bind_scene_free(&self) -> wgpu::BindGroup {
        self.bind_scene.clone()
    }
}

fn pass<'a>(
    e: &'a mut wgpu::CommandEncoder,
    to: &'a wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'a> {
    e.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: to,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
        })],
        ..Default::default()
    })
}

fn pipeline(device: &wgpu::Device, layout: &wgpu::PipelineLayout, shader: &wgpu::ShaderModule, fs: &str) -> wgpu::RenderPipeline {
    let attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4];
    let quad_buffers = [Some(wgpu::VertexBufferLayout {
        array_stride: size_of::<Quad>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &attrs,
    })];
    let shapes = fs == "fs_quad";
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(fs),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some(if shapes { "vs_quad" } else { "vs_full" }),
                compilation_options: Default::default(),
                buffers: if shapes { &quad_buffers } else { &[] },
            },
            primitive: wgpu::PrimitiveState {
                topology: if shapes {
                    wgpu::PrimitiveTopology::TriangleStrip
                } else {
                    wgpu::PrimitiveTopology::TriangleList
                },
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(fs),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: if matches!(fs, "fs_background" | "fs_soften") { FINE } else { FORMAT },
                    blend: match fs {
                        "fs_quad" => Some(wgpu::BlendState::ALPHA_BLENDING),
                        // The last halving of the blur comes in by as much as is asked for.
                        "fs_up" => Some(wgpu::BlendState { color: SHARE, alpha: SHARE }),
                        _ => None,
                    },
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
}

fn quad_buffer(d: &wgpu::Device, n: usize) -> wgpu::Buffer {
    d.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (n * size_of::<Quad>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn texture(d: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat) -> Tex {
    let copied = if cfg!(test) { wgpu::TextureUsages::COPY_SRC } else { wgpu::TextureUsages::empty() };
    let usage = if format == FORMAT || format == FINE { wgpu::TextureUsages::RENDER_ATTACHMENT } else { wgpu::TextureUsages::COPY_DST | copied };
    make(d, w, h, format, usage)
}
fn picture(d: &wgpu::Device, w: u32, h: u32) -> Tex {
    make(d, w, h, FORMAT, wgpu::TextureUsages::COPY_DST)
}
fn make(d: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> Tex {
    let tex = d.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = tex.create_view(&Default::default());
    Tex { tex, view, w: w.max(1), h: h.max(1) }
}

fn targets(
    d: &wgpu::Device,
    l: &wgpu::BindGroupLayout,
    s: &wgpu::Sampler,
    fixed: [&Tex; 2],
    w: u32,
    h: u32,
    eco: bool,
    plain: bool,
    softened: bool,
    coarse: bool,
    fine: bool,
) -> Targets {
    let bind3 = |a: &Tex, b: &Tex, m: &Tex| glass_bind(d, l, s, fixed, [a, b, m]);
    let bind = |a: &Tex, b: &Tex| bind3(a, b, b);
    // In Economy Mode only the scene is drawn; the bind-group slots need valid views, not images.
    // Without glass there is a background, but nothing looks through anything.
    let part = if coarse { 4 } else { 2 };
    let (sw, sh) = if eco { (1, 1) } else { (w.div_ceil(part), h.div_ceil(part)) };
    let (bw, bh) = if plain { (1, 1) } else { (w, h) };
    let back = texture(d, sw, sh, FINE);
    let soft = softened.then(|| {
        let to = texture(d, sw, sh, FINE);
        let shown = bind(&to, &to);
        (to, shown)
    });
    let scene = make(d, w, h, FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST);
    let snap = make(d, bw, bh, FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST);
    let mut chain: Vec<Tex> = vec![];
    for i in 1..=HALVES.min((bw.min(bh).max(2).ilog2() as usize).max(1)) {
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        chain.push(make(d, bw >> i, bh >> i, FORMAT, usage));
    }
    // On a fine screen half the pixels are more than the eye or the glass needs.
    let middle = usize::from(fine).min(chain.len() - 1);
    let mid = make(d, chain[middle].w, chain[middle].h, FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
    // The quarter-size background saves more memory than this takes.
    let kept = (coarse && !plain).then(|| {
        let blur = make(d, chain[0].w, chain[0].h, FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let bind = bind3(&snap, &blur, &mid);
        (blur, bind)
    });
    debug_assert!(chain.iter().all(|t| t.w > 0 && t.h > 0));
    Targets {
        bind_back: bind(&back, &back),
        bind_scene: bind(&scene, &scene),
        bind_snap: bind(&snap, &snap),
        bind_chain: chain.iter().map(|t| bind(t, t)).collect(),
        bind_glass: chain.iter().map(|c| bind3(&snap, c, &mid)).collect(),
        kept,
        middle,
        mid,
        bare: None,
        soft,
        back,
        scene,
        snap,
        chain,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames that draw only what changed, against the same frames drawn whole: not one pixel may
    /// differ. `cargo test -p axelkeys -- --ignored redrawn_parts`
    #[test]
    #[ignore = "needs DirectX 12"]
    fn redrawn_parts_match_a_whole_picture() {
        use crate::ui::{Events, L, Ui, id, rect};
        use windows::Win32::UI::WindowsAndMessaging::*;
        let (w, h) = (640, 480);
        let hwnd = unsafe {
            CreateWindowExW(WINDOW_EX_STYLE(0), windows::core::w!("STATIC"), None, WS_POPUP, 0, 0, w, h, None, None, None, None).unwrap()
        };
        let inst = unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap() };
        let gfx = Gfx::new(hwnd.0 as isize, inst.0 as isize, w as u32, h as u32, false).unwrap();
        let mut ui = Ui::new(gfx, 1.0, 0.0, false);
        let mut wrong = 0;
        let usual = Skin::default();
        let bent = Skin { bend: 2.0, edge: 60.0, near: 3.0, near_far: 2.5, frost: 1.0, ..usual };
        let clear = Skin { frost: 0.0, curve: 2.0, ..usual };
        let faint = Skin { frost: 0.3, back_blur: 0.5, quality: Quality::Medium, ..usual };
        let looks = [
            (Back::Silk, false, false, usual), (Back::Gradient, false, false, bent), (Back::Silk, true, false, usual), (Back::Silk, false, true, usual),
            (Back::Gradient, false, false, clear), (Back::Silk, false, false, faint), (Back::Silk, false, false, Skin::old()), (Back::Silk, false, false, Skin { glass: false, ..usual }),
        ];
        for (kind, frozen, coarse, skin) in looks {
            ui.skin = skin;
            ui.g.set_skin(&skin);
            ui.g.set_back(kind, frozen, 0.0, 0.5);
            ui.g.set_coarse(coarse);
            let mut on = false;
            for k in 0..90u32 {
                // A pointer that wanders and stands, a switch, a sheet that comes and goes.
                let at = (k / 3) as f32;
                let mouse = [(at * 37.0) % 640.0, (at * 53.0) % 480.0];
                ui.begin(w as f32, h as f32, Events { mouse, ..Default::default() }, 0.004);
                ui.pane(rect(20.0, 20.0, 600.0, 440.0), 30.0);
                ui.pane(rect(60.0, 200.0, 300.0, 200.0), 22.0);
                ui.text(L::Ink, "Подсказки и исправления", 80.0, 80.0, 20.0, 600.0, 1.0);
                ui.text(L::Ink, &format!("кадр {}", k / 7), 80.0, 250.0, 14.0, 450.0, 0.8);
                if k % 11 == 0 {
                    on = !on;
                }
                ui.toggle(id("t"), 500.0, 90.0, &mut on);
                let x = ui.spring(id("x"), if on { 400.0 } else { 100.0 }, 300.0);
                ui.fill(L::Ink, rect(x, 130.0, 60.0, 24.0), 12.0, ui.ink(0.4));
                if (20..50).contains(&k) {
                    ui.drop(L::Lens, rect(x - 20.0, 120.0, 120.0, 40.0), 1.0);
                }
                if (60..70).contains(&k) {
                    ui.lifted = true;
                    ui.pane(rect(150.0, 100.0, 340.0, 260.0), 26.0);
                    ui.text(L::Ink, "Что нового?", 180.0, 150.0, 18.0, 600.0, 1.0);
                    ui.lifted = false;
                }
                assert!(ui.end());
                let parts = ui.g.bgra();
                // The same frame once more, this time all of it.
                ui.g.whole = true;
                let frame = std::mem::take(&mut ui.last);
                let time = ui.silk;
                ui.g.draw(&frame, time, 0.0, [mouse[0], mouse[1]], 1.0, true);
                ui.last = frame;
                let whole = ui.g.bgra();
                let off = parts.chunks(4).zip(whole.chunks(4)).filter(|(a, b)| a != b).count();
                if off > 0 {
                    println!("{coarse} frozen {frozen} {skin:?} frame {k}: {off} pixels");
                    wrong += 1;
                }
            }
        }
        drop(ui);
        unsafe { DestroyWindow(hwnd).unwrap() };
        assert_eq!(wrong, 0);
    }

    /// The way of the program: the graphics card is made ready on another thread while this one
    /// answers its window, and every frame is sent to the window. The window is never shown.
    #[test]
    #[ignore = "needs DirectX 12"]
    fn a_window_made_ready_beside_it_is_drawn_to() {
        use crate::ui::{Events, L, Ui, rect};
        use windows::Win32::UI::WindowsAndMessaging::*;
        let hwnd = unsafe {
            CreateWindowExW(WINDOW_EX_STYLE(0), windows::core::w!("STATIC"), None, WS_POPUP, 0, 0, 640, 480, None, None, None, None).unwrap()
        };
        let inst = unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap() };
        let (window, module) = (hwnd.0 as isize, inst.0 as isize);
        let made = std::thread::spawn(move || Gfx::new(window, module, 640, 480, false));
        let asked = std::time::Instant::now();
        while !made.is_finished() {
            assert!(asked.elapsed().as_secs() < 20, "the graphics card was never ready");
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mut gfx = made.join().unwrap().unwrap();
        gfx.present = true;
        let mut ui = Ui::new(gfx, 1.0, 0.0, false);
        for coarse in [false, true, false] {
            ui.g.set_coarse(coarse);
            for k in 0..40 {
                ui.begin(640.0, 480.0, Events::default(), 0.01);
                ui.pane(rect(20.0, 20.0, 600.0, 440.0), 30.0);
                ui.text(L::Ink, &format!("кадр {}", k / 5), 80.0, 80.0, 20.0, 600.0, 1.0);
                ui.drop(L::Lens, rect(100.0 + k as f32, 120.0, 120.0, 40.0), 1.0);
                assert!(ui.end());
                for _ in 0..3 {
                    assert!(ui.again(0.01));
                }
            }
        }
        ui.g.wait();
        drop(ui);
        unsafe { DestroyWindow(hwnd).unwrap() };
    }
}
