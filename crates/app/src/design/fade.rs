//! Draws the page's `wash`, and the fades where a page scrolls under its title
//! and where a row runs out of room: the content turns into the window's
//! backdrop (the blurred desktop and the wash) instead of going dark. A paint
//! can't do it over a see-through window, so a shader blends what is drawn
//! toward the backdrop (see `fade.wgsl`).

use std::sync::Arc;

use iced::widget::shader::{self, Viewport};
use iced::{Color, Element, Length, Rectangle, mouse, wgpu};

use crate::wash::{self, Look, Picture};
use crate::{backdrop, theme};

/// The page's wash, behind it.
pub fn under<'a, Message: 'a>(wash: Look) -> Element<'a, Message> {
    if wash.sides.iter().all(Option::is_none) {
        return iced::widget::Space::new().into();
    }
    iced::widget::shader(Fade {
        edge: Edge::None,
        solid: 0.0,
        wash,
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// The fade, as tall as the layer it is given.
/// `solid` px from the top are gone entirely; the rest fades back in.
/// `wash` is the colour behind the page.
pub fn layer<'a, Message: 'a>(height: f32, solid: f32, wash: Look) -> Element<'a, Message> {
    iced::widget::shader(Fade {
        edge: Edge::Top,
        solid,
        wash,
    })
    .width(Length::Fill)
    .height(height)
    .into()
}

/// `width` px that fade out toward the right, for a row with no more room.
pub fn right<'a, Message: 'a>(width: f32, wash: Look) -> Element<'a, Message> {
    iced::widget::shader(Fade {
        edge: Edge::Right,
        solid: 0.0,
        wash,
    })
    .width(width)
    .height(Length::Fill)
    .into()
}

/// The side where everything is gone; `None` is the wash itself. A window
/// shows one of each, so each has its own uniforms.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Edge {
    Top,
    Right,
    None,
}

const EDGES: usize = 3;
/// `Uniforms` in `fade.wgsl`, in floats.
const UNIFORMS: usize = 56;

#[derive(Debug, Clone)]
struct Fade {
    edge: Edge,
    solid: f32,
    wash: Look,
}

impl<Message> shader::Program<Message> for Fade {
    type State = ();
    type Primitive = Primitive;

    fn draw(&self, _: &(), _: mouse::Cursor, _: Rectangle) -> Primitive {
        Primitive(self.clone())
    }
}

#[derive(Debug)]
pub struct Primitive(Fade);

pub struct Pipeline {
    /// An sRGB target takes linear colours; another takes them as they are.
    srgb: bool,
    under: wgpu::RenderPipeline,
    color: wgpu::RenderPipeline,
    alpha: wgpu::RenderPipeline,
    /// The blurred covers, one layer for each of the wash's sides.
    covers: wgpu::Texture,
    /// What's in them, for which theme (light or not), and whether it's
    /// toned for a page with colours of its own.
    held: [Option<(Arc<Picture>, bool, bool)>; 2],
    /// By `Edge`.
    uniforms: [(wgpu::Buffer, wgpu::BindGroup); EDGES],
}

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let srgb = format.is_srgb();
        let covers = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("wash"),
            size: wgpu::Extent3d {
                width: Picture::SIDE,
                height: Picture::SIDE,
                depth_or_array_layers: 2,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: if srgb {
                wgpu::TextureFormat::Rgba8UnormSrgb
            } else {
                wgpu::TextureFormat::Rgba8Unorm
            },
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = covers.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("wash"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fade"),
            source: wgpu::ShaderSource::Wgsl(include_str!("fade.wgsl").into()),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fade"),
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
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                ),
                entry(
                    2,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        let uniforms = std::array::from_fn(|_| {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("fade"),
                size: (UNIFORMS * size_of::<f32>()) as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("fade"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    },
                ],
            });
            (buffer, bind_group)
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fade"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = |entry: &str, blend: wgpu::BlendComponent, write_mask| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("fade"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState {
                            color: blend,
                            alpha: blend,
                        }),
                        write_mask,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };
        Self {
            srgb,
            covers,
            held: [None, None],
            under: pipeline("under", wgpu::BlendComponent::OVER, wgpu::ColorWrites::ALL),
            // Colour: the pass's colour plus what is drawn times its alpha.
            color: pipeline(
                "color",
                wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::SrcAlpha,
                    operation: wgpu::BlendOperation::Add,
                },
                wgpu::ColorWrites::COLOR,
            ),
            // Alpha: the clear colour's (the blend constant) times the pass's
            // alpha, plus what is drawn times the rest.
            alpha: pipeline(
                "alpha",
                wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::Constant,
                    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                    operation: wgpu::BlendOperation::Add,
                },
                wgpu::ColorWrites::ALPHA,
            ),
            uniforms,
        }
    }
}

impl shader::Primitive for Primitive {
    type Pipeline = Pipeline;

    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let scale = viewport.scale_factor();
        let size = viewport.physical_size();
        let Fade { edge, solid, wash } = &self.0;
        let light = theme::light();
        let srgb = pipeline.srgb;
        let with = |color: Color, last: f32| {
            let [r, g, b, _] = if srgb {
                color.into_linear()
            } else {
                [color.r, color.g, color.b, color.a]
            };
            [r, g, b, last]
        };
        let mut values: Vec<[f32; 4]> = vec![
            [bounds.x, bounds.y, bounds.width, bounds.height].map(|v| v * scale),
            [
                size.width as f32,
                size.height as f32,
                backdrop::color().a,
                solid * scale,
            ],
            with(backdrop::color(), f32::from(u8::from(*edge == Edge::Right))),
            [wash.top * scale, wash::HEIGHT * scale, wash::SOLID, 0.0],
        ];
        for (layer, side) in wash.sides.iter().enumerate() {
            let Some(side) = side else {
                values.extend([[0.0; 4]; 5]);
                continue;
            };
            let spot = side.spot;
            let [near, far] = side.picture.colors.map(|color| wash::glow(color, light));
            values.extend([
                [spot.center.x, spot.center.y, spot.half, spot.reach].map(|v| v * scale),
                with(near, side.shown),
                with(far, if side.look.is_some() { 0.0 } else { wash::GLOW }),
                [side.opacity, 0.0, 0.0, 0.0],
                side.look
                    .map_or([0.0; 4], |look| with(theme::from_rgb(look.ground), 1.0)),
            ]);
            let held = pipeline.held[layer].as_ref();
            let toned = side.look.is_some();
            if held.is_some_and(|(held, for_light, for_page)| {
                Arc::ptr_eq(held, &side.picture) && (*for_light, *for_page) == (light, toned)
            }) {
                continue;
            }
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &pipeline.covers,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: layer as u32,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &side.pixels(light),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * Picture::SIDE),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: Picture::SIDE,
                    height: Picture::SIDE,
                    depth_or_array_layers: 1,
                },
            );
            pipeline.held[layer] = Some((side.picture.clone(), light, toned));
        }
        let values = values.as_flattened();
        debug_assert_eq!(values.len(), UNIFORMS);
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_ne_bytes()).collect();
        queue.write_buffer(&pipeline.uniforms[*edge as usize].0, 0, &bytes);
    }

    fn render(
        &self,
        pipeline: &Pipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fade"),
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
        // Only inside this draw's clip: scaling a pixel twice would darken it.
        pass.set_scissor_rect(
            clip_bounds.x,
            clip_bounds.y,
            clip_bounds.width,
            clip_bounds.height,
        );
        pass.set_bind_group(0, &pipeline.uniforms[self.0.edge as usize].1, &[]);
        if self.0.edge == Edge::None {
            pass.set_pipeline(&pipeline.under);
            pass.draw(0..3, 0..1);
            return;
        }
        pass.set_pipeline(&pipeline.color);
        pass.draw(0..3, 0..1);
        // A page's own colour hides what's behind the window.
        let sides = self.0.wash.sides.iter().flatten();
        let ground: f32 = sides
            .filter(|side| side.look.is_some())
            .map(|side| side.shown)
            .sum();
        let see_through = 1.0 - backdrop::color().a;
        let clear = f64::from(1.0 - see_through * (1.0 - ground.min(1.0)));
        pass.set_blend_constant(wgpu::Color {
            r: clear,
            g: clear,
            b: clear,
            a: clear,
        });
        pass.set_pipeline(&pipeline.alpha);
        pass.draw(0..3, 0..1);
    }
}
