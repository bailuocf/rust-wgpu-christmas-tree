//! Shared WGSL preludes, the effect parameter bus, frame statistics,
//! HUD toggles, backend introspection and the small matrix helpers.

// ---------------------------------------------------------------------------
// WGSL preludes (prepended to shader bodies at runtime so there is no
// duplication of the struct layouts between shaders and Rust).
// ---------------------------------------------------------------------------

pub const GLOBALS_WGSL: &str = r#"
struct Globals {
    view_proj : mat4x4<f32>,
    cam_right : vec4<f32>,
    cam_up    : vec4<f32>,
    params    : vec4<f32>,   // time, dt, flash_rate, wind
    params2   : vec4<f32>,   // snow_speed, snow_density, gesture, _
    screen    : vec4<f32>,   // width, height, 1/width, 1/height
};
"#;

pub const PARTICLE_WGSL: &str = r#"
struct Particle {
    pos  : vec3<f32>,
    size : f32,
    vel  : vec3<f32>,
    seed : f32,
};
"#;

/// Build a flat `[f32; 36]` uniform (144 bytes) matching `Globals`.
pub struct GlobalsBuilder {
    pub d: [f32; 36],
}

impl GlobalsBuilder {
    pub fn new() -> Self {
        Self { d: [0.0; 36] }
    }

    pub fn view_proj(mut self, m: &[f32; 16]) -> Self {
        self.d[0..16].copy_from_slice(m);
        self
    }

    pub fn basis(mut self, right: [f32; 3], up: [f32; 3]) -> Self {
        self.d[16..19].copy_from_slice(&right);
        self.d[20..23].copy_from_slice(&up);
        self
    }

    pub fn params(mut self, time: f32, dt: f32, flash_rate: f32, wind: f32) -> Self {
        self.d[24] = time;
        self.d[25] = dt;
        self.d[26] = flash_rate;
        self.d[27] = wind;
        self
    }

    pub fn params2(mut self, snow_speed: f32, snow_density: f32, gesture: f32) -> Self {
        self.d[28] = snow_speed;
        self.d[29] = snow_density;
        self.d[30] = gesture;
        self
    }

    pub fn screen(mut self, w: u32, h: u32) -> Self {
        self.d[32] = w as f32;
        self.d[33] = h as f32;
        self.d[34] = 1.0 / w.max(1) as f32;
        self.d[35] = 1.0 / h.max(1) as f32;
        self
    }
}

// ---------------------------------------------------------------------------
// Effect parameter bus: the renderer only reads this; where values come from
// (here: an automatic time-driven source) is irrelevant to the render loop.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub struct EffectParams {
    pub time: f32,
    pub wind: f32,
    pub snow_speed: f32,
    pub snow_density: f32,
    pub light_flash_rate: f32,
    pub gesture_strength: f32,
}

impl Default for EffectParams {
    fn default() -> Self {
        Self {
            time: 0.0,
            wind: 0.25,
            snow_speed: 1.0,
            snow_density: 0.85,
            light_flash_rate: 2.2,
            gesture_strength: 0.0,
        }
    }
}

pub trait ParamSource {
    fn update(&mut self, dt: f32) -> EffectParams;
}

/// Default automatic source. Time is accumulated here (not reset each frame).
pub struct AutoSource {
    params: EffectParams,
}

impl AutoSource {
    pub fn new() -> Self {
        Self { params: EffectParams::default() }
    }
}

impl ParamSource for AutoSource {
    fn update(&mut self, dt: f32) -> EffectParams {
        self.params.time += dt;
        let t = self.params.time;
        self.params.wind = 0.25 + (t * 0.35).sin() * 0.55;
        self.params
    }
}

// ---------------------------------------------------------------------------
// Rolling frame statistics: average FPS, average frame time and 1% low.
// ---------------------------------------------------------------------------

pub struct FrameStat {
    history: Vec<f32>,
    ptr: usize,
    filled: usize,
}

impl FrameStat {
    pub fn new(window: usize) -> Self {
        Self { history: vec![0.0; window], ptr: 0, filled: 0 }
    }

    pub fn push(&mut self, dt_ms: f32) {
        self.history[self.ptr] = dt_ms;
        self.ptr = (self.ptr + 1) % self.history.len();
        if self.filled < self.history.len() {
            self.filled += 1;
        }
    }

    fn samples(&self) -> &[f32] {
        if self.filled < self.history.len() {
            &self.history[..self.filled]
        } else {
            &self.history[..]
        }
    }

    pub fn avg_ms(&self) -> f32 {
        let s = self.samples();
        if s.is_empty() { return 0.0; }
        s.iter().sum::<f32>() / s.len() as f32
    }

    pub fn fps(&self) -> f32 {
        let ms = self.avg_ms();
        if ms > 0.0 { 1000.0 / ms } else { 0.0 }
    }

    /// Average of the slowest 1% of frames, expressed in milliseconds.
    pub fn p1_low_ms(&self) -> f32 {
        let s = self.samples();
        if s.is_empty() { return 0.0; }
        let mut v: Vec<f32> = s.to_vec();
        v.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
        let n = ((v.len() as f32 * 0.01).ceil() as usize).max(1);
        v[..n].iter().sum::<f32>() / n as f32
    }

    /// The same 1% low, converted to an FPS figure.
    pub fn p1_low_fps(&self) -> f32 {
        let ms = self.p1_low_ms();
        if ms > 0.0 { 1000.0 / ms } else { 0.0 }
    }
}

// ---------------------------------------------------------------------------
// Independent HUD switches.
// ---------------------------------------------------------------------------

pub struct HudToggle {
    pub enable_hud: bool,
    pub show_fps: bool,
    pub show_frame_ms: bool,
    pub show_p1: bool,
    pub show_backend: bool,
}

impl Default for HudToggle {
    fn default() -> Self {
        Self {
            enable_hud: true,
            show_fps: true,
            show_frame_ms: true,
            show_p1: true,
            show_backend: true,
        }
    }
}

// ---------------------------------------------------------------------------
// Backend introspection. Read from the *real* adapter, never guessed from OS.
// ---------------------------------------------------------------------------

pub struct BackendInfo {
    pub active: String,
    pub adapter_name: String,
    pub driver: String,
    pub available: Vec<String>,
}

impl BackendInfo {
    pub fn from_wgpu(info: &wgpu::AdapterInfo, adapters: &[wgpu::AdapterInfo]) -> Self {
        let mut available: Vec<String> = adapters.iter().map(|a| backend_name(a.backend).to_string()).collect();
        available.sort();
        available.dedup();
        Self {
            active: backend_name(info.backend).to_string(),
            adapter_name: info.name.clone(),
            driver: if info.driver.is_empty() { info.driver_info.clone() } else { format!("{} {}", info.driver, info.driver_info).trim().to_string() },
            available,
        }
    }

    pub fn has(&self, name: &str) -> bool {
        self.available.iter().any(|s| s == name)
    }
}

pub fn backend_name(b: wgpu::Backend) -> &'static str {
    match b {
        wgpu::Backend::Vulkan => "VULKAN",
        wgpu::Backend::Gl => "OPENGL",
        wgpu::Backend::Dx12 => "DX12",
        wgpu::Backend::Metal => "METAL",
        wgpu::Backend::BrowserWebGpu => "WEBGPU",
        wgpu::Backend::Noop => "NOOP",
    }
}

/// Backend selection: `WGPU_BACKEND=vulkan|gl|dx12|metal` (wgpu's own env var).
/// By default we enumerate PRIMARY + GL so the HUD can report the real status
/// of both Vulkan and OpenGL on this machine; `request_adapter` still prefers
/// the high-performance (discrete) Vulkan adapter.
pub fn choose_backends() -> wgpu::Backends {
    wgpu::Backends::from_env()
        .unwrap_or(wgpu::Backends::PRIMARY | wgpu::Backends::GL)
}

// ---------------------------------------------------------------------------
// Minimal column-major 4x4 matrix helpers (wgpu uses D3D/Metal 0..1 depth).
// ---------------------------------------------------------------------------

pub fn mat4_mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut o = [0.0f32; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = a[0 * 4 + r] * b[c * 4 + 0]
                + a[1 * 4 + r] * b[c * 4 + 1]
                + a[2 * 4 + r] * b[c * 4 + 2]
                + a[3 * 4 + r] * b[c * 4 + 3];
        }
    }
    o
}

pub fn perspective(fovy_rad: f32, aspect: f32, near: f32, far: f32) -> [f32; 16] {
    let f = 1.0 / (fovy_rad * 0.5).tan();
    let mut m = [0.0f32; 16];
    m[0] = f / aspect;
    m[5] = f;
    m[10] = far / (near - far);
    m[11] = -1.0;
    m[14] = far * near / (near - far);
    m
}

/// Returns (view matrix, camera right, camera up).
pub fn look_at(eye: [f32; 3], center: [f32; 3], up: [f32; 3]) -> ([f32; 16], [f32; 3], [f32; 3]) {
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: [f32; 3], b: [f32; 3]| [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let norm = |a: [f32; 3]| {
        let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-6);
        [a[0] / l, a[1] / l, a[2] / l]
    };
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

    let z = norm(sub(eye, center));
    let x = norm(cross(up, z));
    let y = cross(z, x);

    let m = [
        x[0], y[0], z[0], 0.0,
        x[1], y[1], z[1], 0.0,
        x[2], y[2], z[2], 0.0,
        -dot(x, eye), -dot(y, eye), -dot(z, eye), 1.0,
    ];
    (m, x, y)
}
