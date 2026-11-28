// Instanced glowing lights (billboard quads). `Globals` struct is prepended.
@group(0) @binding(0) var<uniform> G: Globals;

struct VOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec3f,
    @location(2) glow: f32,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vi: u32,
    @location(0) center_phase: vec4f,
    @location(1) color_size: vec4f,
) -> VOut {
    let u = select(0.0, 1.0, vi == 1u || vi == 4u || vi == 5u);
    let v = select(0.0, 1.0, vi == 2u || vi == 3u || vi == 5u);
    let q = vec2f(u * 2.0 - 1.0, v * 2.0 - 1.0);

    let twinkle = 0.55 + 0.45 * sin(G.params.x * G.params.z + center_phase.w * 6.28318);
    let s = color_size.w * (0.85 + 0.30 * twinkle);
    let world = center_phase.xyz + (G.cam_right.xyz * q.x + G.cam_up.xyz * q.y) * s;

    var o: VOut;
    o.clip = G.view_proj * vec4f(world, 1.0);
    o.uv = q;
    o.color = color_size.xyz;
    o.glow = twinkle;
    return o;
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4f {
    let d = length(i.uv);
    let a = smoothstep(1.0, 0.12, d);
    let core = pow(a, 2.5);
    let c = i.color * (0.7 + 1.6 * core) * (0.6 + 0.8 * i.glow);
    return vec4f(c, a * (0.45 + 0.55 * i.glow));
}
