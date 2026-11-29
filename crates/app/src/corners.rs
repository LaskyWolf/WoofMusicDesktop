//! Rounded window corners where the app draws its own frame (Linux): the top
//! layer erases the pixels outside a rounded rectangle, so the desktop shows
//! through. Windows rounds its windows itself (see `backdrop`).

use iced::widget::shader::{self, Viewport};
use iced::{Element, Length, Rectangle, mouse, wgpu};

/// Corner radius in logical px, as KDE Plasma's Breeze windows.
pub const RADIUS: f32 = 12.0;

/// The layer that cuts the corners. It must be the topmost layer.
pub fn layer<'a, Message: 'a>() -> Element<'a, Message> {
    iced::widget::shader(Corners)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

struct Corners;

impl<Message> shader::Program<Message> for Corners {
    type State = ();
    type Primitive = Primitive;

    fn draw(&self, _: &(), _: mouse::Cursor, _: Rectangle) -> Primitive {
        Primitive
    }
}

#[derive(Debug)]
pub struct Primitive;

pub struct Pipeline {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("corners"),
            source: wgpu::ShaderSource::Wgsl(include_str!("corners.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("corners"),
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
            label: Some("corners"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("corners"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("corners"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        // What is drawn stays, scaled by this pass's alpha (premultiplied colours).
        let keep = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::SrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("corners"),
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
                    blend: Some(wgpu::BlendState {
                        color: keep,
                        alpha: keep,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        Self {
            pipeline,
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
        _bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let size = viewport.physical_size();
        let radius = RADIUS * viewport.scale_factor();
        let values = [size.width as f32, size.height as f32, radius, 0.0];
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_ne_bytes()).collect();
        queue.write_buffer(&pipeline.uniforms, 0, &bytes);
    }

    fn render(
        &self,
        pipeline: &Pipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        _clip_bounds: &Rectangle<u32>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("corners"),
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
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &pipeline.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// The rows of a rounded rectangle as rectangles `(x, y, width, height)`, for
/// a blur region that ends where the corners do. One row per px in a corner.
#[cfg(any(target_os = "linux", test))]
pub fn region(width: i32, height: i32, radius: i32) -> Vec<(i32, i32, i32, i32)> {
    let radius = radius.min(width / 2).min(height / 2).max(0);
    let mut rows = Vec::with_capacity(2 * radius as usize + 1);
    for y in 0..radius {
        // Distance from the corner's centre to this row's middle.
        let dy = radius as f32 - y as f32 - 0.5;
        let inset =
            (radius as f32 - (radius as f32 * radius as f32 - dy * dy).sqrt()).round() as i32;
        rows.push((inset, y, width - 2 * inset, 1));
        rows.push((inset, height - 1 - y, width - 2 * inset, 1));
    }
    rows.push((0, radius, width, height - 2 * radius));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blur_region_is_a_rounded_rectangle() {
        let rows = region(100, 50, 12);
        // The top row is inset the most, the last corner row hardly at all.
        assert_eq!(rows[0], (9, 0, 82, 1));
        assert_eq!(rows[1], (9, 49, 82, 1));
        assert!(rows[22].0 <= 1);
        assert_eq!(*rows.last().unwrap(), (0, 12, 100, 26));
        // A square window keeps one rectangle.
        assert_eq!(region(100, 50, 0), [(0, 0, 100, 50)]);
    }
}
