use bytemuck::{Pod, Zeroable};
use eframe::{egui, egui_wgpu as bridge};
use std::sync::Arc;
use wgpu::util::DeviceExt;

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;
pub const DEPTH_BITS: u8 = 24;
const ATTRIBUTES: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub color: [f32; 3],
}

#[derive(Default)]
pub struct Scene {
    pub triangles: Vec<Vertex>,
    pub lines: Vec<Vertex>,
}
impl Scene {
    pub fn line(&mut self, a: [f32; 3], b: [f32; 3], color: [f32; 3]) {
        self.lines
            .extend([a, b].map(|position| Vertex { position, color }));
    }
    pub fn triangle(&mut self, points: [[f32; 3]; 3], color: [f32; 3]) {
        self.triangles
            .extend(points.map(|position| Vertex { position, color }));
    }
}

#[derive(Clone, Copy)]
pub struct Camera {
    pub target: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub span: [f32; 2],
    pub depth_span: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CameraUniform {
    target: [f32; 4],
    angles: [f32; 4],
    scale: [f32; 4],
}

impl From<Camera> for CameraUniform {
    fn from(camera: Camera) -> Self {
        let (sy, cy) = camera.yaw.sin_cos();
        let (sp, cp) = camera.pitch.sin_cos();
        let [x, y, z] = camera.target;
        let [w, h] = camera.span;
        Self {
            target: [x, y, z, 0.],
            angles: [sy, cy, sp, cp],
            scale: [w.recip(), h.recip(), camera.depth_span.recip(), 0.],
        }
    }
}

struct Buffers {
    triangles: Option<(wgpu::Buffer, u32)>,
    lines: Option<(wgpu::Buffer, u32)>,
}
impl Buffers {
    fn new(device: &wgpu::Device, scene: &Scene) -> Self {
        let make = |vertices: &[Vertex]| {
            (!vertices.is_empty()).then(|| {
                (
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Viewport vertices"),
                        contents: bytemuck::cast_slice(vertices),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
                    vertices.len() as u32,
                )
            })
        };
        Self {
            triangles: make(&scene.triangles),
            lines: make(&scene.lines),
        }
    }
}

struct Renderer {
    triangles: wgpu::RenderPipeline,
    lines: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    group: wgpu::BindGroup,
}
impl Renderer {
    fn new(device: &wgpu::Device, target: wgpu::TextureFormat) -> Self {
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Viewport camera"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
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
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Viewport layout"),
            bind_group_layouts: &[&group_layout],
            push_constant_ranges: &[],
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Viewport shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("viewport/scene.wgsl").into()),
        });
        let make = |topology, depth_write_enabled| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Viewport 3D"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &ATTRIBUTES,
                    }],
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview: None,
                cache: None,
            })
        };
        Self {
            triangles: make(wgpu::PrimitiveTopology::TriangleList, true),
            lines: make(wgpu::PrimitiveTopology::LineList, true),
            uniform,
            group,
        }
    }

    fn camera(&self, queue: &wgpu::Queue, camera: Camera) {
        queue.write_buffer(
            &self.uniform,
            0,
            bytemuck::bytes_of(&CameraUniform::from(camera)),
        );
    }

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>, buffers: &Buffers) {
        pass.set_bind_group(0, &self.group, &[]);
        for (pipeline, buffer) in [
            (&self.lines, &buffers.lines),
            (&self.triangles, &buffers.triangles),
        ] {
            if let Some((buffer, count)) = buffer {
                pass.set_pipeline(pipeline);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*count, 0..1);
            }
        }
    }
}

struct Resources {
    renderer: Renderer,
    scene: Option<(Arc<Scene>, Buffers)>,
}

pub fn install(state: &bridge::RenderState) {
    let renderer = Renderer::new(&state.device, state.target_format);
    state.renderer.write().callback_resources.insert(Resources {
        renderer,
        scene: None,
    });
}

pub fn paint(rect: egui::Rect, scene: Arc<Scene>, camera: Camera) -> egui::PaintCallback {
    bridge::Callback::new_paint_callback(rect, Draw { scene, camera })
}

struct Draw {
    scene: Arc<Scene>,
    camera: Camera,
}
impl bridge::CallbackTrait for Draw {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _: &bridge::ScreenDescriptor,
        _: &mut wgpu::CommandEncoder,
        resources: &mut bridge::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(resources) = resources.get_mut::<Resources>() {
            if resources
                .scene
                .as_ref()
                .is_none_or(|(last, _)| !Arc::ptr_eq(last, &self.scene))
            {
                resources.scene =
                    Some((Arc::clone(&self.scene), Buffers::new(device, &self.scene)));
            }
            resources.renderer.camera(queue, self.camera);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &bridge::CallbackResources,
    ) {
        if let Some(resources) = resources.get::<Resources>()
            && let Some((_, buffers)) = &resources.scene
        {
            resources.renderer.draw(pass, buffers);
        }
    }
}

#[cfg(test)]
mod tests;
