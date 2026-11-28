// Christmas tree mesh shader. `Globals` struct is prepended at runtime.
@group(0) @binding(0) var<uniform> G: Globals;

struct VOut {
    @builtin(position) clip: vec4f,
    @location(0) nrm: vec3f,
    @location(1) col: vec3f,
};

@vertex
fn vs_main(
    @location(0) pos: vec3f,
    @location(1) nrm: vec3f,
    @location(2) col: vec3f,
) -> VOut {
    var o: VOut;
    o.clip = G.view_proj * vec4f(pos, 1.0);
    o.nrm = nrm;
    o.col = col;
    return o;
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4f {
    let light_dir = normalize(vec3f(0.45, 0.90, 0.60));
    let diffuse = 0.30 + 0.70 * max(dot(normalize(i.nrm), light_dir), 0.0);
    let rim = 0.05 * (1.0 - abs(normalize(i.nrm).y));
    let c = i.col * diffuse + vec3f(0.015, 0.035, 0.025) + rim;
    return vec4f(c, 1.0);
}
