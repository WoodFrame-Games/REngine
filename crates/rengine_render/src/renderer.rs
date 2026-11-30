//! WebGPU renderer: lit meshes, depth buffer, dynamic model uniforms.
//! Games and the editor share this device, swap chain and pipeline.

use crate::mesh::{GpuMesh, Mesh, Vertex};
use rengine_core::{Error, Mat4, Result, Vec3};
use std::borrow::Cow;
use std::num::NonZeroU64;
use std::sync::Arc;
use winit::window::Window;

pub const MAX_DRAWS: usize = 256;
const MODEL_STRIDE: u64 = 256;
const UNIFORM_SIZE: u64 = 96;

const LIT_SHADER: &str = r#"
struct Camera {
    view_proj: mat4x4<f32>,
    position: vec4<f32>,
    light: vec4<f32>,
};

struct Model {
    transform: mat4x4<f32>,
    color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var<uniform> model: Model;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
};

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) world: vec3<f32>,
};

@vertex
fn vs(input: VertexIn) -> VertexOut {
    let world = model.transform * vec4<f32>(input.position, 1.0);
    var out: VertexOut;
    out.clip = camera.view_proj * world;
    out.normal = normalize((model.transform * vec4<f32>(input.normal, 0.0)).xyz);
    out.world = world.xyz;
    return out;
}

@fragment
fn fs(input: VertexOut) -> @location(0) vec4<f32> {
    let normal = normalize(input.normal);
    let light_dir = normalize(camera.light.xyz);
    let diffuse = max(dot(normal, light_dir), 0.0) * camera.light.w;
    let view_dir = normalize(camera.position.xyz - input.world);
    let halfway = normalize(view_dir + light_dir);
    let specular = pow(max(dot(normal, halfway), 0.0), 32.0) * 0.25;
    let lit = 0.22 + diffuse;
    return vec4<f32>(model.color.rgb * lit + vec3<f32>(specular), model.color.a);
}
"#;

/// One mesh instance in the current frame.
#[derive(Clone, Copy, Debug)]
pub struct Draw {
    pub mesh: usize,
    pub model: Mat4,
    pub color: [f32; 4],
}

/// Camera and light for one frame. `light.xyz` points toward the light source,
/// `light.w` is its intensity.
#[derive(Clone, Copy, Debug)]
pub struct CameraUniform {
    pub view_proj: Mat4,
    pub position: Vec3,
    pub light: [f32; 4],
}

impl Default for CameraUniform {
    fn default() -> Self {
        Self {
            view_proj: Mat4::IDENTITY,
            position: Vec3::ZERO,
            light: [-0.4, 1.0, 0.6, 0.85],
        }
    }
}

#[derive(Clone, Debug)]
pub struct Frame {
    pub camera: CameraUniform,
    pub draws: Vec<Draw>,
}

fn bytes_from_floats(values: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(values.len() * 4);
    for value in values {
        bytes.extend_from_slice(&value.to_ne_bytes());
    }
    bytes
}

fn bytes_from_u32(values: &[u32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(values.len() * 4);
    for value in values {
        bytes.extend_from_slice(&value.to_ne_bytes());
    }
    bytes
}

fn to_uniform_bytes(matrix: Mat4, first: [f32; 4], second: [f32; 4]) -> Vec<u8> {
    let mut values = [0.0f32; 24];
    for (column, col) in matrix.columns.iter().enumerate() {
        for (row, value) in col.iter().enumerate() {
            values[column * 4 + row] = *value;
        }
    }
    values[16..20].copy_from_slice(&first);
    values[20..].copy_from_slice(&second);
    bytes_from_floats(&values)
}

fn create_depth_texture(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("rengine depth"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

pub struct Renderer {
    surface: wgpu::Surface<'static>,
    window: Arc<Window>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    depth_texture: wgpu::Texture,
    depth_view: wgpu::TextureView,
    camera_buffer: wgpu::Buffer,
    model_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    pipeline: wgpu::RenderPipeline,
    meshes: Vec<GpuMesh>,
}

impl Renderer {
    /// Blocking constructor for a winit window. Safe to call once per window.
    pub fn new(window: Arc<Window>) -> Result<Self> {
        let size = window.inner_size();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| Error::RendererInit(format!("surface creation failed: {e}")))?;

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .ok_or_else(|| Error::RendererInit("no compatible GPU adapter found".to_string()))?;

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("rengine device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
            },
            None,
        ))
        .map_err(|e| Error::RendererInit(format!("device request failed: {e}")))?;

        let capabilities = surface.get_capabilities(&adapter);
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(capabilities.formats[0]);
        let present_mode = if capabilities
            .present_modes
            .contains(&wgpu::PresentMode::Fifo)
        {
            wgpu::PresentMode::Fifo
        } else {
            capabilities.present_modes[0]
        };

        let width = size.width.max(1);
        let height = size.height.max(1);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: Vec::new(),
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let (depth_texture, depth_view) = create_depth_texture(&device, width, height);

        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera uniform"),
            size: 128,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let default_camera = CameraUniform::default();
        queue.write_buffer(
            &camera_buffer,
            0,
            &to_uniform_bytes(
                default_camera.view_proj,
                [
                    default_camera.position.x,
                    default_camera.position.y,
                    default_camera.position.z,
                    1.0,
                ],
                default_camera.light,
            ),
        );

        let model_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("model uniforms"),
            size: MODEL_STRIDE * MAX_DRAWS as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("lit bind group layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(UNIFORM_SIZE),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: NonZeroU64::new(UNIFORM_SIZE),
                    },
                    count: None,
                },
            ],
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lit bind group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &camera_buffer,
                        offset: 0,
                        size: NonZeroU64::new(UNIFORM_SIZE),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &model_buffer,
                        offset: 0,
                        size: NonZeroU64::new(UNIFORM_SIZE),
                    }),
                },
            ],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rengine lit shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(LIT_SHADER)),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("lit pipeline layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("lit pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs",
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x3,
                            offset: 0,
                            shader_location: 0,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x3,
                            offset: 12,
                            shader_location: 1,
                        },
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs",
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                // WebGPU flips Y between clip space and framebuffer, so the
                // default CCW front-face rule would cull every outward face.
                // Depth testing already hides the interior.
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        Ok(Self {
            surface,
            window,
            device,
            queue,
            config,
            depth_texture,
            depth_view,
            camera_buffer,
            model_buffer,
            bind_group,
            pipeline,
            meshes: Vec::new(),
        })
    }

    pub fn window(&self) -> &Window {
        &self.window
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn surface(&self) -> &wgpu::Surface<'static> {
        &self.surface
    }

    pub fn config(&self) -> &wgpu::SurfaceConfiguration {
        &self.config
    }

    /// Half extents of an uploaded mesh, used for picking in editors.
    pub fn mesh_half_extents(&self, mesh: usize) -> Option<[f32; 3]> {
        self.meshes.get(mesh).map(|mesh| mesh.half_extents)
    }

    pub fn depth_view(&self) -> &wgpu::TextureView {
        &self.depth_view
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        let (texture, view) = create_depth_texture(&self.device, width, height);
        self.depth_texture = texture;
        self.depth_view = view;
    }

    pub fn set_camera(&mut self, camera: CameraUniform) {
        self.queue.write_buffer(
            &self.camera_buffer,
            0,
            &to_uniform_bytes(
                camera.view_proj,
                [camera.position.x, camera.position.y, camera.position.z, 1.0],
                camera.light,
            ),
        );
    }

    /// Upload a mesh once and keep its handle for the lifetime of the renderer.
    pub fn upload_mesh(&mut self, mesh: &Mesh) -> usize {
        let mut vertex_data = Vec::with_capacity(mesh.vertices.len() * 24);
        for vertex in &mesh.vertices {
            for value in vertex.position {
                vertex_data.extend_from_slice(&value.to_ne_bytes());
            }
            for value in vertex.normal {
                vertex_data.extend_from_slice(&value.to_ne_bytes());
            }
        }
        let index_data = bytes_from_u32(&mesh.indices);

        let vertex_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh vertices"),
            size: (vertex_data.len().max(4)) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&vertex_buffer, 0, &vertex_data);

        let index_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh indices"),
            size: (index_data.len().max(4)) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&index_buffer, 0, &index_data);

        let handle = self.meshes.len();
        self.meshes.push(GpuMesh {
            vertex_buffer,
            index_buffer,
            index_count: mesh.indices.len() as u32,
            half_extents: GpuMesh::half_extents(&mesh.vertices),
        });
        handle
    }

    /// Draw all mesh instances into an externally owned render pass.
    pub fn draw_scene<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, draws: &[Draw]) {
        pass.set_pipeline(&self.pipeline);
        for (index, draw) in draws.iter().take(MAX_DRAWS).enumerate() {
            let Some(mesh) = self.meshes.get(draw.mesh) else {
                continue;
            };
            self.queue.write_buffer(
                &self.model_buffer,
                index as u64 * MODEL_STRIDE,
                &to_uniform_bytes(draw.model, draw.color, [0.0; 4]),
            );
            pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
            pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.set_bind_group(0, &self.bind_group, &[index as u32 * MODEL_STRIDE as u32]);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
    }

    /// Full frame for standalone examples. The editor uses `draw_scene` instead.
    pub fn render(&mut self, frame: &Frame) {
        self.set_camera(frame.camera);
        let surface_texture = match self.surface.get_current_texture() {
            Ok(texture) => texture,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                let config = self.config.clone();
                self.resize(config.width, config.height);
                return;
            }
            Err(error) => {
                eprintln!("[rengine] swap chain error: {error:?}");
                return;
            }
        };
        let view = surface_texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rengine encoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rengine pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.055,
                            g: 0.067,
                            b: 0.094,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            self.draw_scene(&mut pass, &frame.draws);
        }
        self.queue.submit(Some(encoder.finish()));
        surface_texture.present();
    }
}
