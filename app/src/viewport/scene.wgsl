struct Camera {
    focus: vec4<f32>,
    // sin(yaw), cos(yaw), sin(pitch), cos(pitch)
    angles: vec4<f32>,
    scale: vec4<f32>,
}
@group(0) @binding(0) var<uniform> camera: Camera;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec3<f32>,
}

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) color: vec3<f32>) -> Out {
    let p = position - camera.focus.xyz;
    let a = camera.angles;
    let x = a.y * p.x + a.x * p.y;
    let y = -a.x * p.x + a.y * p.y;
    let up = a.w * y + a.z * p.z;
    let depth = a.z * y - a.w * p.z;
    return Out(vec4<f32>(x * camera.scale.x, up * camera.scale.y, 0.5 + depth * camera.scale.z, 1.0), color);
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
