// Screen-space HUD: samples a CPU-generated RGBA bitmap.
// `Globals` struct is prepended at runtime.
@group(0) @binding(0) var hud_tex: texture_2d<f32>;
@group(0) @binding(1) var hud_smp: sampler;
@group(0) @binding(2) var<uniform> G: Globals;

struct VOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VOut {
    let W = 512.0;
    let H = 336.0;
    let pad = 12.0;

    let s = min(1.0, min(G.screen.x / (W + 2.0 * pad), G.screen.y / (H + 2.0 * pad)));
    let w = W * s;
    let h = H * s;

    let x0 = 1.0 - 2.0 * (pad + w) / G.screen.x;
    let x1 = 1.0 - 2.0 * pad / G.screen.x;
    let y1 = 1.0 - 2.0 * pad / G.screen.y;
    let y0 = 1.0 - 2.0 * (pad + h) / G.screen.y;

    let u = select(0.0, 1.0, vi == 1u || vi == 4u || vi == 5u);
    let v = select(0.0, 1.0, vi == 2u || vi == 3u || vi == 5u);

    var o: VOut;
    o.clip = vec4f(mix(x0, x1, u), mix(y1, y0, v), 0.0, 1.0);
    o.uv = vec2f(u, v);
    return o;
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4f {
    return textureSample(hud_tex, hud_smp, i.uv);
}
