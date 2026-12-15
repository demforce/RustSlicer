use super::*;

#[test]
fn tilted_faces_occlude_independently_of_draw_order() {
    pollster::block_on(async {
        let instance = wgpu::Instance::default();
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await;
        let adapter = match adapter {
            Ok(adapter) => adapter,
            Err(error) if std::env::var_os("ORCA_REQUIRE_WGPU_TEST").is_none() => {
                eprintln!("Offscreen WGPU test not exercised: {error}");
                return;
            }
            Err(error) => panic!("Offscreen adapter required: {error}"),
        };
        let info = adapter.get_info();
        eprintln!(
            "Offscreen adapter: {} ({:?}, {:?})",
            info.name, info.device_type, info.backend
        );
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .unwrap();
        let positive = |flip: bool| [if flip { 0.5 } else { -0.5 }, if flip { -0.5 } else { 0.5 }];
        let face = |flip, color| {
            let z = positive(flip);
            [
                [-0.8, -0.75, z[0]],
                [0.8, -0.75, z[1]],
                [0.8, 0.75, z[1]],
                [-0.8, -0.75, z[0]],
                [0.8, 0.75, z[1]],
                [-0.8, 0.75, z[0]],
            ]
            .map(|position| Vertex { position, color })
        };
        let red = face(false, [1., 0., 0.]);
        let green = face(true, [0., 1., 0.]);
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let depth_format = bridge::depth_format_from_bits(DEPTH_BITS, 0).unwrap();
        let state = bridge::RenderState {
            adapter,
            available_adapters: vec![],
            device: device.clone(),
            queue: queue.clone(),
            target_format: format,
            renderer: Arc::new(egui::mutex::RwLock::new(bridge::Renderer::new(
                &device,
                format,
                bridge::RendererOptions {
                    depth_stencil_format: Some(depth_format),
                    ..Default::default()
                },
            ))),
        };
        install(&state);
        let width = 64;
        let height = 32;
        let target = |format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let image = target(
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let depth = target(depth_format, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let image_view = image.create_view(&Default::default());
        let depth_view = depth.create_view(&Default::default());
        let ordered = Arc::new(Scene {
            triangles: [red, green].concat(),
            lines: vec![],
        });
        let reversed = Arc::new(Scene {
            triangles: [green, red].concat(),
            lines: vec![],
        });
        let rect =
            |x0, x1| egui::Rect::from_min_max(egui::pos2(x0, 0.), egui::pos2(x1, height as f32));
        let full = rect(0., width as f32);
        let narrower = rect(16., 48.);
        let screen = bridge::ScreenDescriptor {
            size_in_pixels: [width, height],
            pixels_per_point: 1.,
        };
        let mut renderer = state.renderer.write();
        for (scene, view, yaw, left, right) in [
            (ordered, full, 0., 16u32, 48u32),
            (Arc::clone(&reversed), full, 0., 16, 48),
            (reversed, narrower, std::f32::consts::PI, 24, 40),
        ] {
            let staging = device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: u64::from(width * height * 4),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let camera = Camera {
                target: [0.; 3],
                yaw,
                pitch: 0.,
                span: [1., 1.],
                depth_span: 4.,
            };
            let jobs = [egui::ClippedPrimitive {
                clip_rect: view,
                primitive: egui::epaint::Primitive::Callback(paint(view, scene, camera)),
            }];
            let mut encoder = device.create_command_encoder(&Default::default());
            assert!(
                renderer
                    .update_buffers(&device, &queue, &mut encoder, &jobs, &screen)
                    .is_empty()
            );
            {
                let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &image_view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                renderer.render(&mut pass.forget_lifetime(), &jobs, &screen);
            }
            encoder.copy_texture_to_buffer(
                image.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &staging,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(width * 4),
                        rows_per_image: Some(height),
                    },
                },
                image.size(),
            );
            let submitted = queue.submit([encoder.finish()]);
            let (send, receive) = std::sync::mpsc::channel();
            staging
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    send.send(result).unwrap();
                });
            device
                .poll(wgpu::PollType::Wait {
                    submission_index: Some(submitted),
                    timeout: Some(std::time::Duration::from_secs(10)),
                })
                .unwrap();
            receive
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap()
                .unwrap();
            let bytes = staging.slice(..).get_mapped_range();
            let pixel = |x| {
                let at = (16 * width + x) as usize * 4;
                &bytes[at..at + 4]
            };
            let green = &[0, 255, 0, 255];
            let red = &[255, 0, 0, 255];
            let (left_color, right_color) = if yaw == 0. {
                (green, red)
            } else {
                (red, green)
            };
            assert_eq!(pixel(left), left_color);
            assert_eq!(pixel(right), right_color);
            assert_eq!(pixel(0u32), &[0, 0, 0, 255]);
        }
    });
}
