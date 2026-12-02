use web_sys::HtmlCanvasElement;
use wgpu::util::{BufferInitDescriptor, DeviceExt};

use crate::camera::{Camera, ViewUniform};
use crate::error::{Error, Result};
use crate::mesh::{Batch, Mesh, Vertex};
use crate::overlay::{LevelOverlay, Marker, Segment};

const CLEAR_COLOR: wgpu::Color = wgpu::Color {
    r: 0.06,
    g: 0.07,
    b: 0.09,
    a: 1.0,
};
const VERTEX_ATTRS: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Unorm8x4];

const MARKER_ATTRS: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Unorm8x4, 2 => Float32];
const SEGMENT_ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
    0 => Float32x2,
    1 => Float32x2,
    2 => Unorm8x4,
    3 => Float32
];

struct GpuInstances {
    buffer: wgpu::Buffer,
    count: u32,
}

struct GpuOverlay {
    ordinal: i32,
    segments: Option<GpuInstances>,
    markers: Option<GpuInstances>,
}

struct GpuBatch {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
}

struct GpuLevel {
    ordinal: i32,
    fills: Option<GpuBatch>,
    lines: Option<GpuBatch>,
}

pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    fill_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    segment_pipeline: wgpu::RenderPipeline,
    marker_pipeline: wgpu::RenderPipeline,
    view_buffer: wgpu::Buffer,
    view_bind_group: wgpu::BindGroup,
    levels: Box<[GpuLevel]>,
    overlay: Box<[GpuOverlay]>,
}

impl Renderer {
    pub async fn new(canvas: HtmlCanvasElement) -> Result<Self> {
        let (width, height) = (canvas.width().max(1), canvas.height().max(1));

        let instance = wgpu::Instance::new(
            wgpu::InstanceDescriptor::new_without_display_handle(),
        );
        let surface =
            instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await?;

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await?;

        let mut config = surface
            .get_default_config(&adapter, width, height)
            .ok_or(Error::UnsupportedSurface)?;
        // Vertex colors are authored in sRGB bytes, so draw into a non-sRGB format as-is.
        if let Some(format) = surface
            .get_capabilities(&adapter)
            .formats
            .into_iter()
            .find(|f| !f.is_srgb())
        {
            config.format = format;
        }
        surface.configure(&device, &config);

        let view_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("view"),
            size: std::mem::size_of::<ViewUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("view layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let view_bind_group =
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("view"),
                layout: &bind_group_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: view_buffer.as_entire_binding(),
                }],
            });

        let fill_pipeline = create_pipeline(
            &device,
            &bind_group_layout,
            config.format,
            wgpu::PrimitiveTopology::TriangleList,
        );
        let line_pipeline = create_pipeline(
            &device,
            &bind_group_layout,
            config.format,
            wgpu::PrimitiveTopology::LineList,
        );

        let segment_pipeline = create_instanced_pipeline(
            &device,
            &bind_group_layout,
            config.format,
            "vs_segment",
            "fs_main",
            wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<Segment>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &SEGMENT_ATTRS,
            },
        );
        let marker_pipeline = create_instanced_pipeline(
            &device,
            &bind_group_layout,
            config.format,
            "vs_marker",
            "fs_marker",
            wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<Marker>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &MARKER_ATTRS,
            },
        );

        Ok(Self {
            surface,
            device,
            queue,
            config,
            fill_pipeline,
            line_pipeline,
            segment_pipeline,
            marker_pipeline,
            view_buffer,
            view_bind_group,
            levels: Box::default(),
            overlay: Box::default(),
        })
    }

    pub fn set_mesh(&mut self, mesh: &Mesh) {
        self.levels = mesh
            .levels
            .iter()
            .map(|level| GpuLevel {
                ordinal: level.ordinal,
                fills: self.upload(&level.fills),
                lines: self.upload(&level.lines),
            })
            .collect();
    }

    pub fn set_overlay(&mut self, overlay: &[LevelOverlay]) {
        log::debug!("uploading overlay for {} level(s)", overlay.len());
        self.overlay = overlay
            .iter()
            .map(|level| GpuOverlay {
                ordinal: level.ordinal,
                segments: self.upload_instances(&level.segments),
                markers: self.upload_instances(&level.markers),
            })
            .collect();
    }

    fn upload_instances<T: bytemuck::Pod>(
        &self,
        instances: &[T],
    ) -> Option<GpuInstances> {
        if instances.is_empty() {
            return None;
        }
        Some(GpuInstances {
            buffer: self.device.create_buffer_init(&BufferInitDescriptor {
                label: Some("instances"),
                contents: bytemuck::cast_slice(instances),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            count: instances.len() as u32,
        })
    }

    fn upload(&self, batch: &Batch) -> Option<GpuBatch> {
        if batch.indices.is_empty() {
            return None;
        }
        Some(GpuBatch {
            vertices: self.device.create_buffer_init(&BufferInitDescriptor {
                label: Some("vertices"),
                contents: bytemuck::cast_slice(&batch.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            indices: self.device.create_buffer_init(&BufferInitDescriptor {
                label: Some("indices"),
                contents: bytemuck::cast_slice(&batch.indices),
                usage: wgpu::BufferUsages::INDEX,
            }),
            index_count: batch.indices.len() as u32,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.config.width = width.max(1);
        self.config.height = height.max(1);
        self.surface.configure(&self.device, &self.config);
    }

    pub fn render(&self, camera: &Camera, level: i32) -> Result<()> {
        use wgpu::CurrentSurfaceTexture as Frame;

        let frame = match self.surface.get_current_texture() {
            Frame::Success(frame) | Frame::Suboptimal(frame) => frame,
            Frame::Outdated | Frame::Lost => {
                self.surface.configure(&self.device, &self.config);
                return Ok(());
            }
            Frame::Timeout | Frame::Occluded => return Ok(()),
            Frame::Validation => return Err(Error::SurfaceValidation),
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        self.queue.write_buffer(
            &self.view_buffer,
            0,
            bytemuck::bytes_of(&camera.uniform()),
        );

        let mut encoder =
            self.device.create_command_encoder(&Default::default());
        {
            let mut pass =
                encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("map"),
                    color_attachments: &[Some(
                        wgpu::RenderPassColorAttachment {
                            view: &view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(CLEAR_COLOR),
                                store: wgpu::StoreOp::Store,
                            },
                            depth_slice: None,
                        },
                    )],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            if let Some(level) = self.levels.iter().find(|l| l.ordinal == level)
            {
                pass.set_bind_group(0, &self.view_bind_group, &[]);
                for (pipeline, batch) in [
                    (&self.fill_pipeline, &level.fills),
                    (&self.line_pipeline, &level.lines),
                ] {
                    let Some(batch) = batch else { continue };
                    pass.set_pipeline(pipeline);
                    pass.set_vertex_buffer(0, batch.vertices.slice(..));
                    pass.set_index_buffer(
                        batch.indices.slice(..),
                        wgpu::IndexFormat::Uint32,
                    );
                    pass.draw_indexed(0..batch.index_count, 0, 0..1);
                }
            }
            if let Some(overlay) =
                self.overlay.iter().find(|o| o.ordinal == level)
            {
                for (pipeline, instances) in [
                    (&self.segment_pipeline, &overlay.segments),
                    (&self.marker_pipeline, &overlay.markers),
                ] {
                    let Some(instances) = instances else { continue };
                    pass.set_pipeline(pipeline);
                    pass.set_vertex_buffer(0, instances.buffer.slice(..));
                    pass.draw(0..6, 0..instances.count);
                }
            }
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
        Ok(())
    }
}

fn create_pipeline(
    device: &wgpu::Device,
    bind_group_layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    topology: wgpu::PrimitiveTopology,
) -> wgpu::RenderPipeline {
    let shader =
        device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
    let layout =
        device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(bind_group_layout)],
            immediate_size: 0,
        });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("map"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &VERTEX_ATTRS,
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(format.into())],
        }),
        primitive: wgpu::PrimitiveState {
            topology,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn create_instanced_pipeline(
    device: &wgpu::Device,
    bind_group_layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    vertex_entry: &str,
    fragment_entry: &str,
    instance_layout: wgpu::VertexBufferLayout,
) -> wgpu::RenderPipeline {
    let shader =
        device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
    let layout =
        device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(bind_group_layout)],
            immediate_size: 0,
        });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(vertex_entry),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some(vertex_entry),
            compilation_options: Default::default(),
            buffers: &[Some(instance_layout)],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(fragment_entry),
            compilation_options: Default::default(),
            targets: &[Some(format.into())],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}
