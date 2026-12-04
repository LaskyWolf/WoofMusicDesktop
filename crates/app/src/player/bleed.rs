//! The player's cover: a rounded square in its panel, and over the whole
//! window Swift's landscape Immersive one, which runs from the corner to
//! just past the player's column and fades out to the right and at the
//! bottom (see `bleed.wgsl`). A shader, because the fade follows the
//! window's shape and iced's image widget has no mask.

use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use iced::advanced::image::{Handle, Id};
use iced::widget::shader::{self, Viewport};
use iced::{Element, Event, Length, Rectangle, mouse, wgpu, window};
use trop::player::music_video_picture::Frames;

use crate::glide;

/// The video over its cover.
const APPEAR: Duration = Duration::from_millis(250);
/// How often a moving picture is drawn. Films and most videos have fewer
/// frames, and an uneven wait between them shows.
const REDRAW: Duration = Duration::from_millis(16);

/// A music video over the cover. Both fade and round off as one.
#[derive(Clone, Debug)]
pub struct Video {
    pub frames: Arc<Frames>,
    /// When it was ready to show.
    pub since: Instant,
    pub is_playing: bool,
    /// The whole picture shows, on black. Otherwise it fills the cover.
    pub is_whole: bool,
    pub opacity: f32,
}

/// `artwork` (an RGBA handle) filling its place, and `video` over it. `fade`
/// is how much the right and bottom edges fade (0 to 1), `radius` the corners.
pub fn cover<'a, Message: 'a>(
    artwork: Option<&Handle>,
    video: Option<Video>,
    fade: f32,
    radius: f32,
) -> Element<'a, Message> {
    iced::widget::shader(Bleed {
        artwork: artwork.cloned(),
        video,
        fade,
        radius,
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

#[derive(Clone, Debug)]
struct Bleed {
    artwork: Option<Handle>,
    video: Option<Video>,
    fade: f32,
    radius: f32,
}

impl<Message> shader::Program<Message> for Bleed {
    type State = ();
    type Primitive = Primitive;

    /// New frames are drawn without building the page again.
    fn update(
        &self,
        _: &mut (),
        event: &Event,
        _: Rectangle,
        _: mouse::Cursor,
    ) -> Option<shader::Action<Message>> {
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return None;
        };
        let video = self.video.as_ref()?;
        (video.is_playing || video.since.elapsed() < APPEAR)
            .then(|| shader::Action::request_redraw_at(*now + REDRAW))
    }

    fn draw(&self, _: &(), _: mouse::Cursor, _: Rectangle) -> Primitive {
        Primitive(self.clone())
    }
}

#[derive(Debug)]
pub struct Primitive(Bleed);

pub struct Pipeline {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniforms: wgpu::Buffer,
    /// An sRGB target takes linear colours: the texture decodes them then.
    srgb: bool,
    /// Clear, in the place of a missing artwork or video.
    nothing: wgpu::TextureView,
    /// The artwork on the GPU, uploaded once per cover.
    artwork: Option<(Id, wgpu::TextureView)>,
    video: Option<VideoTexture>,
    /// Everything above. `None` once any of it changed.
    bind_group: Option<wgpu::BindGroup>,
}

/// A video's last frame on the GPU.
struct VideoTexture {
    frames: Weak<Frames>,
    number: u64,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl Pipeline {
    fn texture(&self, device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
        device.create_texture(&texture(self.srgb, width, height))
    }

    fn show_artwork(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, artwork: &Handle) {
        let Handle::Rgba {
            id,
            width,
            height,
            pixels,
        } = artwork
        else {
            return;
        };
        if self.artwork.as_ref().is_some_and(|(old, _)| old == id) {
            return;
        }
        let texture = self.texture(device, *width, *height);
        upload(queue, &texture, pixels, PIXEL_BYTES * width);
        self.artwork = Some((*id, texture.create_view(&Default::default())));
        self.bind_group = None;
    }

    fn show_video(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, frames: &Arc<Frames>) {
        let source = Arc::downgrade(frames);
        frames.latest(|frame| {
            let old = self.video.take_if(|old| {
                old.texture.width() != frame.width || old.texture.height() != frame.height
            });
            if old.is_some() || self.video.is_none() {
                let texture = self.texture(device, frame.width, frame.height);
                self.video = Some(VideoTexture {
                    frames: Weak::new(),
                    number: 0,
                    view: texture.create_view(&Default::default()),
                    texture,
                });
                self.bind_group = None;
            }
            if let Some(shown) = &mut self.video
                && (shown.number != frame.number || !shown.frames.ptr_eq(&source))
            {
                upload(queue, &shown.texture, frame.pixels(), frame.stride as u32);
                (shown.frames, shown.number) = (source, frame.number);
            }
        });
    }
}

const PIXEL_BYTES: u32 = 4;

fn texture(srgb: bool, width: u32, height: u32) -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor {
        label: Some("bleed"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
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
    }
}

/// `pixels`, with `stride` bytes from one row to the next, into `texture`.
fn upload(queue: &wgpu::Queue, texture: &wgpu::Texture, pixels: &[u8], stride: u32) {
    queue.write_texture(
        texture.as_image_copy(),
        pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(stride),
            rows_per_image: None,
        },
        texture.size(),
    );
}

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bleed"),
            source: wgpu::ShaderSource::Wgsl(include_str!("bleed.wgsl").into()),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let picture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bleed"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(1, picture),
                entry(
                    2,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                entry(3, picture),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("bleed"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("bleed"),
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
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("bleed"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bleed"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let srgb = format.is_srgb();
        // wgpu clears new textures.
        let nothing = device.create_texture(&texture(srgb, 1, 1));
        Self {
            pipeline,
            layout,
            sampler,
            uniforms,
            srgb,
            nothing: nothing.create_view(&Default::default()),
            artwork: None,
            video: None,
            bind_group: None,
        }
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
        let Bleed {
            artwork,
            video,
            fade,
            radius,
        } = &self.0;
        match artwork {
            Some(artwork) => pipeline.show_artwork(device, queue, artwork),
            None => {
                if pipeline.artwork.take().is_some() {
                    pipeline.bind_group = None;
                }
            }
        }
        match video {
            Some(video) => pipeline.show_video(device, queue, &video.frames),
            None => {
                if pipeline.video.take().is_some() {
                    pipeline.bind_group = None;
                }
            }
        }
        let nothing = &pipeline.nothing;
        let artwork = pipeline.artwork.as_ref().map_or(nothing, |(_, view)| view);
        let shown = pipeline.video.as_ref().map_or(nothing, |shown| &shown.view);
        if pipeline.bind_group.is_none() {
            let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bleed"),
                layout: &pipeline.layout,
                entries: &[
                    entry(0, pipeline.uniforms.as_entire_binding()),
                    entry(1, wgpu::BindingResource::TextureView(artwork)),
                    entry(2, wgpu::BindingResource::Sampler(&pipeline.sampler)),
                    entry(3, wgpu::BindingResource::TextureView(shown)),
                ],
            });
            pipeline.bind_group = Some(group);
        }
        let scale = viewport.scale_factor();
        let rect = *bounds * scale;
        let values: [f32; 8] = [
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            *fade,
            radius * scale,
            video.as_ref().map_or(0.0, |video| {
                video.opacity
                    * glide::ease(video.since.elapsed().as_secs_f32() / APPEAR.as_secs_f32())
            }),
            f32::from(u8::from(video.as_ref().is_some_and(|v| v.is_whole))),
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
        let Some(bind_group) = &pipeline.bind_group else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("bleed"),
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
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}
