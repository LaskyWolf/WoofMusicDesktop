//! Liquid Glass widget: a wgpu shader that refracts what is drawn behind it.
//!
//! Put it under the content of a control in a `stack!`, above the page:
//! iced draws each stack child on its own layer, so when the glass renders,
//! everything behind it is already in the window texture. The glass copies
//! that area (the iced_wgpu patch in /vendor allows the copy) and refracts it.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use iced::widget::shader::{self, Viewport};
use iced::{Color, Element, Length, Point, Rectangle, mouse, wgpu};

use crate::theme;

/// Distance the shader may sample outside the glass (refraction + blur),
/// in logical px. Matches `bend` + colour split + `blur` in glass.wgsl.
const MARGIN: f32 = 32.0;
/// Glass whose copy of the window is at least this wide has it rounded out
/// to steps of this, physical px.
const WIDE: u32 = 512;
const STEP: u32 = 256;

/// A glass panel, menu or popover: thick glass. `id` must be unique among the
/// glass surfaces on screen.
pub fn glass<'a, Message: 'a>(id: u64, radius: f32, tint: Color) -> Element<'a, Message> {
    frosted(id, radius, tint, THICK_BLUR)
}

/// Thin glass, as iOS 26's bars and buttons: it keeps all the colour of
/// what's under it. `blur` in logical px.
pub fn clear<'a, Message: 'a>(
    id: u64,
    radius: f32,
    tint: Color,
    blur: f32,
) -> Element<'a, Message> {
    shade(Glass {
        id,
        radius,
        tint,
        blur,
        rim: 1.0,
        lens: 0.0,
        glow: Glow::NONE,
        mood: 1.0,
        thin: true,
        lights: true,
        fade: 1.0,
        solid: 0.0,
    })
}

/// A menu's or popover's glass: thick, and a press lights it. `blur` in
/// logical px.
pub fn menu<'a, Message: 'a>(id: u64, radius: f32, tint: Color, blur: f32) -> Element<'a, Message> {
    shade(Glass {
        id,
        radius,
        tint,
        blur,
        rim: 1.0,
        lens: 0.0,
        glow: Glow::NONE,
        mood: THICK,
        thin: false,
        lights: true,
        fade: 1.0,
        solid: 0.0,
    })
}

/// How much of the colour under it thick glass (menus, panels) keeps: about
/// half, so the text on it stays what stands out.
const THICK: f32 = 0.5;

/// Glass without the bright rim along its edge. `blur` in logical px.
pub fn matte<'a, Message: 'a>(
    id: u64,
    radius: f32,
    tint: Color,
    blur: f32,
) -> Element<'a, Message> {
    shade(Glass {
        id,
        radius,
        tint,
        blur,
        rim: 0.0,
        lens: 0.0,
        glow: Glow::NONE,
        mood: THICK,
        thin: false,
        lights: false,
        fade: 1.0,
        solid: 0.0,
    })
}

/// Thick glass with a stronger blur, for text over a busy page. `blur` in
/// logical px.
pub fn frosted<'a, Message: 'a>(
    id: u64,
    radius: f32,
    tint: Color,
    blur: f32,
) -> Element<'a, Message> {
    shade(Glass {
        id,
        radius,
        tint,
        blur,
        rim: 1.0,
        lens: 0.0,
        glow: Glow::NONE,
        mood: THICK,
        thin: false,
        lights: false,
        fade: 1.0,
        solid: 0.0,
    })
}

thread_local! {
    /// The press's light in the frame being built.
    static GLOW: Cell<Glow> = const { Cell::new(Glow::NONE) };
    /// Where each glass surface was drawn, and when.
    /// The glass built in the view being built.
    static BUILT: RefCell<HashSet<u64>> = RefCell::new(HashSet::new());
    /// The pressed glass, once gone, as it fades: its id, last place,
    /// corner radius, and when it went.
    static LEFT: Cell<Option<(u64, Rectangle, f32, Instant)>> = const { Cell::new(None) };
    /// Where each glass surface was drawn, its corner radius, and when.
    static DRAWN: RefCell<HashMap<u64, (Rectangle, f32, Instant)>> = RefCell::new(HashMap::new());
}

/// Lights the glass built from now on with `glow`.
pub fn set_glow(glow: Glow) {
    GLOW.set(glow);
    BUILT.with_borrow_mut(HashSet::clear);
}

/// How long a pressed menu's glass stays as it fades, once the menu's gone.
const LINGER: Duration = Duration::from_millis(300);

/// Glass smaller than this, logical px, goes at once: a button, not a menu.
const LINGERS_FROM: f32 = 100.0;

/// Where the glass lit by `glow` was, its corner radius, and how much of it
/// still shows, when it's gone from the view being built: a menu closed by
/// the press. Its light keeps spreading as it fades. Call it once the rest
/// of the view is built.
pub fn left_behind(glow: Glow) -> Option<(Rectangle, f32, f32)> {
    let id = glow.on.filter(|_| glow.strength > 0.0);
    let built = id.is_some_and(|id| BUILT.with_borrow(|built| built.contains(&id)));
    let Some(id) = id.filter(|_| !built) else {
        LEFT.set(None);
        return None;
    };
    let (rect, radius, since) = match LEFT.get() {
        Some((left, rect, radius, since)) if left == id => (rect, radius, since),
        _ => {
            let (rect, radius) = last_drawn(id)?;
            if rect.width.min(rect.height) < LINGERS_FROM {
                return None;
            }
            let now = Instant::now();
            LEFT.set(Some((id, rect, radius, now)));
            (rect, radius, now)
        }
    };
    let fade = 1.0 - since.elapsed().as_secs_f32() / LINGER.as_secs_f32();
    (fade > 0.0).then_some((rect, radius, fade))
}

/// Where glass `id` was last drawn, and its corner radius.
fn last_drawn(id: u64) -> Option<(Rectangle, f32)> {
    DRAWN.with_borrow(|drawn| drawn.get(&id).map(|(rect, radius, _)| (*rect, *radius)))
}

/// Whether `point` is on glass drawn in the latest frame.
pub fn under(point: Point) -> bool {
    hit(point).is_some()
}

/// The glass drawn in the latest frame at `point`: the smallest, when
/// several overlap there.
pub fn hit(point: Point) -> Option<u64> {
    DRAWN.with_borrow(|drawn| {
        let latest = drawn.values().map(|(.., at)| *at).max()?;
        drawn
            .iter()
            .filter(|(_, (rect, _, at))| {
                latest.duration_since(*at) < Duration::from_millis(50) && rect.contains(point)
            })
            .min_by(|(_, (a, ..)), (_, (b, ..))| {
                (a.width * a.height).total_cmp(&(b.width * b.height))
            })
            .map(|(id, _)| *id)
    })
}

/// Thin glass, faded to `fade` (0 to 1): what's left of a menu as it goes.
pub fn fading<'a, Message: 'a>(
    id: u64,
    radius: f32,
    tint: Color,
    blur: f32,
    fade: f32,
) -> Element<'a, Message> {
    shade(Glass {
        id,
        radius,
        tint,
        blur,
        rim: 1.0,
        lens: 0.0,
        glow: Glow::NONE,
        mood: 1.0,
        thin: true,
        lights: true,
        fade,
        solid: 0.0,
    })
}

/// A press's light on the glass it's `on`: where, in the window's logical
/// px, how strong, 0 to 1, and how far it has spread, from 0 at the press to
/// 1 at the glass's farthest corner.
#[derive(Debug, Clone, Copy)]
pub struct Glow {
    pub at: Point,
    pub strength: f32,
    pub spread: f32,
    pub on: Option<u64>,
}

impl Glow {
    pub const NONE: Self = Self {
        at: Point::ORIGIN,
        strength: 0.0,
        spread: 0.0,
        on: None,
    };
}

/// A clear lens over what's under it. At a `lift` of 0 it would change
/// nothing; at 1 it bends and enlarges it.
pub fn lens<'a, Message: 'a>(id: u64, radius: f32, lift: f32) -> Element<'a, Message> {
    let tint = Color {
        a: 0.05 * lift,
        ..Color::WHITE
    };
    shade(Glass {
        id,
        radius,
        tint,
        blur: 0.0,
        rim: lift,
        lens: lift.max(f32::MIN_POSITIVE),
        glow: Glow::NONE,
        mood: 0.0,
        thin: false,
        lights: false,
        fade: 1.0,
        solid: 0.0,
    })
}

/// Glass keeps the colour of what's under it and is as see-through as the
/// window there, as iOS 26's is; a press lights it. A lens does neither.
/// How frosted all glass is, from 0 (Clear) to 1 (Tinted); 0.5 is the
/// look each surface was made with. Kept as `f32` bits.
static FROST: AtomicU32 = AtomicU32::new(0x3F00_0000);

/// How frosted all glass is, from 0 (Clear) to 1 (Tinted).
pub fn frost() -> f32 {
    f32::from_bits(FROST.load(Ordering::Relaxed))
}

/// Sets how frosted all glass is, from Settings.
pub fn set_frost(frost: f32) {
    FROST.store(frost.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
}

/// `blur` and `tint` at `frost`: clearer glass blurs less and lets more
/// through; frostier glass blurs more and its tint covers more, like
/// Apple's Tinted Liquid Glass. Over an empty page the glass keeps its colour
/// at every `frost`: only how much of the page shows through changes.
fn frosted_by(frost: f32, blur: f32, tint: Color) -> (f32, Color) {
    if tint.a == 0.0 {
        return (blur, tint);
    }
    let solid = solid_at(frost);
    let alpha = if frost <= 0.5 {
        tint.a * (0.4 + 1.2 * frost)
    } else {
        tint.a + (tint.a.max(TINTED) - tint.a) * solid
    };
    // A tint that covers less stands out more from the page, to land on the
    // same colour. It can be over 1: the shader clamps the result.
    let page = theme::background();
    let steady = |page: f32, tint_at: f32| page + (tint_at - page) * tint.a / alpha;
    let steady = Color {
        r: steady(page.r, tint.r),
        g: steady(page.g, tint.g),
        b: steady(page.b, tint.b),
        a: alpha,
    };
    let blur = if frost <= 0.5 {
        blur * (0.3 + 1.4 * frost)
    } else {
        // Even a bar that hardly blurs hides the page's text there. The blur
        // grows slowly at first: its first few pixels change the look the most.
        blur + (blur.max(TINTED_BLUR) - blur) * solid * solid
    };
    (blur, steady)
}

/// The colour of `tint` over an empty page.
fn over_page(tint: Color) -> Color {
    let page = theme::background();
    let mix = |page: f32, it: f32| page + (it - page) * tint.a;
    Color {
        r: mix(page.r, tint.r),
        g: mix(page.g, tint.g),
        b: mix(page.b, tint.b),
        a: tint.a,
    }
}

/// How far glass has turned from glass to a frosted sheet: 0 up to the
/// middle, 1 at the frostiest.
fn solid_at(frost: f32) -> f32 {
    ((frost - 0.5) * 2.0).clamp(0.0, 1.0)
}

/// The blur at the frostiest, logical px.
const TINTED_BLUR: f32 = 24.0;

/// How much of the colour under it the frostiest glass keeps, of what it
/// keeps in the middle.
const TINTED_MOOD: f32 = 0.12;

/// The tint's alpha at the frostiest.
const TINTED: f32 = 0.92;

fn shade<'a, Message: 'a>(glass: Glass) -> Element<'a, Message> {
    // A lens stays clear: frosted, its faint white would cover the tab under it.
    let frost = if glass.lens > 0.0 { 0.5 } else { frost() };
    let (blur, tint) = frosted_by(frost, glass.blur, glass.tint);
    let solid = solid_at(frost);
    let glass = Glass {
        blur,
        tint,
        mood: glass.mood * (1.0 - (1.0 - TINTED_MOOD) * solid),
        solid,
        ..glass
    };
    let glow = GLOW.get();
    BUILT.with_borrow_mut(|built| built.insert(glass.id));
    iced::widget::shader(Glass {
        glow: if glow.on == Some(glass.id) {
            glow
        } else {
            Glow::NONE
        },
        ..glass
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// The controls' blur, logical px.
pub const BLUR: f32 = 7.0;

/// Panels' and menus' blur, logical px: enough that the page's text under
/// them no longer reads.
const THICK_BLUR: f32 = 16.0;

struct Glass {
    id: u64,
    radius: f32,
    tint: Color,
    blur: f32,
    /// How bright the edge's highlight is, 0 to 1.
    rim: f32,
    /// See `lens`.
    lens: f32,
    glow: Glow,
    /// How much of the colour under the glass the tint keeps, 0 to 1.
    mood: f32,
    /// As see-through as the window under it.
    thin: bool,
    /// Whether a press lights it. A lens isn't pressed: the glass under it
    /// is. Nor is a panel: the control on it is, and lit, all of it would flash.
    lights: bool,
    /// How much of it shows, 0 to 1.
    fade: f32,
    /// See `solid_at`; `shade` sets it.
    solid: f32,
}

impl<Message> shader::Program<Message> for Glass {
    type State = ();
    type Primitive = Primitive;

    fn draw(&self, _: &(), _: mouse::Cursor, bounds: Rectangle) -> Primitive {
        if self.lights {
            DRAWN.with_borrow_mut(|drawn| {
                drawn.insert(self.id, (bounds, self.radius, Instant::now()))
            });
        }
        Primitive {
            id: self.id,
            radius: self.radius,
            tint: self.tint,
            blur: self.blur,
            rim: self.rim,
            lens: self.lens,
            glow: self.glow,
            mood: self.mood,
            thin: self.thin,
            fade: self.fade,
            solid: self.solid,
        }
    }
}

#[derive(Debug)]
pub struct Primitive {
    id: u64,
    radius: f32,
    tint: Color,
    blur: f32,
    rim: f32,
    lens: f32,
    glow: Glow,
    /// How much of the colour under the glass the tint keeps, 0 to 1.
    mood: f32,
    /// As see-through as the window under it.
    thin: bool,
    fade: f32,
    solid: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Uniforms {
    rect: [f32; 4],
    region: [f32; 4],
    params: [f32; 4],
    tint: [f32; 4],
    flags: [f32; 4],
    glow: [f32; 4],
    mood: [f32; 4],
}

impl Uniforms {
    fn bytes(&self) -> &[u8] {
        // SAFETY: plain #[repr(C)] f32 arrays, no padding.
        unsafe {
            std::slice::from_raw_parts(
                (self as *const Self).cast::<u8>(),
                std::mem::size_of::<Self>(),
            )
        }
    }
}

/// GPU resources of one glass surface.
struct Instance {
    uniforms: wgpu::Buffer,
    backdrop: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    /// Area of the window copied into `backdrop`, physical px.
    region: [u32; 4],
    used: bool,
}

pub struct Pipeline {
    pipeline: wgpu::RenderPipeline,
    /// For glass as see-through as the window under it: it leaves the
    /// window's alpha as it is. Blending over it would add the two up.
    clear: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    format: wgpu::TextureFormat,
    instances: HashMap<u64, Instance>,
    /// Whether the window texture can be copied. Learned on the first render;
    /// if it cannot, the next frames draw a plain tint.
    can_copy: AtomicBool,
}

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glass"),
            source: wgpu::ShaderSource::Wgsl(include_str!("glass.wgsl").into()),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glass"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    2,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glass"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = |blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("glass"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glass"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline: pipeline(Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)),
            clear: pipeline(None),
            layout,
            sampler,
            format,
            instances: HashMap::new(),
            can_copy: AtomicBool::new(true),
        }
    }

    fn trim(&mut self) {
        self.instances
            .retain(|_, instance| std::mem::take(&mut instance.used));
    }
}

impl shader::Primitive for Primitive {
    type Pipeline = Pipeline;

    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let scale = viewport.scale_factor();
        let size = viewport.physical_size();
        let rect = *bounds * scale;

        // The window area the shader samples: the glass plus a margin, inside the window.
        let margin = (MARGIN - BLUR + self.blur) * scale;
        let x0 = (rect.x - margin).floor().clamp(0.0, size.width as f32) as u32;
        let y0 = (rect.y - margin).floor().clamp(0.0, size.height as f32) as u32;
        let x1 = (rect.x + rect.width + margin)
            .ceil()
            .clamp(0.0, size.width as f32) as u32;
        let y1 = (rect.y + rect.height + margin)
            .ceil()
            .clamp(0.0, size.height as f32) as u32;
        // A wide one is a panel, which grows: in steps, so it doesn't take a
        // new texture each frame.
        let [x0, y0, x1, y1] = if x1 - x0 >= WIDE {
            [
                x0 / STEP * STEP,
                y0 / STEP * STEP,
                x1.next_multiple_of(STEP).min(size.width),
                y1.next_multiple_of(STEP).min(size.height),
            ]
        } else {
            [x0, y0, x1, y1]
        };
        let region = [x0, y0, (x1 - x0).max(1), (y1 - y0).max(1)];

        let stale = pipeline.instances.get(&self.id).is_none_or(|instance| {
            instance.region[2] != region[2] || instance.region[3] != region[3]
        });
        if stale {
            let instance = new_instance(pipeline, device, region);
            pipeline.instances.insert(self.id, instance);
        }
        let instance = pipeline
            .instances
            .get_mut(&self.id)
            .expect("inserted above");
        instance.region = region;
        instance.used = true;

        // The light reaches the glass's farthest corner once fully spread.
        let glow = Point::new(self.glow.at.x * scale, self.glow.at.y * scale);
        let farthest = [rect.x, rect.x + rect.width]
            .into_iter()
            .flat_map(|x| [rect.y, rect.y + rect.height].map(|y| glow.distance(Point::new(x, y))))
            .fold(0.0, f32::max);
        let can_copy = pipeline.can_copy.load(Ordering::Relaxed);
        // With no page to show, the glass is the colour it has over an empty one.
        let tint = if can_copy {
            self.tint
        } else {
            over_page(self.tint)
        };
        let uniforms = Uniforms {
            rect: [rect.x, rect.y, rect.width, rect.height],
            region: region.map(|v| v as f32),
            params: [
                size.width as f32,
                size.height as f32,
                self.radius * scale,
                scale,
            ],
            tint: [tint.r, tint.g, tint.b, tint.a],
            flags: [
                f32::from(u8::from(can_copy)),
                self.blur,
                self.rim,
                self.lens,
            ],
            glow: [
                glow.x,
                glow.y,
                self.glow.strength,
                farthest * self.glow.spread,
            ],
            mood: [
                self.mood,
                f32::from(u8::from(self.thin)),
                self.fade,
                self.solid,
            ],
        };
        queue.write_buffer(&instance.uniforms, 0, uniforms.bytes());
    }

    fn render(
        &self,
        pipeline: &Pipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    ) {
        let Some(instance) = pipeline.instances.get(&self.id) else {
            return;
        };
        let window = target.texture();
        if window.usage().contains(wgpu::TextureUsages::COPY_SRC) {
            let [x, y, width, height] = instance.region;
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: window,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                instance.backdrop.as_image_copy(),
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        } else {
            pipeline.can_copy.store(false, Ordering::Relaxed);
        }

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("glass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_scissor_rect(
            clip_bounds.x,
            clip_bounds.y,
            clip_bounds.width,
            clip_bounds.height,
        );
        pass.set_pipeline(if self.thin && pipeline.can_copy.load(Ordering::Relaxed) {
            &pipeline.clear
        } else {
            &pipeline.pipeline
        });
        pass.set_bind_group(0, &instance.bind_group, &[]);
        pass.draw(0..6, 0..1);
    }
}

fn new_instance(pipeline: &Pipeline, device: &wgpu::Device, region: [u32; 4]) -> Instance {
    let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("glass uniforms"),
        size: std::mem::size_of::<Uniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let backdrop = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("glass backdrop"),
        size: wgpu::Extent3d {
            width: region[2],
            height: region[3],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: pipeline.format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = backdrop.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("glass"),
        layout: &pipeline.layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&pipeline.sampler),
            },
        ],
    });
    Instance {
        uniforms,
        backdrop,
        bind_group,
        region,
        used: true,
    }
}

#[cfg(test)]
mod frost_tests {
    use super::*;

    #[test]
    fn the_middle_keeps_each_glass_as_made_and_the_ends_go_clear_and_tinted() {
        let tint = Color::from_rgba(0.2, 0.2, 0.2, 0.5);
        assert_eq!(frosted_by(0.5, 10.0, tint), (10.0, tint));
        let (blur, clear) = frosted_by(0.0, 10.0, tint);
        assert!(blur < 10.0 && clear.a < tint.a);
        let (blur, tinted) = frosted_by(1.0, 10.0, tint);
        assert!(blur > 10.0 && (tinted.a - TINTED).abs() < 1e-6);
        // The dock hardly blurs in the middle; tinted, no text reads through it.
        assert_eq!(frosted_by(1.0, 0.3, tint).0, TINTED_BLUR);
        let near = frosted_by(0.5001, 10.0, tint);
        assert!((near.0 - 10.0).abs() < 0.1 && (near.1.a - tint.a).abs() < 0.01);
        assert_eq!(
            (solid_at(0.0), solid_at(0.5), solid_at(1.0)),
            (0.0, 0.0, 1.0)
        );
    }

    /// No step of the slider changes the glass by much more than the others.
    #[test]
    fn the_glass_changes_evenly_along_the_slider() {
        let tint = Color::from_rgba(0.32, 0.32, 0.32, 0.5);
        for made in [0.3, 24.0] {
            for step in 0..100 {
                let [(blur, a), (next_blur, b)] =
                    [step, step + 1].map(|it| frosted_by(it as f32 / 100.0, made, tint));
                assert!((next_blur - blur).abs() < 1.0, "{made} px, step {step}");
                assert!((b.a - a.a).abs() < 0.02);
                let (bar, made_bar) = (over_page(b), over_page(tint));
                assert!(
                    (bar.r - made_bar.r).abs() < 1e-4,
                    "another colour at {step}"
                );
            }
            // Past the middle it starts gently.
            assert!(frosted_by(0.55, made, tint).0 - made < 0.5);
        }
    }
}
