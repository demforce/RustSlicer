# Depth-tested 3D viewport implementation plan

**Goal:** Replace CPU-projected wireframe/preview primitives with native WGPU mesh and toolpath rendering inside egui.
**Architecture:** One viewport render callback, two pipelines (triangles and lines), a shared camera uniform, and the pixel-viewport depth attachment provided by eframe. Cache immutable scene geometry until mesh, settings, or preview selection changes. The model and toolpaths stay in world coordinates until the GPU vertex shader.
**Acceptance:** Two tilted surfaces exchange front/back across their overlap. Assert visible red and green pixels in identical locations with both draw orders; test controlled camera transforms, preview geometry at actual layer height and desktop state. Build desktop on Linux; distinguish offscreen software from an interactive test with a physical graphics adapter.
**Constraints:** Keep the existing core and simulation restriction; no new dependencies outside already locked bytemuck and pollster. No printer connection.
