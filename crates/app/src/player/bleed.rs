//! The player's cover: a rounded square in its panel, and over the whole
//! window Swift's landscape Immersive one, which runs from the corner to
//! just past the player's column and fades out to the right and at the
//! bottom (see `bleed.wgsl`). A shader, because the fade follows the
//! window's shape and iced's image widget has no mask. A page's big cover
//! (see `page_cover`) is drawn with it too.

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
/// An animated cover goes on for as long as its page is open: half as often.
const CALM_REDRAW: Duration = Duration::from_millis(33);

/// A music video over the cover. Both fade and round off as one.
#[derive(Clone, Debug)]
pub struct Video {
    pub frames: Arc<Frames>,
    /// When it was ready to show.
    pub since: Instant,
    pub is_playing: bool,
    /// The whole picture shows, on black. Otherwise it fills the cover.
    pub is_whole: bool,
    /// An animated cover, which can be drawn less often.
    pub is_calm: bool,
    pub opacity: f32,
}

/// Where the cover is, and how its edges end.
#[derive(Clone, Copy, Debug)]
enum Place {
    Player {
        fade: f32,
        radius: f32,
    },
    /// Square, in the middle, `scroll` px further up. It melts into the page
    /// at the sides and the bottom.
    Page {
        scroll: f32,
        opacity: f32,
        since: Instant,
    },
}

/// `artwork` (an RGBA handle) filling its place, and `video` over it. `fade`
/// is how much the right and bottom edges fade (0 to 1), `radius` the corners.
pub fn cover<'a, Message: 'a>(
    artwork: Option<&Handle>,
    video: Option<Video>,
    fade: f32,
    radius: f32,
) -> Element<'a, Message> {
    iced::widget::shader(Bleed::<false> {
        artwork: artwork.cloned(),
        video,
        place: Place::Player { fade, radius },
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// A page's big cover, `height` px high, once its picture is there `since`.
/// `opacity` is what scrolling leaves of it.
pub fn page_cover<'a, Message: 'a>(
    artwork: &Handle,
    video: Option<Video>,
    height: f32,
    scroll: f32,
    opacity: f32,
    since: Instant,
) -> Element<'a, Message> {
    iced::widget::shader(Bleed::<true> {
        artwork: Some(artwork.clone()),
        video,
        place: Place::Page {
            scroll,
            opacity,
            since,
        },
    })
    .width(Length::Fill)
    .height(height)
    .into()
}

/// The page's and the player's can be on screen together. iced keeps one
/// pipeline, with one set of values, for each type: `PAGE` makes them two.
#[derive(Clone, Debug)]
struct Bleed<const PAGE: bool> {
    artwork: Option<Handle>,
    video: Option<Video>,
    place: Place,
}

impl<const PAGE: bool, Message> shader::Program<Message> for Bleed<PAGE> {
    type State = ();
    type Primitive = Primitive<PAGE>;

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
        let is_new = |since: Instant| since.elapsed() < APPEAR;
        let video = self.video.as_ref();
        let appears = video.is_some_and(|video| is_new(video.since))
            || matches!(self.place, Place::Page { since, .. } if is_new(since));
        let wait = match video {
            _ if appears => REDRAW,
            Some(video) if video.is_playing && video.is_calm => CALM_REDRAW,
            Some(video) if video.is_playing => REDRAW,
            _ => return None,
        };
        Some(shader::Action::request_redraw_at(*now + wait))
    }

    fn draw(&self, _: &(), _: mouse::Cursor, _: Rectangle) -> Primitive<PAGE> {
        Primitive(self.clone())
    }
}

#[derive(Debug)]
pub struct Primitive<const PAGE: bool>(Bleed<PAGE>);

pub struct Pipeline<const PAGE: bool> {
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

impl<const PAGE: bool> Pipeline<PAGE> {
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
        frames.show(|frame| {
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

/// How much of what's there `since` shows.
fn appeared(since: Instant) -> f32 {
    glide::ease(since.elapsed().as_secs_f32() / APPEAR.as_secs_f32())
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

impl<const PAGE: bool> shader::Pipeline for Pipeline<PAGE> {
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
            size: 48,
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

impl<const PAGE: bool> shader::Primitive for Primitive<PAGE> {
    type Pipeline = Pipeline<PAGE>;

    fn prepare(
        &self,
        pipeline: &mut Pipeline<PAGE>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let Bleed {
            artwork,
            video,
            place,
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
        let mut rect = *bounds * scale;
        let (fade, radius, page, opacity) = match place {
            Place::Player { fade, radius } => (*fade, *radius, 0.0, 1.0),
            Place::Page {
                scroll,
                opacity,
                since,
            } => {
                rect.x += (rect.width - rect.height) / 2.0;
                rect.width = rect.height;
                rect.y -= scroll * scale;
                (0.0, 0.0, 1.0, opacity * appeared(*since))
            }
        };
        let values: [f32; 12] = [
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            fade,
            radius * scale,
            video
                .as_ref()
                .map_or(0.0, |video| video.opacity * appeared(video.since)),
            f32::from(u8::from(video.as_ref().is_some_and(|v| v.is_whole))),
            page,
            opacity,
            0.0,
            0.0,
        ];
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_ne_bytes()).collect();
        queue.write_buffer(&pipeline.uniforms, 0, &bytes);
    }

    fn render(
        &self,
        pipeline: &Pipeline<PAGE>,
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
