mod pipelines;
mod upload;
use pipelines::{create_instanced_pipeline, create_pipeline};
use web_sys::HtmlCanvasElement;
use wgpu::util::{BufferInitDescriptor, DeviceExt};

use crate::camera::{Camera, ViewUniform};
use crate::error::{Error, Result};
use crate::mesh::{Batch, Mesh, Vertex};
use crate::overlay::{LevelOverlay, Marker, Segment};

use crate::palette::{Palette, Slot};
const VERTEX_ATTRS: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Uint32, 2 => Float32x2];

const MARKER_ATTRS: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Uint32, 2 => Float32];
const SEGMENT_ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
    0 => Float32x2,
    1 => Float32x2,
    2 => Uint32,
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
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    fill_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    segment_pipeline: wgpu::RenderPipeline,
    marker_pipeline: wgpu::RenderPipeline,
    view_buffer: wgpu::Buffer,
    palette_buffer: wgpu::Buffer,
    background: wgpu::Color,
    view_bind_group: wgpu::BindGroup,
    levels: Box<[GpuLevel]>,
    overlay: Box<[GpuOverlay]>,
}

fn background(palette: &Palette) -> wgpu::Color {
    let [r, g, b, a] = palette.0[Slot::Background as usize].map(f64::from);
    wgpu::Color { r, g, b, a }
}

impl Renderer {
    pub fn set_palette(&mut self, palette: &Palette) {
        self.background = background(palette);
        self.queue.write_buffer(
            &self.palette_buffer,
            0,
            bytemuck::cast_slice(&palette.0),
        );
    }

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

        let palette = Palette::default();
        let palette_buffer = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("map colors"),
            contents: bytemuck::cast_slice(&palette.0),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let uniform = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("view layout"),
                entries: &[uniform(0), uniform(1)],
            });

        let view_bind_group =
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("view"),
                layout: &bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: view_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: palette_buffer.as_entire_binding(),
                    },
                ],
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
            instance,
            surface,
            device,
            queue,
            config,
            fill_pipeline,
            line_pipeline,
            segment_pipeline,
            marker_pipeline,
            view_buffer,
            palette_buffer,
            background: background(&palette),
            view_bind_group,
            levels: Box::default(),
            overlay: Box::default(),
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.config.width = width.max(1);
        self.config.height = height.max(1);
        self.surface.configure(&self.device, &self.config);
    }

    pub fn render(
        &mut self,
        camera: &Camera,
        level: i32,
        canvas: &HtmlCanvasElement,
    ) -> Result<()> {
        use wgpu::CurrentSurfaceTexture as Frame;

        let acquired = match self.surface.get_current_texture() {
            Frame::Outdated => {
                self.surface.configure(&self.device, &self.config);
                self.surface.get_current_texture()
            }
            Frame::Lost => {
                self.surface = self.instance.create_surface(
                    wgpu::SurfaceTarget::Canvas(canvas.clone()),
                )?;
                self.surface.configure(&self.device, &self.config);
                self.surface.get_current_texture()
            }
            frame => frame,
        };
        let frame = match acquired {
            Frame::Success(frame) | Frame::Suboptimal(frame) => frame,
            Frame::Outdated | Frame::Lost => {
                return Err(Error::SurfaceUnavailable);
            }
            Frame::Timeout | Frame::Occluded => return Ok(()),
            Frame::Validation => return Err(Error::SurfaceValidation),
        };
        let view =
            frame.texture.create_view(&wgpu::TextureViewDescriptor::default());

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
                                load: wgpu::LoadOp::Clear(self.background),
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
            pass.set_bind_group(0, &self.view_bind_group, &[]);
            if let Some(level) = self.levels.iter().find(|l| l.ordinal == level)
            {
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
