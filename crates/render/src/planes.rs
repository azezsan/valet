//! A picture as the video holds it, turned into red, green and blue on
//! the graphics card: the first pass of drawing one that still has its
//! [`Planes`]. It draws into the picture's own texture, at the size the
//! picture is to be drawn at, so everything after it reads one kind of
//! picture.

use recorder_media::{Planes, Weights};

use crate::canvas::extent;
use crate::renderer::Card;
use crate::{Renderer, Size};

/// The format of the texture the planes are drawn into.
pub(crate) const DRAWN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

/// Three rows of four numbers for the colours, and one that says where a
/// pixel's colour is.
const NUMBERS_BYTES: u64 = 64;

/// The way of drawing planes, made once per graphics card.
pub(crate) struct Unpacking {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
}

impl Unpacking {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("planes.wgsl"));
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("planes"),
            entries: &[
                texture(0),
                texture(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("planes"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("planes"),
                    bind_group_layouts: &[Some(&layout)],
                    immediate_size: 0,
                }),
            ),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("whole"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("unpack"),
                compilation_options: Default::default(),
                targets: &[Some(DRAWN_FORMAT.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self { layout, pipeline }
    }
}

/// Planes of one size on the graphics card.
pub(crate) struct PlanesOnCard {
    size: Size,
    colour_size: Size,
    brightness: wgpu::Texture,
    colour: wgpu::Texture,
    numbers: wgpu::Buffer,
    /// What `numbers` holds, so that it is written only on a change.
    held: Option<Weights>,
    bind_group: wgpu::BindGroup,
}

impl PlanesOnCard {
    pub(crate) fn new(renderer: &Renderer, planes: &Planes) -> Self {
        let card = &*renderer.0;
        let texture = |label, size, format| {
            card.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent(size),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let size = size_of(planes);
        let (width, height) = planes.colour_size();
        let colour_size = Size::new(width, height);
        let brightness = texture("brightness", size, wgpu::TextureFormat::R8Unorm);
        let colour = texture("colour", colour_size, wgpu::TextureFormat::Rg8Unorm);
        let numbers = card.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("planes"),
            size: NUMBERS_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let view = |texture: &wgpu::Texture| texture.create_view(&Default::default());
        let bind_group = card.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("planes"),
            layout: &card.unpacking.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view(&brightness)),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view(&colour)),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&card.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: numbers.as_entire_binding(),
                },
            ],
        });
        Self {
            size,
            colour_size,
            brightness,
            colour,
            numbers,
            held: None,
            bind_group,
        }
    }

    /// Whether `planes` fit in these textures.
    pub(crate) fn fits(&self, planes: &Planes) -> bool {
        self.size == size_of(planes)
    }

    /// Hands `planes` to the graphics card.
    pub(crate) fn upload(&mut self, card: &Card, planes: &Planes) {
        let write = |texture: &wgpu::Texture, bytes: &[u8], row: u32, size: Size| {
            card.queue.write_texture(
                texture.as_image_copy(),
                bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(size.height),
                },
                extent(size),
            );
        };
        write(
            &self.brightness,
            &planes.brightness,
            self.size.width,
            self.size,
        );
        write(
            &self.colour,
            &planes.colour,
            self.colour_size.width * 2,
            self.colour_size,
        );
        if self.held != Some(planes.weights) {
            let bytes: Vec<u8> = planes
                .weights
                .rows()
                .into_iter()
                .chain([self.colour_place()])
                .flatten()
                .flat_map(f32::to_ne_bytes)
                .collect();
            card.queue.write_buffer(&self.numbers, 0, &bytes);
            self.held = Some(planes.weights);
        }
    }

    /// Where a place in the picture is in its colour, as what the place is
    /// multiplied by and what is added. The colour of two pixels side by
    /// side belongs to the middle of the left one, and to the middle of
    /// the two rows, which is how video is made unless it says otherwise.
    /// An odd last row or column has a colour of its own.
    fn colour_place(&self) -> [f32; 4] {
        let share = |pixels: u32, pairs: u32| pixels as f32 / (pairs * 2) as f32;
        let across = share(self.size.width, self.colour_size.width);
        let down = share(self.size.height, self.colour_size.height);
        let half_a_pixel = 0.5 / (self.colour_size.width * 2) as f32;
        [across, down, half_a_pixel, 0.0]
    }

    /// Draws the planes last uploaded over all of `into`.
    pub(crate) fn draw(
        &self,
        card: &Card,
        encoder: &mut wgpu::CommandEncoder,
        into: &wgpu::TextureView,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("planes"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: into,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&card.unpacking.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn size_of(planes: &Planes) -> Size {
    Size::new(planes.width, planes.height)
}

/// Whether `planes` hold as many bytes as their size says.
pub(crate) fn whole(planes: &Planes) -> bool {
    let (width, height) = planes.colour_size();
    planes.brightness.len() == planes.width as usize * planes.height as usize
        && planes.colour.len() == width as usize * height as usize * 2
}
