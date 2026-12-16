struct Camera {
    translation: vec4f,
    rotation: vec4f,
    scale: vec4f,
};
@group(0) @binding(0) var<uniform> camera: Camera;
struct Vertex {
    @builtin(position) clip: vec4f,
    @location(0) view: vec3f,
};

@vertex fn vertex(@location(0) point: vec3f) -> Vertex {
    let v = point + camera.translation.xyz;
    let r = camera.rotation;
    let x = v.x*r.x - v.y*r.y;
    let y = v.x*r.y + v.y*r.x;
    let view = vec3f(x, y*r.z + v.z*r.w, v.z*r.z-y*r.w);
    return Vertex(vec4f(view.xy*camera.scale.xy + camera.scale.zw, 0.5-view.z/4096.0, 1.0), view);
}

@fragment fn fragment(in: Vertex) -> @location(0) vec4f {
    var normal = normalize(cross(dpdx(in.view), dpdy(in.view)));
    if normal.z < 0.0 { normal = -normal; }
    let light = normalize(vec3f(-0.4,0.65,0.75));
    let diffuse = max(dot(normal, light),0.0);
    let rim = pow(1.0-normal.z,3.0);
    let specular = pow(max(dot(normal,normalize(light + vec3f(0,0,1))),0.0),28.0);
    let color = vec3f(0.17,0.79,0.73)*(0.47+0.58*diffuse)+0.13*rim+0.19*specular;
    return vec4f(color,1.0);
}
