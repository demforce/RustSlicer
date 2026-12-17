use super::{
    camera::{Frame, sub},
    role_color, ui,
};
use eframe::egui_wgpu::{Callback, CallbackResources, CallbackTrait, RenderState};
use orca_rust_core::{
    job::{Job, Move},
    mesh::{Mesh, Point},
};
use std::{ops::Range, sync::Arc};
use wgpu::util::DeviceExt;

// Triangle vertices, or [from.xy,to.xy], [z, thickness, width, start miter], [rgb, end miter].
type Instance = [[f32; 4]; 3];

fn rgb(c: ui::Color32) -> [f32; 4] {
    c.to_array().map(|b| f32::from(b) / 255.)
}
fn vector(v: Point) -> [f32; 4] {
    [v[0] as f32, v[1] as f32, v[2] as f32, 0.]
}

pub struct Graphics {
    device: wgpu::Device,
    uniform: wgpu::Buffer,
    group: wgpu::BindGroup,
    pipelines: [wgpu::RenderPipeline; 3],
    srgb: bool,
}

impl Graphics {
    pub fn new(state: &RenderState) -> Arc<Self> {
        let d = &state.device;
        let shader = d.create_shader_module(wgpu::include_wgsl!("scene.wgsl"));
        let uniform = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Camera"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let pipeline_layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4];
        let pipelines = ["solid", "bead", "travel"].map(|entry| {
            let topology = if entry == "travel" {
                wgpu::PrimitiveTopology::LineList
            } else {
                wgpu::PrimitiveTopology::TriangleList
            };
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: size_of::<Instance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &attrs,
                    }],
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24Plus,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("paint"),
                    compilation_options: Default::default(),
                    targets: &[Some(state.target_format.into())],
                }),
                multiview: None,
                cache: None,
            })
        });
        Arc::new(Self {
            device: d.clone(),
            uniform,
            group,
            pipelines,
            srgb: state.target_format.is_srgb(),
        })
    }
}

#[derive(Default)]
struct Data {
    // Layer boundaries into the solid/extrusion and optional travel buffers.
    ends: Vec<[u32; 2]>,
    items: [Vec<Instance>; 2],
}

// A signed half-angle tangent joins successive wall segments. Bound the
// extension to prevent spikes or inverted faces on short or very acute turns.
fn join(prev: &Move, next: &Move) -> f32 {
    let a = [prev.to[0] - prev.from[0], prev.to[1] - prev.from[1]];
    let b = [next.to[0] - next.from[0], next.to[1] - next.from[1]];
    let (u, v) = (prev.length(), next.length());
    let denominator = u * v + a[0] * b[0] + a[1] * b[1];
    if denominator <= 1e-12 * u * v {
        return 0.;
    }
    let limit = (u / prev.width).min(v / next.width).min(2.);
    ((a[0] * b[1] - a[1] * b[0]) / denominator).clamp(-limit, limit) as f32
}

impl Data {
    fn model(m: &Mesh) -> Self {
        let center = m.bounds().center();
        let triangles = m
            .triangles()
            .iter()
            .map(|t| t.map(|p| vector(sub(p, center))))
            .collect();
        Self {
            ends: vec![[0, 0], [m.face_count() as u32, 0]],
            items: [triangles, vec![]],
        }
    }

    fn preview(job: &Job) -> Self {
        let mut data = Self::default();
        data.ends.push([0, 0]);
        for layer in job.layers() {
            let mut first = data.items[0].len();
            for m in &layer.moves {
                data.items[usize::from(!m.extrude)].push([
                    [
                        m.from[0] as f32,
                        m.from[1] as f32,
                        m.to[0] as f32,
                        m.to[1] as f32,
                    ],
                    [layer.z as f32, layer.thickness as f32, m.width as f32, 0.],
                    {
                        let mut c = rgb(role_color(m.role));
                        c[3] = 0.;
                        c
                    },
                ]);
            }
            for run in layer.moves.split(|m| !m.extrude) {
                if run.len() > 1 && run[0].from == run[run.len() - 1].to {
                    for i in 0..run.len() {
                        let j = (i + 1) % run.len();
                        let miter = join(&run[i], &run[j]);
                        data.items[0][first + i][2][3] = -miter;
                        data.items[0][first + j][1][3] = miter;
                    }
                }
                first += run.len();
            }
            data.ends
                .push(data.items.each_ref().map(|v| v.len() as u32));
        }
        data
    }
}

fn ranges(ends: &[[u32; 2]], layer: usize, isolate: bool, travel: bool) -> [Range<u32>; 2] {
    let first = if isolate { ends[layer] } else { [0, 0] };
    let end = ends[layer + 1];
    [
        first[0]..end[0],
        if travel { first[1]..end[1] } else { 0..0 },
    ]
}

#[cfg(test)]
pub(super) fn extrusion_instances(job: &Job, layer: usize) -> Vec<Instance> {
    let data = Data::preview(job);
    let [beads, _] = ranges(&data.ends, layer, true, false);
    data.items[0][beads.start as usize..beads.end as usize].to_vec()
}

#[derive(Clone)]
struct Batch {
    buffer: wgpu::Buffer,
    pipeline: usize,
    range: Range<u32>,
}

pub struct Geometry {
    buffers: [Option<wgpu::Buffer>; 2],
    ends: Vec<[u32; 2]>,
    preview: bool,
}

impl Geometry {
    pub fn upload(g: &Graphics, mesh: &Mesh, job: Option<&Job>) -> Self {
        let data = job.map_or_else(|| Data::model(mesh), Data::preview);
        let buffers = data.items.map(|items| {
            (!items.is_empty()).then(|| {
                g.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Scene instances"),
                        contents: bytemuck::cast_slice(&items),
                        usage: wgpu::BufferUsages::VERTEX,
                    })
            })
        });
        Self {
            buffers,
            ends: data.ends,
            preview: job.is_some(),
        }
    }

    pub fn paint(&self, g: &Arc<Graphics>, p: &ui::Painter, frame: &Frame, style: Style) {
        let layer = if self.preview { style.layer } else { 0 };
        let visible = ranges(&self.ends, layer, style.isolate, style.travel);
        let mut batches = vec![];
        for (i, range) in visible.into_iter().enumerate() {
            if let Some(buffer) = &self.buffers[i]
                && !range.is_empty()
            {
                batches.push(Batch {
                    buffer: buffer.clone(),
                    range,
                    pipeline: usize::from(self.preview) + i,
                });
            }
        }
        let [right, up, depth] = frame.axes;
        let axis =
            |v: Point, span: f32| vector(v.map(|x| x * 2. * frame.scale / f64::from(span.max(1.))));
        let mut offset = vector(sub(style.origin, frame.target));
        offset[3] = if g.srgb { 1. } else { 0. };
        let uniform = [
            axis(right, frame.rect.width()),
            axis(up, frame.rect.height()),
            vector(depth.map(|x| x / style.depth_span)),
            offset,
            rgb(style.color),
        ];
        p.add(Callback::new_paint_callback(
            frame.rect,
            Draw {
                g: g.clone(),
                uniform,
                batches,
            },
        ));
    }
}

pub struct Style {
    pub origin: Point,
    pub color: ui::Color32,
    pub depth_span: f64,
    pub layer: usize,
    pub isolate: bool,
    pub travel: bool,
}

struct Draw {
    g: Arc<Graphics>,
    uniform: [[f32; 4]; 5],
    batches: Vec<Batch>,
}

impl CallbackTrait for Draw {
    fn prepare(
        &self,
        _: &wgpu::Device,
        q: &wgpu::Queue,
        _: &eframe::egui_wgpu::ScreenDescriptor,
        _: &mut wgpu::CommandEncoder,
        _: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        q.write_buffer(&self.g.uniform, 0, bytemuck::cast_slice(&self.uniform));
        vec![]
    }
    fn paint(
        &self,
        _: ui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        _: &CallbackResources,
    ) {
        for batch in &self.batches {
            pass.set_pipeline(&self.g.pipelines[batch.pipeline]);
            pass.set_bind_group(0, &self.g.group, &[]);
            // Slice the buffer instead of depending on nonzero first_instance on GLES.
            let stride = size_of::<Instance>() as u64;
            pass.set_vertex_buffer(
                0,
                batch.buffer.slice(
                    u64::from(batch.range.start) * stride..u64::from(batch.range.end) * stride,
                ),
            );
            pass.draw(0..[3, 36, 2][batch.pipeline], 0..batch.range.len() as u32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::support;
    use orca_rust_core::profile::Profile;

    #[test]
    fn layer_ranges_colors_and_travels_match_the_job() {
        let m = support::stock(2., true);
        let solid = Data::model(&m);
        assert_eq!(solid.items[0].len(), m.face_count());
        let job = Job::prepare_with_profile(&m, &Profile::default(), [20., 35.]).unwrap();
        let data = Data::preview(&job);
        let mut total = 0;
        for (i, layer) in job.layers().iter().enumerate() {
            let mut cursors = ranges(&data.ends, i, true, true);
            for movement in &layer.moves {
                let j = usize::from(!movement.extrude);
                let [xy, dims, color] = data.items[j][cursors[j].next().unwrap() as usize];
                assert_eq!(color[..3], rgb(role_color(movement.role))[..3]);
                assert_eq!(
                    dims[..3],
                    [
                        layer.z as f32,
                        layer.thickness as f32,
                        movement.width as f32
                    ]
                );
                if movement.role == crate::MoveRole::OuterWall {
                    assert_eq!(dims[3].abs(), 1.);
                    assert_eq!(color[3].abs(), 1.);
                }
                assert_eq!(
                    xy,
                    [
                        movement.from[0] as f32,
                        movement.from[1] as f32,
                        movement.to[0] as f32,
                        movement.to[1] as f32
                    ]
                );
            }
            assert!(cursors.iter().all(|r| r.is_empty()));
            total += layer.moves.len();
            assert_eq!(
                ranges(&data.ends, i, false, true)
                    .iter()
                    .map(|r| r.len())
                    .sum::<usize>(),
                total
            );
            assert!(ranges(&data.ends, i, false, false)[1].is_empty());
        }
    }
}
