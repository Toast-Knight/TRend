//! trend-3d's renderer on the graphics card (the `3d` feature).

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, mpsc};

use trend::{PixelAspect, PixelViewMut};
use trend_3d::{
    Background, Environment, FrameStats, Material, Mesh, OrbitCamera, RenderMode, RenderStyle,
    Shading, Texture, UpAxis,
};
use wgpu::util::DeviceExt;

use crate::Gpu;

/// Draws trend-3d meshes on the graphics card, as a drop-in for [`trend_3d::Renderer`]: the same
/// `render` call, the same lighting, materials, textures, surroundings, fog, edges and
/// wireframe, written into the same pixels. If the card stops answering it draws with
/// trend-3d's own renderer from then on.
///
/// The picture is the same scene, lit the same way, but not the same to the last bit: the card
/// rasterizes and rounds in its own way, and a pixel may differ by a step or two. See-through
/// surfaces are blended in the order they are drawn, where trend-3d keeps the nearest one.
///
/// A mesh is sent to the card once and kept there while it stays the same mesh (the same
/// vectors, the same sizes). After changing a mesh's contents in place without changing its
/// size, call [`GpuRenderer::forget_mesh`].
pub struct GpuRenderer {
    gpu: Arc<Gpu>,
    cpu: trend_3d::Renderer,
    pipelines: Option<Pipelines>,
    mesh: Option<MeshOnCard>,
    textures: HashMap<usize, (Arc<Texture>, wgpu::TextureView)>,
    environment: Option<(Arc<Environment>, Surroundings)>,
    plain: Option<Surroundings>,
    target: Option<Target>,
    lost: bool,
}

impl std::fmt::Debug for GpuRenderer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GpuRenderer")
            .field("gpu", &self.gpu)
            .field("lost", &self.lost)
            .finish_non_exhaustive()
    }
}

struct Pipelines {
    frame_layout: wgpu::BindGroupLayout,
    material_layout: wgpu::BindGroupLayout,
    backdrop: wgpu::RenderPipeline,
    solid: wgpu::RenderPipeline,
    see_through: wgpu::RenderPipeline,
    frames: [wgpu::Buffer; 2],
    sky: wgpu::Sampler,
    white: wgpu::TextureView,
}

struct MeshOnCard {
    key: MeshKey,
    vertices: wgpu::Buffer,
    /// Where each of the mesh's triangles is in `vertices`, in triangles; `u32::MAX` for one
    /// that is not drawn.
    slots: Vec<u32>,
    /// Corners for each material (`None`: none), in draw order.
    groups: Vec<(Option<usize>, Range<u32>)>,
    materials: Vec<wgpu::BindGroup>,
    none: wgpu::BindGroup,
    translucent: bool,
}

struct Surroundings {
    radiance: wgpu::TextureView,
    irradiance: wgpu::TextureView,
}

struct Target {
    size: (u32, u32),
    color: wgpu::Texture,
    color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    readback: wgpu::Buffer,
    row_bytes: u32,
}

/// What makes two meshes the same mesh, as far as what is on the card goes.
#[derive(Clone, Debug, PartialEq)]
struct MeshKey {
    pointers: [usize; 8],
    lengths: [usize; 10],
    sample: u64,
}

impl MeshKey {
    fn of(mesh: &Mesh) -> Self {
        // A quick look at a spread of the data, so that a mesh rebuilt into the same vectors is
        // usually noticed too.
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let mut mix = |value: u64| {
            hash ^= value;
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        };
        let spread = |length: usize| {
            let count = length.min(64);
            (0..count).map(move |step| step * length / count)
        };
        for index in spread(mesh.positions.len()) {
            for value in mesh.positions[index] {
                mix(u64::from(value.to_bits()));
            }
        }
        for index in spread(mesh.triangles.len()) {
            for value in mesh.triangles[index] {
                mix(u64::from(value));
            }
        }
        for material in &mesh.materials {
            mix(u64::from(u32::from_le_bytes(material.color)));
            mix(u64::from(material.metallic.to_bits()) << 32
                | u64::from(material.roughness.to_bits()));
            let flags = [
                material.mipmaps,
                material.pixelated,
                material.unlit,
                material.translucent,
                material.alpha_blend,
                material.normal_green_down,
            ];
            mix(flags.iter().fold(
                u64::from(material.alpha_test.unwrap_or(0)) << 8,
                |bits, &flag| bits << 1 | u64::from(flag),
            ));
            mix(u64::from(material.emissive[0].to_bits()) << 32
                | u64::from(material.emissive[1].to_bits()));
            for texture in textures_of(material).into_iter().flatten() {
                mix(Arc::as_ptr(texture) as u64);
            }
        }
        Self {
            pointers: [
                mesh.positions.as_ptr() as usize,
                mesh.triangles.as_ptr() as usize,
                mesh.corner_normals.as_ptr() as usize,
                mesh.uvs.as_ptr() as usize,
                mesh.vertex_colors.as_ptr() as usize,
                mesh.triangle_colors.as_ptr() as usize,
                mesh.triangle_materials.as_ptr() as usize,
                mesh.materials.as_ptr() as usize,
            ],
            lengths: [
                mesh.positions.len(),
                mesh.triangles.len(),
                mesh.corner_normals.len(),
                mesh.corner_tangents.len(),
                mesh.vertex_colors.len(),
                mesh.vertex_lights.len(),
                mesh.triangle_colors.len(),
                mesh.uvs.len(),
                mesh.triangle_materials.len(),
                mesh.materials.len(),
            ],
            sample: hash,
        }
    }
}

fn textures_of(material: &Material) -> [Option<&Arc<Texture>>; 5] {
    [
        material.texture.as_ref(),
        material.normal_texture.as_ref(),
        material.metallic_roughness_texture.as_ref(),
        material.occlusion_texture.as_ref(),
        material.emissive_texture.as_ref(),
    ]
}

/// Floats a corner takes on the card.
const CORNER_FLOATS: usize = 22;

impl GpuRenderer {
    /// A renderer on `gpu`, falling back to a single-threaded trend-3d renderer.
    pub fn new(gpu: Arc<Gpu>) -> Self {
        Self {
            gpu,
            cpu: trend_3d::Renderer::new(),
            pipelines: None,
            mesh: None,
            textures: HashMap::new(),
            environment: None,
            plain: None,
            target: None,
            lost: false,
        }
    }

    /// Lets the fallback renderer use up to `threads` threads.
    pub fn with_cpu_threads(mut self, threads: usize) -> Self {
        self.cpu = trend_3d::Renderer::with_threads(threads);
        self
    }

    /// Whether the card has stopped answering, so that trend-3d draws from now on.
    pub fn is_lost(&self) -> bool {
        self.lost
    }

    /// The card this renderer draws on.
    pub fn gpu(&self) -> &Arc<Gpu> {
        &self.gpu
    }

    /// Sends the mesh to the card again at the next frame. Call it after changing a mesh's
    /// contents in place.
    pub fn forget_mesh(&mut self) {
        self.mesh = None;
    }

    /// Sends just `triangles` of `mesh` to the card again, for a mesh that keeps its size and
    /// its materials while some of its vertices move or change colour (figures walking about in
    /// a world, say). Much cheaper than [`GpuRenderer::forget_mesh`]. If the card does not yet
    /// hold this mesh, the next frame sends all of it anyway.
    pub fn update_triangles(&mut self, mesh: &Mesh, triangles: Range<usize>) {
        let Some(on_card) = self.mesh.as_mut() else {
            return;
        };
        let key = MeshKey::of(mesh);
        if key.lengths != on_card.key.lengths || key.pointers != on_card.key.pointers {
            return;
        }
        let layout = Layout::of(mesh);
        let mut run: Option<(u32, Vec<f32>)> = None;
        let send = |run: &mut Option<(u32, Vec<f32>)>| {
            if let Some((first, data)) = run.take() {
                let bytes: Vec<u8> = data.iter().flat_map(|value| value.to_le_bytes()).collect();
                let offset = u64::from(first) * (3 * CORNER_FLOATS * 4) as u64;
                self.gpu
                    .queue
                    .write_buffer(&on_card.vertices, offset, &bytes);
            }
        };
        let end = triangles.end.min(mesh.triangles.len());
        let range = triangles.start.min(end)..end;
        for (index, &slot) in range.clone().zip(&on_card.slots[range]) {
            if slot == u32::MAX {
                continue;
            }
            let follows = run.as_ref().is_some_and(|(first, data)| {
                first + (data.len() / (3 * CORNER_FLOATS)) as u32 == slot
            });
            if !follows {
                send(&mut run);
                run = Some((slot, Vec::new()));
            }
            if let Some((_, data)) = run.as_mut() {
                let before = data.len();
                if !corners_of(mesh, &layout, index, data) {
                    data.truncate(before);
                }
            }
        }
        send(&mut run);
        on_card.key = key;
    }

    /// Draws `mesh` as seen by `camera` into `target`, whose pixels have the physical shape
    /// `pixel_aspect`, exactly as [`trend_3d::Renderer::render`] does. Every pixel of `target` is
    /// written.
    pub fn render(
        &mut self,
        mesh: &Mesh,
        camera: &OrbitCamera,
        style: &RenderStyle,
        mut target: PixelViewMut<'_>,
        pixel_aspect: PixelAspect,
    ) -> FrameStats {
        if !self.lost && !self.gpu.has_failed() {
            match self.draw(mesh, camera, style, &mut target, pixel_aspect) {
                Ok(stats) if !self.gpu.has_failed() => return stats,
                _ => self.lost = true,
            }
        }
        self.cpu.render(mesh, camera, style, target, pixel_aspect)
    }

    // Two hundred lines to draw some triangles, which is a normal number for a GPU and an alarming
    // one for anything else. In order: make sure the mesh, textures and surroundings are on the
    // card (only when they change), fill in this frame's camera and lights, run the passes,
    // then copy the picture back, because a terminal cannot be handed a GPU texture no matter
    // how politely you ask.
    fn draw(
        &mut self,
        mesh: &Mesh,
        camera: &OrbitCamera,
        style: &RenderStyle,
        target: &mut PixelViewMut<'_>,
        pixel_aspect: PixelAspect,
    ) -> Result<FrameStats, String> {
        let (width, height) = (target.width(), target.height());
        let mut stats = FrameStats::default();
        if width == 0 || height == 0 {
            return Ok(stats);
        }
        stats.triangles = mesh.triangles.len();
        if self.pipelines.is_none() {
            self.pipelines = Some(self.build_pipelines());
        }
        let key = MeshKey::of(mesh);
        if self.mesh.as_ref().is_none_or(|current| current.key != key) {
            self.mesh = None;
            let uploaded = self.upload_mesh(mesh, key);
            self.mesh = Some(uploaded);
        }
        let environment = style.environment.clone();
        let surroundings_changed = match (&environment, &self.environment) {
            (Some(wanted), Some((have, _))) => !Arc::ptr_eq(wanted, have),
            (Some(_), None) => true,
            _ => false,
        };
        if surroundings_changed && let Some(wanted) = &environment {
            let baked = self.bake(wanted);
            self.environment = Some((Arc::clone(wanted), baked));
        }
        if self.plain.is_none() {
            self.plain = Some(self.bake_plain());
        }
        if self
            .target
            .as_ref()
            .is_none_or(|current| current.size != (width, height))
        {
            self.target = Some(self.make_target(width, height));
        }

        let device = &self.gpu.device;
        let queue = &self.gpu.queue;
        let pipelines = self.pipelines.as_ref().ok_or("no pipelines")?;
        let mesh_on_card = self.mesh.as_ref().ok_or("no mesh")?;
        let target_on_card = self.target.as_ref().ok_or("no target")?;
        let surroundings = match (&environment, &self.environment) {
            (Some(_), Some((_, baked))) => baked,
            _ => self.plain.as_ref().ok_or("no surroundings")?,
        };
        for (pass, buffer) in pipelines.frames.iter().enumerate() {
            let words = frame_uniform(mesh, camera, style, width, height, pixel_aspect, pass);
            let bytes: Vec<u8> = words.iter().flat_map(|value| value.to_le_bytes()).collect();
            queue.write_buffer(buffer, 0, &bytes);
        }
        let frame_groups: Vec<wgpu::BindGroup> = pipelines
            .frames
            .iter()
            .map(|buffer| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("trend-gpu scene frame"),
                    layout: &pipelines.frame_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&surroundings.radiance),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&surroundings.irradiance),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(&pipelines.sky),
                        },
                    ],
                })
            })
            .collect();

        let wire = style.mode == RenderMode::Wireframe;
        let mut commands = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("trend-gpu scene"),
        });
        {
            let mut pass = commands.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("trend-gpu scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_on_card.color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target_on_card.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&pipelines.backdrop);
            pass.set_bind_group(0, &frame_groups[0], &[]);
            pass.draw(0..3, 0..1);
            if !mesh_on_card.groups.is_empty() {
                pass.set_vertex_buffer(0, mesh_on_card.vertices.slice(..));
                let passes: &[usize] = if mesh_on_card.translucent && !wire {
                    &[0, 1]
                } else {
                    &[0]
                };
                for &which in passes {
                    pass.set_pipeline(if which == 0 {
                        &pipelines.solid
                    } else {
                        &pipelines.see_through
                    });
                    pass.set_bind_group(0, &frame_groups[which], &[]);
                    for (material, corners) in &mesh_on_card.groups {
                        let group = match material {
                            Some(index) if !wire => &mesh_on_card.materials[*index],
                            _ => &mesh_on_card.none,
                        };
                        pass.set_bind_group(1, group, &[]);
                        pass.draw(corners.clone(), 0..1);
                    }
                }
            }
        }
        commands.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target_on_card.color,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &target_on_card.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(target_on_card.row_bytes),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([commands.finish()]);
        let slice = target_on_card.readback.slice(..);
        let (sender, receiver) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| error.to_string())?;
        receiver
            .recv()
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string())?;
        {
            let data = slice
                .get_mapped_range()
                .map_err(|error| error.to_string())?;
            for y in 0..height {
                let start = (y * target_on_card.row_bytes) as usize;
                let source = &data[start..start + width as usize * 4];
                for (out, pixel) in target
                    .row_mut(y)
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(source.as_chunks::<4>().0)
                {
                    // Back from premultiplied to straight colour.
                    let alpha = u32::from(pixel[3]);
                    *out = match alpha {
                        255 => *pixel,
                        0 => [0; 4],
                        _ => {
                            let channel = |value: u8| {
                                ((u32::from(value) * 255 + alpha / 2) / alpha).min(255) as u8
                            };
                            [
                                channel(pixel[0]),
                                channel(pixel[1]),
                                channel(pixel[2]),
                                pixel[3],
                            ]
                        }
                    };
                }
            }
        }
        target_on_card.readback.unmap();
        Ok(stats)
    }

    // A render pipeline, filled out in full and in triplicate. wgpu wants every field of every
    // descriptor said out loud, including the ones everybody leaves at the default, so this is
    // mostly a form. The real decisions fit on a sticky note: the vertex layout matches
    // `corners_of`, the depth test keeps the nearest surface, and see-through surfaces get
    // blending switched on.
    fn build_pipelines(&self) -> Pipelines {
        let device = &self.gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("trend-gpu scene"),
            source: wgpu::ShaderSource::Wgsl(include_str!("scene.wgsl").into()),
        });
        let both = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
        let uniform = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: both,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let texture =
            |binding: u32, dimension: wgpu::TextureViewDimension| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: dimension,
                    multisampled: false,
                },
                count: None,
            };
        let sampler = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("trend-gpu scene frame"),
            entries: &[
                uniform(0),
                texture(1, wgpu::TextureViewDimension::D2Array),
                texture(2, wgpu::TextureViewDimension::D2),
                sampler(3),
            ],
        });
        let flat = wgpu::TextureViewDimension::D2;
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("trend-gpu scene material"),
            entries: &[
                uniform(0),
                texture(1, flat),
                texture(2, flat),
                texture(3, flat),
                texture(4, flat),
                texture(5, flat),
                sampler(6),
            ],
        });
        let backdrop_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("trend-gpu backdrop"),
            bind_group_layouts: &[Some(&frame_layout)],
            immediate_size: 0,
        });
        let surface_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("trend-gpu surfaces"),
            bind_group_layouts: &[Some(&frame_layout), Some(&material_layout)],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32x2,
            4 => Float32x4, 5 => Float32x3, 6 => Float32x3
        ];
        let corner = wgpu::VertexBufferLayout {
            array_stride: (CORNER_FLOATS * 4) as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attributes,
        };
        let depth = |write: bool, compare: wgpu::CompareFunction| wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(write),
            depth_compare: Some(compare),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        };
        let pipeline = |label: &str,
                        layout: &wgpu::PipelineLayout,
                        vertex: &str,
                        fragment: &str,
                        buffers: &[Option<wgpu::VertexBufferLayout<'_>>],
                        depth_state: wgpu::DepthStencilState,
                        blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(depth_state),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let backdrop = pipeline(
            "trend-gpu backdrop",
            &backdrop_layout,
            "whole",
            "backdrop",
            &[],
            depth(false, wgpu::CompareFunction::Always),
            None,
        );
        let solid = pipeline(
            "trend-gpu solid surfaces",
            &surface_layout,
            "vertex",
            "surface",
            &[Some(corner.clone())],
            depth(true, wgpu::CompareFunction::Greater),
            None,
        );
        let see_through = pipeline(
            "trend-gpu see-through surfaces",
            &surface_layout,
            "vertex",
            "surface",
            &[Some(corner.clone())],
            depth(false, wgpu::CompareFunction::Greater),
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );
        let frame_buffer = || {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("trend-gpu scene frame"),
                size: (FRAME_FLOATS * 4) as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let sky = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("trend-gpu sky"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let white = device
            .create_texture_with_data(
                &self.gpu.queue,
                &wgpu::TextureDescriptor {
                    label: Some("trend-gpu white"),
                    size: wgpu::Extent3d {
                        width: 1,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &[255; 4],
            )
            .create_view(&wgpu::TextureViewDescriptor::default());
        Pipelines {
            frame_layout,
            material_layout,
            backdrop,
            solid,
            see_through,
            frames: [frame_buffer(), frame_buffer()],
            sky,
            white,
        }
    }

    fn upload_mesh(&mut self, mesh: &Mesh, key: MeshKey) -> MeshOnCard {
        let layout = Layout::of(mesh);
        let mut slots = vec![u32::MAX; mesh.triangles.len()];
        // Triangles grouped by material, the ones with none last.
        let material_of = |index: usize| {
            mesh.triangle_materials
                .get(index)
                .map(|&material| material as usize)
                .filter(|&material| material < mesh.materials.len())
        };
        let mut order: Vec<usize> = (0..mesh.triangles.len()).collect();
        order.sort_by_key(|&index| material_of(index).unwrap_or(usize::MAX));
        let mut data: Vec<f32> = Vec::with_capacity(order.len() * 3 * CORNER_FLOATS);
        let mut groups: Vec<(Option<usize>, Range<u32>)> = Vec::new();
        for &index in &order {
            let material = material_of(index);
            let start = (data.len() / CORNER_FLOATS) as u32;
            if groups
                .last()
                .is_none_or(|(current, _)| *current != material)
            {
                groups.push((material, start..start));
            }
            if !corners_of(mesh, &layout, index, &mut data) {
                continue;
            }
            slots[index] = (data.len() / CORNER_FLOATS / 3 - 1) as u32;
            let end = (data.len() / CORNER_FLOATS) as u32;
            if let Some((_, range)) = groups.last_mut() {
                range.end = end;
            }
        }
        groups.retain(|(_, range)| !range.is_empty());
        let bytes: Vec<u8> = data.iter().flat_map(|value| value.to_le_bytes()).collect();
        let device = &self.gpu.device;
        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("trend-gpu mesh"),
            contents: if bytes.is_empty() { &[0; 4] } else { &bytes },
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });
        let materials: Vec<wgpu::BindGroup> = mesh
            .materials
            .iter()
            .map(|material| self.material_group(Some(material)))
            .collect();
        let none = self.material_group(None);
        MeshOnCard {
            key,
            vertices,
            slots,
            groups,
            materials,
            none,
            translucent: mesh.materials.iter().any(|material| material.translucent),
        }
    }

    fn texture_view(&mut self, texture: &Arc<Texture>) -> wgpu::TextureView {
        let key = Arc::as_ptr(texture) as usize;
        if let Some((_, view)) = self.textures.get(&key) {
            return view.clone();
        }
        let mut data = Vec::new();
        let mut levels = 0;
        while let Some((_, _, pixels)) = texture.level(levels) {
            data.extend_from_slice(pixels);
            levels += 1;
        }
        let view = self
            .gpu
            .device
            .create_texture_with_data(
                &self.gpu.queue,
                &wgpu::TextureDescriptor {
                    label: Some("trend-gpu texture"),
                    size: wgpu::Extent3d {
                        width: texture.width(),
                        height: texture.height(),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: levels.max(1),
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &data,
            )
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.textures
            .insert(key, (Arc::clone(texture), view.clone()));
        view
    }

    fn material_group(&mut self, material: Option<&Material>) -> wgpu::BindGroup {
        let views: Vec<wgpu::TextureView> = match material {
            Some(material) => textures_of(material)
                .into_iter()
                .map(|texture| match texture {
                    Some(texture) => self.texture_view(texture),
                    None => self.pipelines.as_ref().expect("pipelines").white.clone(),
                })
                .collect(),
            None => vec![self.pipelines.as_ref().expect("pipelines").white.clone(); 5],
        };
        let device = &self.gpu.device;
        let words: Vec<f32> = match material {
            None => vec![0.0; MATERIAL_FLOATS],
            Some(material) => {
                let on = |value: bool| if value { 1.0 } else { 0.0 };
                let color = linear_color(material.color);
                let textures = textures_of(material).map(|texture| on(texture.is_some()));
                vec![
                    color[0],
                    color[1],
                    color[2],
                    color[3],
                    material.emissive[0],
                    material.emissive[1],
                    material.emissive[2],
                    material.normal_scale,
                    material.metallic,
                    material.roughness,
                    material.occlusion_strength,
                    material.alpha_test.map_or(
                        if material.uses_alpha() {
                            128.0 / 255.0
                        } else {
                            -1.0
                        },
                        |test| f32::from(test) / 255.0,
                    ),
                    textures[0],
                    textures[1],
                    textures[2],
                    textures[3],
                    textures[4],
                    on(material.unlit),
                    on(material.pixelated),
                    on(material.mipmaps),
                    on(material.alpha_blend),
                    on(material.translucent),
                    on(material.normal_green_down),
                    1.0,
                ]
            }
        };
        let bytes: Vec<u8> = words.iter().flat_map(|value| value.to_le_bytes()).collect();
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("trend-gpu material"),
            contents: &bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let pixelated = material.is_some_and(|material| material.pixelated);
        let filter = if pixelated {
            wgpu::FilterMode::Nearest
        } else {
            wgpu::FilterMode::Linear
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("trend-gpu texels"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: filter,
            min_filter: filter,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let pipelines = self.pipelines.as_ref().expect("pipelines");
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: 0,
            resource: uniform.as_entire_binding(),
        }];
        for (index, view) in views.iter().enumerate() {
            entries.push(wgpu::BindGroupEntry {
                binding: index as u32 + 1,
                resource: wgpu::BindingResource::TextureView(view),
            });
        }
        entries.push(wgpu::BindGroupEntry {
            binding: 6,
            resource: wgpu::BindingResource::Sampler(&sampler),
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("trend-gpu material"),
            layout: &pipelines.material_layout,
            entries: &entries,
        })
    }

    /// The surroundings' light as pictures: six levels of reflection, sharp to blurred, and the
    /// soft light from every side.
    fn bake(&self, environment: &Environment) -> Surroundings {
        const WIDTH: u32 = 256;
        const HEIGHT: u32 = 128;
        let mut radiance = Vec::with_capacity((WIDTH * HEIGHT * 6 * 8) as usize);
        for level in 0..6 {
            let roughness = (level as f32 / 5.0).powi(2);
            for y in 0..HEIGHT {
                for x in 0..WIDTH {
                    let light = environment.radiance(direction(x, y, WIDTH, HEIGHT), roughness);
                    push_half(&mut radiance, light);
                }
            }
        }
        let (small_width, small_height) = (64, 32);
        let mut soft = Vec::with_capacity((small_width * small_height * 8) as usize);
        for y in 0..small_height {
            for x in 0..small_width {
                push_half(
                    &mut soft,
                    environment.irradiance(direction(x, y, small_width, small_height)),
                );
            }
        }
        self.surroundings(
            (WIDTH, HEIGHT, &radiance),
            (small_width, small_height, &soft),
        )
    }

    fn bake_plain(&self) -> Surroundings {
        let mut one = Vec::new();
        push_half(&mut one, [0.0; 3]);
        let six: Vec<u8> = one.iter().copied().cycle().take(one.len() * 6).collect();
        self.surroundings((1, 1, &six), (1, 1, &one))
    }

    fn surroundings(
        &self,
        radiance: (u32, u32, &[u8]),
        irradiance: (u32, u32, &[u8]),
    ) -> Surroundings {
        let device = &self.gpu.device;
        let make = |(width, height, data): (u32, u32, &[u8]), layers: u32| {
            device.create_texture_with_data(
                &self.gpu.queue,
                &wgpu::TextureDescriptor {
                    label: Some("trend-gpu surroundings"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: layers,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba16Float,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: Some(if layers > 1 {
                        wgpu::TextureViewDimension::D2Array
                    } else {
                        wgpu::TextureViewDimension::D2
                    }),
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                data,
            )
        };
        Surroundings {
            radiance: make(radiance, 6).create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            }),
            irradiance: make(irradiance, 1).create_view(&wgpu::TextureViewDescriptor::default()),
        }
    }

    fn make_target(&self, width: u32, height: u32) -> Target {
        let device = &self.gpu.device;
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = |format: wgpu::TextureFormat, usage: wgpu::TextureUsages| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("trend-gpu scene target"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let color = texture(
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let depth = texture(
            wgpu::TextureFormat::Depth32Float,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let row_bytes = (width * 4).div_ceil(256) * 256;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("trend-gpu scene readback"),
            size: u64::from(row_bytes) * u64::from(height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Target {
            size: (width, height),
            color_view: color.create_view(&wgpu::TextureViewDescriptor::default()),
            depth_view: depth.create_view(&wgpu::TextureViewDescriptor::default()),
            color,
            readback,
            row_bytes,
        }
    }
}

/// Which of a mesh's optional parts are there.
struct Layout {
    has_normals: bool,
    has_tangents: bool,
    has_uvs: bool,
    triangle_colors: bool,
    vertex_colors: bool,
    vertex_lights: bool,
}

impl Layout {
    fn of(mesh: &Mesh) -> Self {
        Self {
            has_normals: mesh.corner_normals.len() == mesh.triangles.len() * 3,
            has_tangents: mesh.corner_tangents.len() == mesh.triangles.len() * 3,
            has_uvs: mesh.uvs.len() == mesh.positions.len(),
            triangle_colors: mesh.triangle_colors.len() == mesh.triangles.len(),
            vertex_colors: mesh.vertex_colors.len() == mesh.positions.len(),
            vertex_lights: mesh.vertex_lights.len() == mesh.positions.len(),
        }
    }
}

/// Appends triangle `index`'s three corners as the card reads them. False (and nothing
/// appended) for a triangle that points past the mesh's vertices.
fn corners_of(mesh: &Mesh, layout: &Layout, index: usize, data: &mut Vec<f32>) -> bool {
    let triangle = mesh.triangles[index];
    let Layout {
        has_normals,
        has_tangents,
        has_uvs,
        triangle_colors,
        vertex_colors,
        vertex_lights,
    } = *layout;
    let Some(points) = triangle
        .iter()
        .map(|&vertex| mesh.positions.get(vertex as usize).copied())
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    let edge = |a: [f32; 3], b: [f32; 3]| [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let (u, v) = (edge(points[0], points[2]), edge(points[0], points[1]));
    let face = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    for corner in 0..3 {
        let vertex = triangle[corner] as usize;
        data.extend(points[corner]);
        data.extend(if has_normals {
            mesh.corner_normals[index * 3 + corner]
        } else {
            [0.0; 3]
        });
        data.extend(if has_tangents {
            mesh.corner_tangents[index * 3 + corner]
        } else {
            [0.0; 4]
        });
        data.extend(if has_uvs { mesh.uvs[vertex] } else { [0.0; 2] });
        let own = if triangle_colors {
            Some(mesh.triangle_colors[index])
        } else if vertex_colors {
            Some(mesh.vertex_colors[vertex])
        } else {
            None
        };
        data.extend(own.map_or([0.0, 0.0, 0.0, -1.0], linear_color));
        data.extend(if vertex_lights {
            mesh.vertex_lights[vertex]
        } else {
            [0.0; 3]
        });
        data.extend(face);
    }
    true
}

const FRAME_FLOATS: usize = 18 * 4;
const MATERIAL_FLOATS: usize = 6 * 4;

/// The direction at the centre of texel (x, y) of a `width` by `height` latitude-longitude
/// picture, as trend-3d maps them.
fn direction(x: u32, y: u32, width: u32, height: u32) -> [f32; 3] {
    let u = (x as f32 + 0.5) / width as f32;
    let v = (y as f32 + 0.5) / height as f32;
    let phi = (u - 0.5) * std::f32::consts::TAU;
    let theta = v * std::f32::consts::PI;
    [
        theta.sin() * phi.sin(),
        theta.cos(),
        -theta.sin() * phi.cos(),
    ]
}

/// Appends a linear colour as four half floats.
fn push_half(out: &mut Vec<u8>, color: [f32; 3]) {
    for value in [color[0], color[1], color[2], 1.0] {
        out.extend(half(value).to_le_bytes());
    }
}

/// A 32-bit float as the nearest 16-bit one (finite, non-negative values, as light is).
fn half(value: f32) -> u16 {
    let value = if value.is_finite() {
        value.clamp(0.0, 65_504.0)
    } else {
        0.0
    };
    let bits = value.to_bits();
    let exponent = ((bits >> 23) & 0xFF) as i32 - 127 + 15;
    let mantissa = bits & 0x7F_FFFF;
    if exponent <= 0 {
        if exponent < -10 {
            return 0;
        }
        let mantissa = mantissa | 0x80_0000;
        let shift = (14 - exponent) as u32;
        return ((mantissa + (1 << (shift - 1))) >> shift) as u16;
    }
    let rounded = (exponent as u32) << 10 | (mantissa + 0x1000) >> 13;
    rounded.min(0x7BFF) as u16
}

fn srgb_to_linear(value: u8) -> f32 {
    let value = f32::from(value) / 255.0;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_color(color: [u8; 4]) -> [f32; 4] {
    [
        srgb_to_linear(color[0]),
        srgb_to_linear(color[1]),
        srgb_to_linear(color[2]),
        f32::from(color[3]) / 255.0,
    ]
}

/// trend-3d's light direction, in view space.
fn light_direction(azimuth: f32, elevation: f32) -> [f32; 3] {
    let (azimuth, elevation) = (azimuth.to_radians(), elevation.to_radians());
    let direction = [
        azimuth.sin() * elevation.cos(),
        elevation.sin(),
        -azimuth.cos() * elevation.cos(),
    ];
    let length = (direction[0].powi(2) + direction[1].powi(2) + direction[2].powi(2)).sqrt();
    if length > 0.0 && length.is_finite() {
        direction.map(|value| value / length)
    } else {
        [0.0, 0.0, -1.0]
    }
}

/// trend-3d's wireframe surface: a dim tone of the background.
fn wire_surface(background: Background) -> [u8; 4] {
    let average = match background {
        Background::Solid(color) => color,
        Background::Gradient { top, bottom } => std::array::from_fn(|channel| {
            ((u16::from(top[channel]) + u16::from(bottom[channel])) / 2) as u8
        }),
        _ => [24, 26, 30],
    };
    let [r, g, b] = average.map(|channel| channel.saturating_add(36));
    [r, g, b, 255]
}

#[allow(clippy::too_many_arguments)]
fn frame_uniform(
    mesh: &Mesh,
    camera: &OrbitCamera,
    style: &RenderStyle,
    width: u32,
    height: u32,
    pixel_aspect: PixelAspect,
    pass: usize,
) -> Vec<f32> {
    let basis = camera.basis();
    let [right, up, forward] = [basis.right, basis.up, basis.forward];
    let cross = [
        right[1] * up[2] - right[2] * up[1],
        right[2] * up[0] - right[0] * up[2],
        right[0] * up[1] - right[1] * up[0],
    ];
    let handedness = if cross[0] * forward[0] + cross[1] * forward[1] + cross[2] * forward[2] < 0.0
    {
        -1.0
    } else {
        1.0
    };
    let focal_y = height as f32 * 0.5 / (camera.fov_y * 0.5).tan();
    let pixel_width = pixel_aspect.width as f32 / pixel_aspect.height.max(1) as f32;
    let light = style
        .light
        .color
        .map(|channel| srgb_to_linear(channel) * style.light.intensity.max(0.0));
    let to_light = light_direction(style.light.azimuth, style.light.elevation);
    let (sin, cos) = style.environment_rotation.sin_cos();
    let on = |value: bool| if value { 1.0 } else { 0.0 };
    let base = linear_color([
        style.base_color[0],
        style.base_color[1],
        style.base_color[2],
        255,
    ]);
    let wire = linear_color(wire_surface(style.background));
    let edge = if style.mode == RenderMode::Wireframe {
        style.wire_color
    } else {
        style.edge_color
    }
    .map(f32::from);
    let fog = style.fog;
    let fog_color = fog.map_or([0.0; 3], |fog| fog.color.map(f32::from));
    let (kind, blur, top, bottom) = match style.background {
        Background::Transparent => (0.0, 0.0, [0; 3], [0; 3]),
        Background::Solid(color) => (1.0, 0.0, color, color),
        Background::Gradient { top, bottom } => (2.0, 0.0, top, bottom),
        Background::Environment { blur } => (3.0, blur, [52, 58, 66], [22, 24, 28]),
        _ => (0.0, 0.0, [0; 3], [0; 3]),
    };
    let mode = match style.mode {
        RenderMode::Shaded => 0.0,
        RenderMode::ShadedEdges => 1.0,
        _ => 2.0,
    };
    let vertex_lights = style.baked_light > 0.0 && mesh.vertex_lights.len() == mesh.positions.len();
    let has_tangents = mesh.corner_tangents.len() == mesh.triangles.len() * 3;
    vec![
        right[0],
        right[1],
        right[2],
        handedness,
        up[0],
        up[1],
        up[2],
        0.0,
        forward[0],
        forward[1],
        forward[2],
        0.0,
        basis.eye[0],
        basis.eye[1],
        basis.eye[2],
        camera.near(),
        focal_y / pixel_width,
        focal_y,
        width as f32 * 0.5,
        height as f32 * 0.5,
        width as f32,
        height as f32,
        0.0,
        0.0,
        to_light[0],
        to_light[1],
        to_light[2],
        style.exposure.max(0.0),
        light[0],
        light[1],
        light[2],
        style.environment_strength.max(0.0),
        sin,
        cos,
        on(camera.up == UpAxis::Z),
        on(style.environment.is_some()),
        base[0],
        base[1],
        base[2],
        style.baked_light,
        wire[0],
        wire[1],
        wire[2],
        1.0,
        edge[0],
        edge[1],
        edge[2],
        style.edge_width.max(0.1),
        fog_color[0],
        fog_color[1],
        fog_color[2],
        on(fog.is_some()),
        fog.map_or(0.0, |fog| fog.start),
        fog.map_or(1.0, |fog| fog.end),
        on(fog.is_some_and(|fog| fog.into_background)),
        0.0,
        f32::from(top[0]),
        f32::from(top[1]),
        f32::from(top[2]),
        0.0,
        f32::from(bottom[0]),
        f32::from(bottom[1]),
        f32::from(bottom[2]),
        0.0,
        kind,
        blur,
        mode,
        on(style.shading == Shading::Flat),
        on(style.cull_back_faces),
        on(vertex_lights),
        pass as f32,
        on(has_tangents),
    ]
}
