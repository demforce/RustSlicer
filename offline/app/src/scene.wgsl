struct Camera {
    right: vec4f,
    up: vec4f,
    depth: vec4f,
    offset: vec4f,
    color: vec4f,
}
@group(0) @binding(0) var<uniform> camera: Camera;

struct Vertex {
    @builtin(position) clip: vec4f,
    @location(0) color: vec3f,
    @location(1) edge: vec3f,
}

fn project(pos: vec3f) -> vec4f {
    let v = pos + camera.offset.xyz;
    return vec4f(dot(camera.right.xyz, v), dot(camera.up.xyz, v), 0.5-dot(camera.depth.xyz,v), 1.0);
}

fn shade(normal: vec3f, color: vec3f) -> vec3f {
    let light = normalize(vec3f(-0.3,-0.5,0.9));
    let eye = normalize(camera.depth.xyz);
    let diffuse = max(dot(normal, light),0.0);
    let rim = pow(1.0-clamp(abs(dot(normal,eye)),0.,1.),3.);
    return color * (0.50 + 0.52 * diffuse) + vec3f(0.08*rim);
}

@vertex
fn solid(@location(0) a:vec4f, @location(1) b:vec4f, @location(2) c:vec4f,
         @builtin(vertex_index) i:u32) -> Vertex {
    let normal=normalize(cross(b.xyz-a.xyz,c.xyz-a.xyz));
    let pos=array<vec3f,3>(a.xyz,b.xyz,c.xyz);
    var edge=vec3f(0.);
    edge[i]=1.;
    return Vertex(project(pos[i]),shade(normal,camera.color.rgb),edge);
}

// One instance per XY extrusion. Each face has four independent corners,
// expanded here instead of uploading 36 vertices per movement.
const corners=array<u32,36>(
  4,5,6, 4,6,7, 0,3,2, 0,2,1,
  0,1,5, 0,5,4, 3,7,6, 3,6,2,
  0,4,7, 0,7,3, 1,2,6, 1,6,5
);
@vertex
fn bead(@location(0) xy:vec4f, @location(1) dims:vec4f, @location(2) color:vec4f,
        @builtin(vertex_index) i:u32) -> Vertex {
    let dir=normalize(xy.zw-xy.xy);
    let perp=vec2f(-dir.y,dir.x);
    let corner=corners[i];
    let j=corner%4u;
    let at_end=j==1u || j==2u;
    let end=select(xy.xy,xy.zw,at_end);
    let tangent=select(dims.w,color.a,at_end);
    let lateral=select(-0.5,0.5,j>=2u);
    let height=select(dims.x-dims.y,dims.x,corner>=4u);
    let xyz=vec3f(end+(perp+dir*tangent)*dims.z*lateral,height);
    let z=vec3f(0.,0.,1.);
    let side=vec3f(perp,0.);
    let along=vec3f(dir,0.);
    let normals=array<vec3f,6>(z,-z,-side,side,-along,along);
    // Outline long edges to make adjacent layers visible.
    let edge=select(select(0.,1.,corner>=4u),lateral+0.5,i<12u);
    return Vertex(project(xyz),shade(normals[i/6u],color.rgb),vec3f(edge,1.-edge,1.));
}

@vertex
fn travel(@location(0) xy:vec4f, @location(1) dims:vec4f, @location(2) color:vec4f,
          @builtin(vertex_index) i:u32) -> Vertex {
    return Vertex(project(vec3f(select(xy.xy,xy.zw,i==1u),dims.x)),color.rgb,vec3f(1.));
}

@fragment
fn paint(v:Vertex)->@location(0) vec4f {
    let wid=max(fwidth(v.edge),vec3f(0.000001));
    let k=smoothstep(vec3f(0.),wid*0.85,v.edge);
    let border=(1.-min(k.x,min(k.y,k.z)))*clamp(1.0-max(wid.x,wid.y),0.,1.);
    let rgb=v.color*(1.-0.32*border);
    return vec4f(select(rgb,pow(rgb,vec3f(2.2)),camera.offset.w>0.),1.);
}
