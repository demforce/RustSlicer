use eframe::{
    egui,
    egui_wgpu::{CallbackResources, CallbackTrait, RenderState, ScreenDescriptor},
};
use orca_rust_core::mesh::Mesh;
use std::sync::Arc;
use wgpu::{util::DeviceExt, *};

struct Renderer {
    pipeline: RenderPipeline,
    camera: Buffer,
    group: BindGroup,
    model: Option<(Arc<Mesh>, Buffer)>,
}
pub fn init(state: &RenderState) {
    let device = &state.device;
    let shader = device.create_shader_module(include_wgsl!("model.wgsl"));
    let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("STL"),
        layout: None,
        vertex: VertexState {
            module: &shader,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[VertexBufferLayout {
                array_stride: 12,
                step_mode: VertexStepMode::Vertex,
                attributes: &vertex_attr_array![0=>Float32x3],
            }],
        },
        primitive: Default::default(),
        depth_stencil: Some(DepthStencilState {
            format: TextureFormat::Depth32Float,
            depth_write_enabled: true,
            depth_compare: CompareFunction::Less,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(FragmentState {
            module: &shader,
            entry_point: Some("fragment"),
            compilation_options: Default::default(),
            targets: &[Some(state.target_format.into())],
        }),
        multiview: None,
        cache: None,
    });
    let camera = device.create_buffer(&BufferDescriptor {
        label: None,
        size: 48,
        usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let group = device.create_bind_group(&BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[BindGroupEntry {
            binding: 0,
            resource: camera.as_entire_binding(),
        }],
    });
    state.renderer.write().callback_resources.insert(Renderer {
        pipeline,
        camera,
        group,
        model: None,
    });
}

pub struct Model {
    pub mesh: Arc<Mesh>,
    pub camera: [f32; 12],
}
impl CallbackTrait for Model {
    fn prepare(
        &self,
        device: &Device,
        queue: &Queue,
        _: &ScreenDescriptor,
        _: &mut CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<CommandBuffer> {
        let r = resources.get_mut::<Renderer>().unwrap();
        if !r
            .model
            .as_ref()
            .is_some_and(|(m, _)| Arc::ptr_eq(m, &self.mesh))
        {
            let positions: Vec<[f32; 3]> = self
                .mesh
                .triangles()
                .iter()
                .flatten()
                .map(|p| p.map(|x| x as f32))
                .collect();
            let buffer = device.create_buffer_init(&util::BufferInitDescriptor {
                label: Some("STL"),
                contents: bytemuck::cast_slice(&positions),
                usage: BufferUsages::VERTEX,
            });
            r.model = Some((self.mesh.clone(), buffer));
        }
        queue.write_buffer(&r.camera, 0, bytemuck::cast_slice(&self.camera));
        vec![]
    }
    fn paint(
        &self,
        _: egui::PaintCallbackInfo,
        pass: &mut RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let r = resources.get::<Renderer>().unwrap();
        let (m, v) = r.model.as_ref().unwrap();
        pass.set_pipeline(&r.pipeline);
        pass.set_bind_group(0, &r.group, &[]);
        pass.set_vertex_buffer(0, v.slice(..));
        pass.draw(0..(m.face_count() * 3) as u32, 0..1);
    }
}
