//! Procedural geometry: a layered cone Christmas tree, instanced lights and
//! the initial state of the GPU snowflake particles. No external assets.

// ---------------------------------------------------------------------------
// Vertex / instance layouts (all #[repr(C)] + Pod so bytemuck can upload them).
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub nrm: [f32; 3],
    pub col: [f32; 3],
}

/// center.xyz + twinkle phase | color.rgb + quad size
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Light {
    pub center_phase: [f32; 4],
    pub color_size: [f32; 4],
}

/// pos.xyz + size | vel.xyz + seed  (32 bytes; matches the WGSL Particle,
/// whose struct alignment is 16)
#[repr(C, align(16))]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Particle {
    pub pos_size: [f32; 4],
    pub vel_seed: [f32; 4],
}

// ---------------------------------------------------------------------------
// Small deterministic PRNG so the scene is identical on every run.
// ---------------------------------------------------------------------------

fn lcg(state: &mut u64) -> f32 {
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    ((*state >> 33) as f32) / (u32::MAX as f32)
}

fn push_tri(v: &mut Vec<Vertex>, a: [f32; 3], b: [f32; 3], c: [f32; 3], color: [f32; 3], shade: f32) {
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [
        u[1] * w[2] - u[2] * w[1],
        u[2] * w[0] - u[0] * w[2],
        u[0] * w[1] - u[1] * w[0],
    ];
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
    let n = [n[0] / l, n[1] / l, n[2] / l];
    let col = [color[0] * shade, color[1] * shade, color[2] * shade];
    for p in [a, b, c] {
        v.push(Vertex { pos: p, nrm: n, col });
    }
}

/// Trunk cylinder + six stacked cone tiers + a base disc.
pub fn tree_vertices() -> Vec<Vertex> {
    let mut v = Vec::new();
    let segments = 24;
    let tau = std::f32::consts::TAU;

    // Trunk
    let trunk_r = 0.28;
    let trunk_bottom = -2.0;
    let trunk_top = -1.35;
    let trunk_color = [0.30, 0.17, 0.09];
    for i in 0..segments {
        let a0 = i as f32 / segments as f32 * tau;
        let a1 = (i + 1) as f32 / segments as f32 * tau;
        let p0 = [a0.cos() * trunk_r, trunk_bottom, a0.sin() * trunk_r];
        let p1 = [a1.cos() * trunk_r, trunk_bottom, a1.sin() * trunk_r];
        let p2 = [a1.cos() * trunk_r, trunk_top, a1.sin() * trunk_r];
        let p3 = [a0.cos() * trunk_r, trunk_top, a0.sin() * trunk_r];
        push_tri(&mut v, p0, p1, p2, trunk_color, 1.0);
        push_tri(&mut v, p0, p2, p3, trunk_color, 1.0);
    }

    // Cone tiers
    let tiers = 6;
    for tier in 0..tiers {
        let t = tier as f32;
        let base_y = -1.45 + t * 0.78;
        let height = 1.35 - t * 0.07;
        let radius = 1.95 - t * 0.28;
        let apex = [0.0, base_y + height, 0.0];
        let green = [
            0.055 + t * 0.006,
            0.28 + t * 0.018,
            0.10 + t * 0.004,
        ];
        for i in 0..segments {
            let a0 = i as f32 / segments as f32 * tau;
            let a1 = (i + 1) as f32 / segments as f32 * tau;
            let p0 = [a0.cos() * radius, base_y, a0.sin() * radius];
            let p1 = [a1.cos() * radius, base_y, a1.sin() * radius];
            let shade = 0.78 + 0.22 * (a0.cos() * 0.5 + 0.5);
            push_tri(&mut v, p0, apex, p1, green, shade);
        }
    }

    // Snow-covered ground disc
    let ground_y = -2.02;
    let ground_r = 6.0;
    let ground_color = [0.62, 0.68, 0.76];
    for i in 0..segments {
        let a0 = i as f32 / segments as f32 * tau;
        let a1 = (i + 1) as f32 / segments as f32 * tau;
        let p0 = [a0.cos() * ground_r, ground_y, a0.sin() * ground_r];
        let p1 = [a1.cos() * ground_r, ground_y, a1.sin() * ground_r];
        push_tri(&mut v, [0.0, ground_y, 0.0], p1, p0, ground_color, 1.0);
    }

    v
}

/// Lights spiralling up the tree, plus a bright star at the top.
pub fn light_instances() -> Vec<Light> {
    let mut out = Vec::new();
    let mut rng: u64 = 0xC0FFEE;
    let palette: [[f32; 3]; 5] = [
        [1.00, 0.22, 0.18], // red
        [1.00, 0.72, 0.16], // gold
        [0.20, 1.00, 0.42], // green
        [0.25, 0.55, 1.00], // blue
        [1.00, 0.95, 0.80], // warm white
    ];

    let count = 320;
    for i in 0..count {
        let f = i as f32 / count as f32;
        let turns = 11.0;
        let angle = f * std::f32::consts::TAU * turns;
        let y = -1.50 + f * 4.55;
        // radius shrinks as we go up (cone silhouette)
        let r = (1.95 - f * 1.70) * (0.86 + 0.14 * lcg(&mut rng));
        let c = palette[(i * 7 + (lcg(&mut rng) * 5.0) as usize) % palette.len()];
        let size = 0.045 + lcg(&mut rng) * 0.035;
        out.push(Light {
            center_phase: [angle.cos() * r, y, angle.sin() * r, lcg(&mut rng)],
            color_size: [c[0], c[1], c[2], size],
        });
    }

    // Star / topper
    for i in 0..24 {
        let a = i as f32 / 24.0 * std::f32::consts::TAU;
        let r = 0.10 + lcg(&mut rng) * 0.16;
        out.push(Light {
            center_phase: [a.cos() * r, 3.35 + (lcg(&mut rng) - 0.5) * 0.22, a.sin() * r, lcg(&mut rng)],
            color_size: [1.0, 0.92, 0.45, 0.075 + lcg(&mut rng) * 0.05],
        });
    }
    out
}

pub const PARTICLE_COUNT: u32 = 4096;

pub fn initial_particles() -> Vec<Particle> {
    let mut rng: u64 = 0x5A0F_15AF;
    (0..PARTICLE_COUNT)
        .map(|_| {
            let x = (lcg(&mut rng) * 2.0 - 1.0) * 5.5;
            let y = -2.2 + lcg(&mut rng) * 8.7;
            let z = (lcg(&mut rng) * 2.0 - 1.0) * 5.5;
            Particle {
                pos_size: [x, y, z, 0.022 + lcg(&mut rng) * 0.045],
                vel_seed: [0.0, 0.0, 0.0, lcg(&mut rng)],
            }
        })
        .collect()
}
