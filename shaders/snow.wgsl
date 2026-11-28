// GPU compute: update snowflake particles in a storage buffer.
// `Globals` and `Particle` structs are prepended at runtime.
@group(0) @binding(0) var<storage, read_write> particles: array<Particle>;
@group(0) @binding(1) var<uniform> G: Globals;

fn hash11(x: f32) -> f32 {
    return fract(sin(x * 127.1) * 43758.5453);
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) gid: vec3u) {
    let i = gid.x;
    if (i >= arrayLength(&particles)) {
        return;
    }
    var p = particles[i];

    let t = G.params.x;
    let dt = clamp(G.params.y, 0.0, 0.05);
    let wind = G.params.w;
    let speed = G.params2.x;

    let fall = (0.45 + hash11(p.seed * 3.1) * 0.90) * speed;
    p.pos.y = p.pos.y - fall * dt;
    p.pos.x = p.pos.x + (wind * 0.35 + sin(t * 0.8 + p.seed * 40.0) * 0.22) * dt;
    p.pos.z = p.pos.z + (cos(t * 0.6 + p.seed * 23.0) * 0.16) * dt;

    // Recycle at the bottom.
    if (p.pos.y < -2.2) {
        p.pos.y = 6.5 + hash11(p.seed * 7.7 + t * 0.31) * 1.5;
        p.pos.x = (hash11(p.seed * 91.3 + t * 0.17) * 2.0 - 1.0) * 5.0;
        p.pos.z = (hash11(p.seed * 57.9 + t * 0.11) * 2.0 - 1.0) * 5.0;
    }
    if (p.pos.x > 5.5)  { p.pos.x = -5.5; }
    if (p.pos.x < -5.5) { p.pos.x = 5.5; }

    particles[i] = p;
}
