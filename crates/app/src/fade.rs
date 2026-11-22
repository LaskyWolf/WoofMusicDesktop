//! The fade at the top of a scrolled page: the content under the title turns
//! into the window's backdrop (the blurred desktop and `ui::wash`) instead of
//! going dark. A paint can't do it over a see-through window, so a shader
//! blends what is drawn toward the backdrop (see `fade.wgsl`).

use iced::widget::shader::{self, Viewport};
use iced::{Element, Length, Rectangle, mouse, wgpu};

use crate::{backdrop, theme};

/// The fade, as tall as the layer it is given.
/// `solid` px from the top are gone entirely; the rest fades back in.
pub fn layer<'a, Message: 'a>(height: f32, solid: f32) -> Element<'a, Message> {
    iced::widget::shader(Fade { solid })
        .width(Length::Fill)
        .height(height)
        .into()
}

struct Fade {
    solid: f32,
}

impl<Message> shader::Program<Message> for Fade {
    type State = ();
    type Primitive = Primitive;

    fn draw(&self, _: &(), _: mouse::Cursor, _: Rectangle) -> Primitive {
        Primitive { solid: self.solid }
    }
}

#[derive(Debug)]
pub struct Primitive {
    solid: f32,
}

pub struct Pipeline {
    /// An sRGB target takes linear colours; another takes them as they are.
    srgb: bool,
    color: wgpu::RenderPipeline,
    alpha: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fade"),
            source: wgpu::ShaderSource::Wgsl(include_str!("fade.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fade"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fade"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fade"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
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
            srgb: format.is_srgb(),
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
            bind_group,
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
        let (from, to) = theme::wash();
        let encode = |color: iced::Color| {
            if pipeline.srgb {
                color.into_linear()
            } else {
                [color.r, color.g, color.b, color.a]
            }
        };
        let from = encode(iced::Color { a: 0.30, ..from });
        let to = encode(iced::Color { a: 0.08, ..to });
        let clear = encode(backdrop::color());
        let values: [f32; 20] = [
            bounds.x * scale,
            bounds.y * scale,
            bounds.width * scale,
            bounds.height * scale,
            size.width as f32,
            size.height as f32,
            backdrop::color().a,
            self.solid * scale,
            from[0],
            from[1],
            from[2],
            from[3],
            to[0],
            to[1],
            to[2],
            to[3],
            clear[0],
            clear[1],
            clear[2],
            0.0,
        ];
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_ne_bytes()).collect();
        queue.write_buffer(&pipeline.uniforms, 0, &bytes);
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
        pass.set_bind_group(0, &pipeline.bind_group, &[]);
        pass.set_pipeline(&pipeline.color);
        pass.draw(0..3, 0..1);
        let clear = f64::from(backdrop::color().a);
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
