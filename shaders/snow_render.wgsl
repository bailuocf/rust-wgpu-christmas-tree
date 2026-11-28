// Instanced billboard rendering of the snowflake particles.
// The SAME buffer written by snow.wgsl is bound here as an instance-rate
// vertex buffer (STORAGE | VERTEX usage), which avoids needing storage
// buffers in the vertex stage entirely.
// `Globals` struct is prepended at runtime.
@group(0) @binding(0) var<uniform> G: Globals;

struct VOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) bright: f32,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vi: u32,
    @location(0) pos_size: vec4f,
    @location(1) vel_seed: vec4f,
) -> VOut {
    let u = select(0.0, 1.0, vi == 1u || vi == 4u || vi == 5u);
    let v = select(0.0, 1.0, vi == 2u || vi == 3u || vi == 5u);
    let q = vec2f(u * 2.0 - 1.0, v * 2.0 - 1.0);

    let world = pos_size.xyz + (G.cam_right.xyz * q.x + G.cam_up.xyz * q.y) * pos_size.w;

    var o: VOut;
    o.clip = G.view_proj * vec4f(world, 1.0);
    o.uv = q;
    o.bright = 0.55 + 0.45 * fract(vel_seed.w * 7.3);
    return o;
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4f {
    let d = length(i.uv);
    let a = smoothstep(1.0, 0.10, d);
    let c = mix(vec3f(0.65, 0.78, 0.95), vec3f(1.0, 1.0, 1.0), i.bright);
    return vec4f(c, a * (0.35 + 0.50 * i.bright));
}
