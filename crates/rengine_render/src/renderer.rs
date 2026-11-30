//! WebGPU renderer: lit + textured meshes, directional shadows, dynamic
//! model uniforms. Shared by games and the editor.

use crate::mesh::{gizmo, GpuMesh, Mesh, Vertex};
use rengine_core::{Error, Mat4, Result, Vec3};
use std::borrow::Cow;
use std::num::NonZeroU64;
use std::sync::Arc;
use winit::window::Window;

pub const MAX_DRAWS: usize = 256;
pub const SHADOW_SIZE: u32 = 2048;
const MODEL_STRIDE: u64 = 256;
const CAMERA_SIZE: u64 = 176;
const MODEL_SIZE: u64 = 96;
const LIGHT_SIZE: u64 = 64;

const MAIN_SHADER: &str = r#"
struct Camera {
    view_proj: mat4x4<f32>,
    position: vec4<f32>,
    light: vec4<f32>,
    light_position: vec4<f32>,
    light_view_proj: mat4x4<f32>,
};

struct Model {
    transform: mat4x4<f32>,
    color: vec4<f32>,
    flags: vec4<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var<uniform> model: Model;
@group(1) @binding(0) var color_texture: texture_2d<f32>;
@group(1) @binding(1) var color_sampler: sampler;
@group(1) @binding(2) var shadow_texture: texture_depth_2d;
@group(1) @binding(3) var shadow_sampler: sampler_comparison;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) world: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) shadow: vec3<f32>,
};

@vertex
fn vs(input: VertexIn) -> VertexOut {
    let world = model.transform * vec4<f32>(input.position, 1.0);
    var out: VertexOut;
    out.clip = camera.view_proj * world;
    out.normal = normalize((model.transform * vec4<f32>(input.normal, 0.0)).xyz);
    out.world = world.xyz;
    out.uv = input.uv;
    let light_clip = camera.light_view_proj * world;
    out.shadow = light_clip.xyz / light_clip.w;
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

    let shadow_uv = vec2<f32>(input.shadow.x * 0.5 + 0.5, 0.5 - input.shadow.y * 0.5);
    let clamped = clamp(shadow_uv, vec2<f32>(0.0), vec2<f32>(1.0));
    let sampled = textureSampleCompare(
        shadow_texture,
        shadow_sampler,
        clamped,
        input.shadow.z - 0.001,
    );
    let inside = step(0.0, shadow_uv.x) * step(shadow_uv.x, 1.0)
        * step(0.0, shadow_uv.y) * step(shadow_uv.y, 1.0)
        * step(input.shadow.z, 1.0);
    let shadow = mix(1.0, sampled, inside);

    let texel = textureSample(color_texture, color_sampler, input.uv);
    let base = mix(vec3<f32>(1.0), texel.rgb, model.flags.x);
    let lit = 0.22 + diffuse * shadow;
    return vec4<f32>(model.color.rgb * base * lit + vec3<f32>(specular * shadow), model.color.a);
}
"#;

const GIZMO_SHADER: &str = r#"
struct Model {
    transform: mat4x4<f32>,
    color: vec4<f32>,
    flags: vec4<f32>,
};

@group(0) @binding(0) var<uniform> model: Model;

@vertex
fn vs(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    return model.transform * vec4<f32>(position, 1.0);
}

@fragment
fn fs() -> @location(0) vec4<f32> {
    return model.color;
}
"#;

const SHADOW_SHADER: &str = r#"
struct Light {
    view_proj: mat4x4<f32>,
};

struct Model {
    transform: mat4x4<f32>,
    color: vec4<f32>,
    flags: vec4<f32>,
};

@group(0) @binding(0) var<uniform> light: Light;
@group(0) @binding(1) var<uniform> model: Model;

@vertex
fn vs(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    return light.view_proj * model.transform * vec4<f32>(position, 1.0);
}
"#;

#[derive(Clone, Copy, Debug)]
pub struct GizmoDraw {
    /// Index into the renderer's private gizmo mesh list.
    pub mesh: usize,
    pub model: Mat4,
    pub color: [f32; 4],
}

impl GizmoDraw {
    pub fn new(mesh: usize, model: Mat4, color: [f32; 4]) -> Self {
        Self { mesh, model, color }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Draw {
    pub mesh: usize,
    pub model: Mat4,
    pub color: [f32; 4],
    /// 0 is the built-in white texture.
    pub texture: usize,
}

impl Draw {
    pub fn new(mesh: usize, model: Mat4, color: [f32; 4]) -> Self {
        Self {
            mesh,
            model,
            color,
            texture: 0,
        }
    }

    pub fn with_texture(mut self, texture: usize) -> Self {
        self.texture = texture;
        self
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CameraUniform {
    pub view_proj: Mat4,
    pub position: Vec3,
    pub light: [f32; 4],
    /// World position of the light source (used for the shadow camera).
    pub light_position: Vec3,
}

impl Default for CameraUniform {
    fn default() -> Self {
        Self {
            view_proj: Mat4::IDENTITY,
            position: Vec3::ZERO,
            light: [-0.4, 1.0, 0.6, 0.85],
            light_position: Vec3::new(-6.0, 14.0, 9.0),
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

fn matrix_values(matrix: Mat4) -> [f32; 16] {
    let mut values = [0.0f32; 16];
    for (column, col) in matrix.columns.iter().enumerate() {
        for (row, value) in col.iter().enumerate() {
            values[column * 4 + row] = *value;
        }
    }
    values
}

fn camera_bytes(camera: CameraUniform, light_view_proj: Mat4) -> Vec<u8> {
    let mut values = [0.0f32; 44];
    values[..16].copy_from_slice(&matrix_values(camera.view_proj));
    values[16..20].copy_from_slice(&[camera.position.x, camera.position.y, camera.position.z, 1.0]);
    values[20..24].copy_from_slice(&camera.light);
    values[24..28].copy_from_slice(&[
        camera.light_position.x,
        camera.light_position.y,
        camera.light_position.z,
        1.0,
    ]);
    values[28..].copy_from_slice(&matrix_values(light_view_proj));
    bytes_from_floats(&values)
}

fn model_bytes(model: Mat4, color: [f32; 4], textured: bool) -> Vec<u8> {
    let mut values = [0.0f32; 24];
    values[..16].copy_from_slice(&matrix_values(model));
    values[16..20].copy_from_slice(&color);
    values[20..24].copy_from_slice(&[if textured { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0]);
    bytes_from_floats(&values)
}

fn light_matrix(camera: &CameraUniform) -> Mat4 {
    let direction = Vec3::new(camera.light[0], camera.light[1], camera.light[2]).normalize();
    let eye = camera.light_position;
    // The shadow frustum stays anchored on the scene while the light moves.
    // Otherwise its bounds slide with the light and shadows jump or clip.
    let target = Vec3::ZERO;
    let up = if direction.y.abs() > 0.95 {
        Vec3::new(0.0, 0.0, 1.0)
    } else {
        Vec3::UP
    };
    let view = Mat4::look_at(eye, target, up);
    let projection = Mat4::orthographic(-12.0, 12.0, -12.0, 12.0, 0.1, 60.0);
    projection * view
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

struct GpuTexture {
    #[allow(dead_code)]
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

pub struct Renderer {
    surface: wgpu::Surface<'static>,
    window: Arc<Window>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    depth_texture: wgpu::Texture,
    depth_view: wgpu::TextureView,
    #[allow(dead_code)]
    shadow_texture: wgpu::Texture,
    shadow_view: wgpu::TextureView,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    light_buffer: wgpu::Buffer,
    shadow_bind_group: wgpu::BindGroup,
    model_buffer: wgpu::Buffer,
    material_layout: wgpu::BindGroupLayout,
    color_sampler: wgpu::Sampler,
    shadow_sampler: wgpu::Sampler,
    main_pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    gizmo_pipeline: wgpu::RenderPipeline,
    gizmo_model_buffer: wgpu::Buffer,
    camera_view_proj: Mat4,
    gizmo_bind_group: wgpu::BindGroup,
    meshes: Vec<GpuMesh>,
    gizmo_meshes: Vec<GpuMesh>,
    textures: Vec<GpuTexture>,
}

impl Renderer {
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

        let shadow_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow map"),
            size: wgpu::Extent3d {
                width: SHADOW_SIZE,
                height: SHADOW_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera uniform"),
            size: 192,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let default_camera = CameraUniform::default();
        queue.write_buffer(
            &camera_buffer,
            0,
            &camera_bytes(default_camera, Mat4::IDENTITY),
        );

        let light_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("light uniform"),
            size: LIGHT_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(
            &light_buffer,
            0,
            &bytes_from_floats(&matrix_values(Mat4::IDENTITY)),
        );

        let model_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("model uniforms"),
            size: MODEL_STRIDE * MAX_DRAWS as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(CAMERA_SIZE),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: NonZeroU64::new(MODEL_SIZE),
                    },
                    count: None,
                },
            ],
        });

        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });

        let color_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("color sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow sampler"),
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera bind group"),
            layout: &camera_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &camera_buffer,
                        offset: 0,
                        size: NonZeroU64::new(CAMERA_SIZE),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &model_buffer,
                        offset: 0,
                        size: NonZeroU64::new(MODEL_SIZE),
                    }),
                },
            ],
        });

        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(LIGHT_SIZE),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: NonZeroU64::new(MODEL_SIZE),
                    },
                    count: None,
                },
            ],
        });

        let shadow_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow bind group"),
            layout: &shadow_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &light_buffer,
                        offset: 0,
                        size: NonZeroU64::new(LIGHT_SIZE),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &model_buffer,
                        offset: 0,
                        size: NonZeroU64::new(MODEL_SIZE),
                    }),
                },
            ],
        });

        let main_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("main shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(MAIN_SHADER)),
        });
        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(SHADOW_SHADER)),
        });

        let vertex_layout = wgpu::VertexBufferLayout {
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
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 24,
                    shader_location: 2,
                },
            ],
        };

        let main_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("main pipeline layout"),
            bind_group_layouts: &[&camera_layout, &material_layout],
            push_constant_ranges: &[],
        });
        let main_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("main pipeline"),
            layout: Some(&main_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &main_shader,
                entry_point: "vs",
                compilation_options: Default::default(),
                buffers: &[vertex_layout],
            },
            fragment: Some(wgpu::FragmentState {
                module: &main_shader,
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

        let shadow_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("shadow pipeline layout"),
                bind_group_layouts: &[&shadow_layout],
                push_constant_ranges: &[],
            });
        let shadow_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            }],
        };
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow pipeline"),
            layout: Some(&shadow_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: "vs",
                compilation_options: Default::default(),
                buffers: &[shadow_vertex_layout],
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        let gizmo_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gizmo layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(MODEL_SIZE),
                },
                count: None,
            }],
        });
        let gizmo_model_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gizmo uniforms"),
            size: MODEL_STRIDE * MAX_DRAWS as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let gizmo_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gizmo bind group"),
            layout: &gizmo_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &gizmo_model_buffer,
                    offset: 0,
                    size: NonZeroU64::new(MODEL_SIZE),
                }),
            }],
        });
        let gizmo_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("gizmo shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(GIZMO_SHADER)),
        });
        let gizmo_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("gizmo pipeline layout"),
                bind_group_layouts: &[&gizmo_layout],
                push_constant_ranges: &[],
            });
        let gizmo_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("gizmo pipeline"),
            layout: Some(&gizmo_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &gizmo_shader,
                entry_point: "vs",
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 0,
                        shader_location: 0,
                    }],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &gizmo_shader,
                entry_point: "fs",
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::Always,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        let mut renderer = Self {
            surface,
            window,
            device,
            queue,
            config,
            depth_texture,
            depth_view,
            shadow_texture,
            shadow_view,
            camera_buffer,
            camera_bind_group,
            light_buffer,
            shadow_bind_group,
            model_buffer,
            material_layout,
            color_sampler,
            shadow_sampler,
            main_pipeline,
            shadow_pipeline,
            gizmo_pipeline,
            gizmo_model_buffer,
            camera_view_proj: Mat4::IDENTITY,
            gizmo_bind_group,
            meshes: Vec::new(),
            gizmo_meshes: Vec::new(),
            textures: Vec::new(),
        };
        renderer.register_white_texture();
        // Gizmo meshes live in their own handle space: scene handles must never
        // shift when the editor grows new gizmo geometry.
        for axis in 0..3 {
            let mesh = renderer.build_gpu_mesh(&gizmo::move_arrow(axis));
            renderer.gizmo_meshes.push(mesh);
        }
        for axis in 0..3 {
            let mesh = renderer.build_gpu_mesh(&gizmo::move_plane(axis));
            renderer.gizmo_meshes.push(mesh);
        }
        for axis in 0..3 {
            let mesh = renderer.build_gpu_mesh(&gizmo::ring(axis));
            renderer.gizmo_meshes.push(mesh);
        }
        for axis in 0..3 {
            let mesh = renderer.build_gpu_mesh(&gizmo::scale_handle(axis));
            renderer.gizmo_meshes.push(mesh);
        }
        let mesh = renderer.build_gpu_mesh(&gizmo::center_cube());
        renderer.gizmo_meshes.push(mesh);
        Ok(renderer)
    }

    fn register_white_texture(&mut self) {
        let white = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("white texture"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &white,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255, 255, 255, 255],
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let view = white.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("white material"),
            layout: &self.material_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.color_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&self.shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.shadow_sampler),
                },
            ],
        });
        self.textures.push(GpuTexture {
            texture: white,
            bind_group,
        });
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
    pub fn depth_view(&self) -> &wgpu::TextureView {
        &self.depth_view
    }
    pub fn shadow_view(&self) -> &wgpu::TextureView {
        &self.shadow_view
    }
    pub fn mesh_half_extents(&self, mesh: usize) -> Option<[f32; 3]> {
        self.meshes.get(mesh).map(|m| m.half_extents)
    }
    /// Gizmo handles are indices into a private mesh list; they are never
    /// valid scene mesh handles and vice versa.
    pub fn gizmo_move_arrow(&self, axis: usize) -> usize {
        axis
    }
    pub fn gizmo_move_plane(&self, axis: usize) -> usize {
        3 + axis
    }
    pub fn gizmo_ring(&self, axis: usize) -> usize {
        6 + axis
    }
    pub fn gizmo_scale_handle(&self, axis: usize) -> usize {
        9 + axis
    }
    pub fn gizmo_center(&self) -> usize {
        12
    }

    /// Draw editor gizmo geometry on top of the scene (depth-tested but always
    /// drawn over the object it belongs to).
    pub fn draw_gizmo<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, draws: &[GizmoDraw]) {
        pass.set_pipeline(&self.gizmo_pipeline);
        for (index, draw) in draws.iter().take(MAX_DRAWS).enumerate() {
            let Some(mesh) = self.gizmo_meshes.get(draw.mesh) else {
                continue;
            };
            // The gizmo shader is unlit and camera-agnostic, so the full
            // model-view-projection is baked here.
            let mvp = self.camera_view_proj * draw.model;
            self.queue.write_buffer(
                &self.gizmo_model_buffer,
                index as u64 * MODEL_STRIDE,
                &model_bytes(mvp, draw.color, false),
            );
            pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
            pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.set_bind_group(
                0,
                &self.gizmo_bind_group,
                &[index as u32 * MODEL_STRIDE as u32],
            );
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
    }

    pub fn mesh_count(&self) -> usize {
        self.meshes.len()
    }

    pub fn mesh_name(&self, mesh: usize) -> Option<&str> {
        self.meshes.get(mesh).map(|m| m.name.as_str())
    }
    pub fn texture_count(&self) -> usize {
        self.textures.len()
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
        self.camera_view_proj = camera.view_proj;
        let light_matrix = light_matrix(&camera);
        self.queue
            .write_buffer(&self.camera_buffer, 0, &camera_bytes(camera, light_matrix));
        self.queue.write_buffer(
            &self.light_buffer,
            0,
            &bytes_from_floats(&matrix_values(light_matrix)),
        );
    }

    pub fn upload_mesh(&mut self, mesh: &Mesh) -> usize {
        let handle = self.meshes.len();
        let gpu = self.build_gpu_mesh(mesh);
        self.meshes.push(gpu);
        handle
    }

    fn build_gpu_mesh(&self, mesh: &Mesh) -> GpuMesh {
        let mut vertex_data = Vec::with_capacity(mesh.vertices.len() * 32);
        for vertex in &mesh.vertices {
            for value in vertex.position {
                vertex_data.extend_from_slice(&value.to_ne_bytes());
            }
            for value in vertex.normal {
                vertex_data.extend_from_slice(&value.to_ne_bytes());
            }
            for value in vertex.uv {
                vertex_data.extend_from_slice(&value.to_ne_bytes());
            }
        }
        let index_data = bytes_from_u32(&mesh.indices);
        let vertex_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh vertices"),
            size: (vertex_data.len().max(32)) as u64,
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

        GpuMesh {
            vertex_buffer,
            index_buffer,
            index_count: mesh.indices.len() as u32,
            half_extents: GpuMesh::half_extents(&mesh.vertices),
            name: mesh.name.clone(),
        }
    }

    /// Upload an RGBA8 image as a texture and return its handle.
    pub fn upload_rgba(&mut self, rgba: &[u8], width: u32, height: u32) -> Result<usize> {
        let padded_row = (width * 4).div_ceil(256) * 256;
        let mut padded = vec![0u8; padded_row as usize * height as usize];
        for row in 0..height as usize {
            let source = &rgba[row * width as usize * 4..(row + 1) * width as usize * 4];
            padded[row * padded_row as usize..row * padded_row as usize + source.len()]
                .copy_from_slice(source);
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("uploaded texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &padded,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(padded_row),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = self.create_material_bind_group(&view);
        let handle = self.textures.len();
        self.textures.push(GpuTexture {
            texture,
            bind_group,
        });
        Ok(handle)
    }

    fn create_material_bind_group(&self, view: &wgpu::TextureView) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("material bind group"),
            layout: &self.material_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.color_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&self.shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.shadow_sampler),
                },
            ],
        })
    }

    fn write_models(&self, draws: &[Draw]) {
        for (index, draw) in draws.iter().take(MAX_DRAWS).enumerate() {
            self.queue.write_buffer(
                &self.model_buffer,
                index as u64 * MODEL_STRIDE,
                &model_bytes(draw.model, draw.color, draw.texture != 0),
            );
        }
    }

    /// Render the shadow map into its own depth target.
    pub fn render_shadow(&mut self, draws: &[Draw]) {
        self.write_models(draws);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("shadow encoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.shadow_pipeline);
            for (index, draw) in draws.iter().take(MAX_DRAWS).enumerate() {
                let Some(mesh) = self.meshes.get(draw.mesh) else {
                    continue;
                };
                pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.set_bind_group(0, &self.shadow_bind_group, &[index as u32 * 256]);
                pass.draw_indexed(0..mesh.index_count, 0, 0..1);
            }
        }
        self.queue.submit(Some(encoder.finish()));
    }

    pub fn draw_scene<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, draws: &[Draw]) {
        pass.set_pipeline(&self.main_pipeline);
        for (index, draw) in draws.iter().take(MAX_DRAWS).enumerate() {
            let Some(mesh) = self.meshes.get(draw.mesh) else {
                continue;
            };
            let Some(material) = self.textures.get(draw.texture) else {
                continue;
            };
            pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
            pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.set_bind_group(0, &self.camera_bind_group, &[index as u32 * 256]);
            pass.set_bind_group(1, &material.bind_group, &[]);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
    }

    pub fn render(&mut self, frame: &Frame) {
        self.set_camera(frame.camera);
        self.render_shadow(&frame.draws);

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

#[cfg(test)]
mod tests {
    use super::{light_matrix, CameraUniform};
    use rengine_core::Vec3;

    #[test]
    fn light_position_moves_shadow_camera() {
        let mut camera = CameraUniform::default();
        let before = light_matrix(&camera);
        camera.light_position = Vec3::new(12.0, 6.0, -4.0);
        assert_ne!(light_matrix(&camera), before);
    }
}
