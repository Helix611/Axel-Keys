//! Draws the settings window on the graphics card. Exists only while the window is open.
use crate::backdrop::{self, Picture};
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
    pub color2: [f32; 4],
    /// radius, border, softness, kind (0 shape, 1 letter, 2 glass, 3 picture)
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
    /// part of the picture that is seen: across, down
    fit: [f32; 4],
    /// own colours, see `backdrop::tones`
    tones: [[f32; 4]; 4],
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
    bind_glass: wgpu::BindGroup,
    /// On a slow computer: the blurred background, kept until the background is drawn anew, and
    /// the glass that reads it.
    kept: Option<(Tex, wgpu::BindGroup)>,
}

/// Part of the picture in pixels: left, top, right, bottom.
type Area = [u32; 4];

/// A blurred copy needs this much picture around the part that is read, in pixels of the window:
/// for the sharp copy, the steps down the chain and the steps back up (the last one first).
const AROUND_SHARP: u32 = 92;
const AROUND_DOWN: [u32; 4] = [88, 84, 76, 60];
const AROUND_UP: [u32; 3] = [4, 12, 28];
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
    kind: Back,
    /// The silk stands: medium graphics.
    frozen: bool,
    dim: f32,
    blur: f32,
    photo: Option<Photo>,
    photo_pipe: wgpu::RenderPipeline,
    /// Own colours of the background.
    tones: Option<[[f32; 4]; 4]>,
    /// The quads that are in `buffer` and on the scene, and where its first glass over shapes is.
    prev: Vec<Quad>,
    prev_base: usize,
    prev_mouse: [f32; 2],
    prev_scale: f32,
    /// The scene must be painted anew from the background up.
    whole: bool,
    /// The finished picture can be copied to the window without a pass of its own.
    copies: bool,
    /// The processor draws: there is no fit graphics card.
    software: bool,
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
        surface.configure(&device, &config);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(include_str!("glass.wgsl").into()),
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
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&glob_layout), Some(&tex_layout)],
            immediate_size: 0,
        });
        let attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4];
        let quad_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<Quad>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &attrs,
        })];
        let pipe = |vs: &str, fs: &str, shapes: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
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
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: if fs == "fs_background" { FINE } else { FORMAT },
                        blend: shapes.then_some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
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
        let t = targets(&device, &tex_layout, &samp, [&atlas, &image], config.width, config.height, eco, false);
        // The graphics compiler is most of the wait for the window: the two large pipelines are
        // each made on a thread of their own, the small ones on a third.
        let (background, quads, rest) = std::thread::scope(|scope| {
            let pipe = &pipe;
            let background = scope.spawn(move || pipe("vs_full", "fs_background", false));
            let rest = scope.spawn(move || {
                ["fs_silk", "fs_copy", "fs_down", "fs_up", "fs_photo"].map(|fs| pipe("vs_full", fs, false))
            });
            let quads = pipe("vs_quad", "fs_quad", true);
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
            whole: true,
            copies,
            software,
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
        self.surface.configure(&self.device, &self.config);
        self.rebuild_targets();
    }

    pub fn set_eco(&mut self, eco: bool) {
        if self.eco != eco {
            self.eco = eco;
            if eco {
                // The effect preview is hidden; release its previous full-size image.
                self.image = picture(&self.device, 4, 4);
            }
            self.rebuild_targets();
        }
    }

    fn rebuild_targets(&mut self) {
        let (w, h) = (self.config.width, self.config.height);
        self.t = targets(&self.device, &self.tex_layout, &self.samp, [&self.atlas, &self.image], w, h, self.eco, self.coarse);
        self.back_drawn = -1.0;
        self.whole = true;
    }

    /// The processor draws here.
    pub fn software(&self) -> bool {
        self.software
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
        !self.eco && !self.frozen && self.shown() == Back::Silk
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
        let Some(picture) = picture else { return };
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
        entries.extend((1..=4).map(|binding| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(&view) }));
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.tex_layout, entries: &entries });
        self.photo = Some(Photo { bind, size, generation });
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
        if px.len() != (w * h) as usize || w == 0 || h == 0 || w.max(h) > 2048 {
            return [0.0; 2];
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
        let age = (time - self.back_drawn).abs();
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
        // A slow computer does not even send the window the picture it already shows.
        if self.coarse && !self.whole && !fresh && mouse == self.prev_mouse && light == self.back_light
            && !(self.moves() && self.due(time))
        {
            return true;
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
            fit: [fit[0], fit[1], 0.0, 0.0],
            tones: self.tones.unwrap_or_default(),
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
        // Nothing at all has changed: the scene is the picture already.
        // A list that is only shorter differs too: what was closed must not stay on the screen.
        let same = !whole && mouse == self.prev_mouse
            && (!fresh || self.prev.len() == f.quads.len() && changed(&self.prev, &f.quads).is_none() && !f.quads.iter().any(|q| q.a[3] == 3.0));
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
            self.shapes(&mut e, 0..total, wgpu::LoadOp::Clear(clear), &self.t.bind_glass, &damaged);
        } else {
            if repaint {
                self.back_drawn = time.max(0.0);
                self.full(&mut e, &self.background, &self.t.bind_scene_free(), &self.t.back.view);
            }
            self.below(&mut e, &self.t.scene.view, &damaged);
            // Medium graphics blurs what is behind the glass once a frame: panes on panes then
            // show the background, and the frame costs a fraction.
            let mut at = 0;
            let mut taken = false;
            let mut snaps = f.snaps.iter().copied().chain([total]).peekable();
            let mut glass = &self.t.bind_glass;
            while let Some(s) = snaps.next() {
                self.shapes(&mut e, at..s, wgpu::LoadOp::Load, glass, &damaged);
                at = s;
                if s < total && !(self.frozen && taken) {
                    let until = if self.frozen { total } else { snaps.peek().copied().unwrap_or(total) };
                    let read = under_glass(&f.quads[s as usize..until as usize], &damaged, scale, size);
                    if !read.is_empty() {
                        match &self.t.kept {
                            // The background alone lies beneath: its blur is made once and kept.
                            Some((blur, bind)) if s == 0 => {
                                if whole {
                                    let all = [[0, 0, size.0, size.1]];
                                    self.photograph(&mut e, &all, false);
                                    e.copy_texture_to_texture(self.t.chain[0].tex.as_image_copy(), blur.tex.as_image_copy(), blur.tex.size());
                                } else {
                                    self.below(&mut e, &self.t.snap.view, &read);
                                }
                                glass = bind;
                            }
                            _ => {
                                self.photograph(&mut e, &read, s > 0);
                                glass = &self.t.bind_glass;
                            }
                        }
                        taken = true;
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
            _ => (&self.silk, &self.t.bind_back),
        };
        self.parts(e, pipe, from, to, (self.t.scene.w, self.t.scene.h), areas, 0);
    }

    /// Keep a sharp and a blurred copy of what is drawn so far, where `read` of it will be looked
    /// at. `shapes`: something lies on the background already.
    fn photograph(&self, e: &mut wgpu::CommandEncoder, read: &[Area], shapes: bool) {
        let t = &self.t;
        let full = (t.scene.w, t.scene.h);
        let sharp: Vec<Area> = read.iter().map(|&a| grow(a, AROUND_SHARP, full)).collect();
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
        self.parts(e, &self.down, &t.bind_snap, &t.chain[0].view, (t.chain[0].w, t.chain[0].h), read, AROUND_DOWN[0]);
        for i in 1..t.chain.len() {
            let to = &t.chain[i];
            self.parts(e, &self.down, &t.bind_chain[i - 1], &to.view, (to.w, to.h), read, AROUND_DOWN[i]);
        }
        for i in (1..t.chain.len()).rev() {
            let to = &t.chain[i - 1];
            self.parts(e, &self.up, &t.bind_chain[i], &to.view, (to.w, to.h), read, AROUND_UP[i - 1]);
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
    ) {
        let window = (self.t.scene.w, self.t.scene.h);
        let areas: Vec<Area> = areas.iter().map(|&a| scaled(grow(a, around, window), window, size)).collect();
        if areas == [[0, 0, size.0, size.1]] {
            return self.full(e, p, src, to);
        }
        if areas.is_empty() {
            return;
        }
        let mut r = pass(e, to, wgpu::LoadOp::Load);
        r.set_pipeline(p);
        r.set_bind_group(0, &self.bind_globals, &[]);
        r.set_bind_group(1, src, &[]);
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
        r.draw(0..3, 0..1);
    }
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

/// The first and one past the last quad that differs from what the card has.
fn changed(old: &[Quad], new: &[Quad]) -> Option<(usize, usize)> {
    let same = |a: &Quad, b: &Quad| bytemuck::bytes_of(a) == bytemuck::bytes_of(b);
    let from = old.iter().zip(new).take_while(|(a, b)| same(a, b)).count();
    let to = if old.len() == new.len() {
        new.len() - old.iter().zip(new).rev().take_while(|(a, b)| same(a, b)).count()
    } else {
        new.len()
    };
    (from < to).then_some((from, to))
}

/// The pixels a quad may paint.
fn bounds(q: &Quad, size: (u32, u32)) -> Option<Area> {
    // As far as the vertex shader spreads it.
    let grow = if q.a[3] == 1.0 { 0.0 } else { q.a[2] + 1.5 };
    let x0 = (q.rect[0] - grow).max(q.clip[0]).floor().max(0.0) as u32;
    let y0 = (q.rect[1] - grow).max(q.clip[1]).floor().max(0.0) as u32;
    let x1 = ((q.rect[0] + q.rect[2] + grow).min(q.clip[2]).ceil().max(0.0) as u32).min(size.0);
    let y1 = ((q.rect[1] + q.rect[3] + grow).min(q.clip[3]).ceil().max(0.0) as u32).min(size.1);
    (x0 < x1 && y0 < y1).then_some([x0, y0, x1, y1])
}

fn grow(a: Area, by: u32, size: (u32, u32)) -> Area {
    [a[0].saturating_sub(by), a[1].saturating_sub(by), (a[2] + by).min(size.0), (a[3] + by).min(size.1)]
}

/// The same part of a picture of another size, rounded outwards.
fn scaled(a: Area, from: (u32, u32), to: (u32, u32)) -> Area {
    let down = |v: u32, from: u32, to: u32| (u64::from(v) * u64::from(to) / u64::from(from)) as u32;
    let up = |v: u32, from: u32, to: u32| (u64::from(v) * u64::from(to)).div_ceil(u64::from(from)) as u32;
    [down(a[0], from.0, to.0), down(a[1], from.1, to.1), up(a[2], from.0, to.0).min(to.0), up(a[3], from.1, to.1).min(to.1)]
}

fn surface_of(a: Area) -> u64 {
    u64::from(a[2] - a[0]) * u64::from(a[3] - a[1])
}

/// Join overlapping parts until none touches another's pixels, and no more than `most` are left.
fn apart(areas: &mut Vec<Area>, most: usize) {
    let join = |a: Area, b: Area| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])];
    let overlap = |a: Area, b: Area| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];
    areas.sort_unstable_by_key(|&a| std::cmp::Reverse(surface_of(a)));
    let mut out: Vec<Area> = vec![];
    for &a in areas.iter() {
        let mut a = a;
        while let Some(i) = out.iter().position(|&b| overlap(a, b)) {
            a = join(a, out.swap_remove(i));
        }
        out.push(a);
    }
    while out.len() > most {
        // The two that lose the least by being one.
        let mut best = (u64::MAX, 0, 1);
        for i in 0..out.len() {
            for j in i + 1..out.len() {
                let lost = surface_of(join(out[i], out[j])).saturating_sub(surface_of(out[i]) + surface_of(out[j]));
                if lost < best.0 {
                    best = (lost, i, j);
                }
            }
        }
        let b = out.swap_remove(best.2);
        let mut a = join(out.swap_remove(best.1), b);
        while let Some(i) = out.iter().position(|&b| overlap(a, b)) {
            a = join(a, out.swap_remove(i));
        }
        out.push(a);
    }
    *areas = out;
}

/// Where the scene of the last frame is no longer right. `base`: from this quad on there is glass
/// that reads shapes beneath it, so all of those are drawn again. `mouse`: the pointer has moved,
/// at this scale; it lights the rims of glass near it.
fn damage(old: &[Quad], new: &[Quad], old_base: usize, base: usize, mouse: Option<f32>, size: (u32, u32)) -> Vec<Area> {
    let (old_base, base) = (old_base.min(old.len()), base.min(new.len()));
    let mut areas = vec![];
    let key = |q: &Quad| -> [u32; 24] { bytemuck::cast(*q) };
    // Shapes of the base that are in one frame and not in the other.
    let mut count: FxHashMap<[u32; 24], i32> = FxHashMap::default();
    let same = old[..old_base].iter().zip(&new[..base]).take_while(|(a, b)| key(a) == key(b)).count();
    for q in &old[same..old_base] {
        *count.entry(key(q)).or_default() += 1;
    }
    for q in &new[same..base] {
        *count.entry(key(q)).or_default() -= 1;
    }
    for (q, n) in count {
        if n != 0 {
            areas.extend(bounds(&bytemuck::cast(q), size));
        }
    }
    // A ready picture changes under the same quad.
    areas.extend(new[..base].iter().filter(|q| q.a[3] == 3.0).filter_map(|q| bounds(q, size)));
    areas.extend(old[old_base..].iter().chain(&new[base..]).filter_map(|q| bounds(q, size)));
    if let Some(scale) = mouse {
        for q in new[..base].iter().filter(|q| q.a[3] == 2.0 && q.b[3] > 0.0) {
            let Some(a) = bounds(&Quad { a: [q.a[0], q.a[1], 0.0, q.a[3]], ..*q }, size) else { continue };
            // Four strips along the edge, round corners included.
            let w = (q.a[0].max(3.0 * scale) + 3.0) as u32;
            if a[2] - a[0] <= 2 * w || a[3] - a[1] <= 2 * w {
                areas.push(a);
                continue;
            }
            areas.push([a[0], a[1], a[2], a[1] + w]);
            areas.push([a[0], a[3] - w, a[2], a[3]]);
            areas.push([a[0], a[1] + w, a[0] + w, a[3] - w]);
            areas.push([a[2] - w, a[1] + w, a[2], a[3] - w]);
        }
    }
    apart(&mut areas, 24);
    areas
}

/// The parts of the pictures below that glass in `quads` reads while it is drawn into `areas`.
fn under_glass(quads: &[Quad], areas: &[Area], scale: f32, size: (u32, u32)) -> Vec<Area> {
    let mut read = vec![];
    for q in quads.iter().filter(|q| q.a[3] == 2.0) {
        let Some(glass) = bounds(&Quad { a: [q.a[0], q.a[1], 0.0, q.a[3]], ..*q }, size) else { continue };
        // Near the rim the picture is bent: read from that far away.
        let bend = (1.1 * q.b[0].abs() * scale).ceil() as u32 + 2;
        for a in areas {
            let both = [glass[0].max(a[0]), glass[1].max(a[1]), glass[2].min(a[2]), glass[3].min(a[3])];
            if both[0] < both[2] && both[1] < both[3] {
                read.push(grow(both, bend, size));
            }
        }
    }
    apart(&mut read, 8);
    read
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
    let usage = if format == FORMAT || format == FINE { wgpu::TextureUsages::RENDER_ATTACHMENT } else { wgpu::TextureUsages::COPY_DST };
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
    coarse: bool,
) -> Targets {
    let bind = |a: &Tex, b: &Tex| {
        d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: l,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Sampler(s) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&a.view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&b.view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&fixed[0].view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&fixed[1].view) },
            ],
        })
    };
    // In Economy Mode only the scene is drawn; the bind-group slots need valid views, not images.
    let (bw, bh) = if eco { (1, 1) } else { (w, h) };
    let part = if coarse { 4 } else { 2 };
    let back = texture(d, bw.div_ceil(part), bh.div_ceil(part), FINE);
    let scene = make(d, w, h, FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
    let snap = make(d, bw, bh, FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST);
    let mut chain: Vec<Tex> = vec![];
    for i in 1..=4 {
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        chain.push(make(d, bw >> i, bh >> i, FORMAT, usage));
    }
    // The quarter-size background saves more memory than this takes.
    let kept = (coarse && !eco).then(|| {
        let blur = picture(d, chain[0].w, chain[0].h);
        let bind = bind(&snap, &blur);
        (blur, bind)
    });
    debug_assert!(chain.iter().all(|t| t.w > 0 && t.h > 0));
    Targets {
        bind_back: bind(&back, &back),
        bind_scene: bind(&scene, &scene),
        bind_snap: bind(&snap, &snap),
        bind_chain: chain.iter().map(|t| bind(t, t)).collect(),
        bind_glass: bind(&snap, &chain[0]),
        kept,
        back,
        scene,
        snap,
        chain,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(x: f32, y: f32, w: f32, h: f32, kind: f32) -> Quad {
        Quad { rect: [x, y, w, h], clip: [0.0, 0.0, 1000.0, 1000.0], a: [8.0, 0.0, 0.0, kind], b: [20.0, 0.5, 0.5, 1.0], ..Default::default() }
    }
    const SIZE: (u32, u32) = (1000, 800);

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
        for (kind, frozen, coarse) in [(Back::Silk, false, false), (Back::Gradient, false, false), (Back::Silk, true, false), (Back::Silk, false, true)] {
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
                    println!("{coarse} frozen {frozen} frame {k}: {off} pixels");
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

    fn covers(areas: &[Area], x: u32, y: u32) -> bool {
        areas.iter().any(|a| x >= a[0] && x < a[2] && y >= a[1] && y < a[3])
    }

    #[test]
    fn parts_never_overlap() {
        let mut areas: Vec<Area> = (0..60).map(|i| {
            let (x, y) = ((i * 137) % 900, (i * 71) % 700);
            [x, y, x + 20 + i % 90, y + 10 + i % 60]
        }).collect();
        let all = areas.clone();
        apart(&mut areas, 6);
        assert!(areas.len() <= 6);
        for (i, a) in areas.iter().enumerate() {
            for b in &areas[i + 1..] {
                assert!(a[0] >= b[2] || b[0] >= a[2] || a[1] >= b[3] || b[1] >= a[3], "{a:?} {b:?}");
            }
        }
        for a in all {
            assert!(covers(&areas, a[0], a[1]) && covers(&areas, a[2] - 1, a[3] - 1), "{a:?}");
        }
    }

    #[test]
    fn only_what_changed_is_drawn_again() {
        let pane = quad(10.0, 10.0, 600.0, 500.0, 2.0);
        let old = vec![pane, quad(100.0, 100.0, 50.0, 20.0, 0.0), quad(300.0, 300.0, 50.0, 20.0, 0.0)];
        assert!(damage(&old, &old, 3, 3, None, SIZE).is_empty());
        let mut new = old.clone();
        new[1].rect[0] = 130.0;
        let d = damage(&old, &new, 3, 3, None, SIZE);
        assert!(covers(&d, 101, 110) && covers(&d, 179, 110) && !covers(&d, 320, 310) && !covers(&d, 30, 30), "{d:?}");
        // The pointer lights the rim of the pane, not its middle.
        let d = damage(&old, &old, 3, 3, Some(1.0), SIZE);
        assert!(covers(&d, 11, 250) && covers(&d, 300, 509) && !covers(&d, 250, 200), "{d:?}");
        // What was closed is cleared, also when nothing else has changed.
        let d = damage(&old, &old[..2], 3, 3, None, SIZE);
        assert!(covers(&d, 301, 301), "{d:?}");
        // What lies on glass that reads it is drawn every time, moved or not.
        let d = damage(&old, &old, 1, 1, None, SIZE);
        assert!(covers(&d, 101, 101) && covers(&d, 301, 301) && !covers(&d, 30, 30), "{d:?}");
        assert_eq!(changed(&old, &old), None);
        assert_eq!(changed(&old, &new), Some((1, 2)));
        assert_eq!(changed(&old, &new[..2]), Some((1, 2)));
        assert_eq!(changed(&[], &old), Some((0, 3)));
    }

    #[test]
    fn blur_is_made_only_under_glass() {
        let lens = quad(500.0, 500.0, 100.0, 30.0, 2.0);
        let read = under_glass(&[lens, quad(0.0, 0.0, 900.0, 700.0, 0.0)], &[[0, 0, 1000, 800]], 1.0, SIZE);
        assert_eq!(read, [[474, 474, 626, 556]]);
        assert!(under_glass(&[lens], &[[0, 0, 100, 100]], 1.0, SIZE).is_empty());
        assert_eq!(scaled([3, 5, 101, 77], SIZE, (500, 400)), [1, 2, 51, 39]);
    }
}
