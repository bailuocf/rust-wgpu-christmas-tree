//! CPU-rendered HUD. A tiny 5x7 bitmap font is drawn into an RGBA8 bitmap,
//! uploaded with `Queue::write_texture` and blended on top of the scene.
//! This avoids egui entirely (no egui version matches wgpu 26).

use crate::common::{BackendInfo, FrameStat, HudToggle};

pub const HUD_W: u32 = 512;
pub const HUD_H: u32 = 336;

const SCALE: u32 = 2;          // each font pixel becomes 2x2
const GLYPH_W: u32 = 5;
const GLYPH_H: u32 = 7;
const ADVANCE: u32 = GLYPH_W * SCALE + 2;
const LINE_H: u32 = GLYPH_H * SCALE + 6;

type Rgb = [u8; 3];

const COL_BG: [u8; 4] = [10, 14, 26, 210];
const COL_BORDER: [u8; 4] = [70, 130, 170, 255];
const COL_TITLE: Rgb = [120, 230, 255];
const COL_LABEL: Rgb = [150, 170, 195];
const COL_VALUE: Rgb = [235, 240, 250];
const COL_GOOD: Rgb = [130, 255, 160];
const COL_WARN: Rgb = [255, 205, 110];
const COL_OFF: Rgb = [110, 120, 135];

/// 5x7 font. Each byte is one row; bit 4 = leftmost pixel, bit 0 = rightmost.
fn glyph(c: char) -> Option<[u8; 7]> {
    let g = match c {
        ' ' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C, 0x08],
        '/' => [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10],
        '%' => [0x19, 0x19, 0x02, 0x04, 0x08, 0x13, 0x13],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        '<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        '>' => [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        '#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        '*' => [0x00, 0x0A, 0x04, 0x1F, 0x04, 0x0A, 0x00],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '?' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
        _ => return None,
    };
    Some(g)
}

struct Canvas {
    px: Vec<u8>,
}

impl Canvas {
    fn new() -> Self {
        let mut px = vec![0u8; (HUD_W * HUD_H * 4) as usize];
        for c in px.chunks_exact_mut(4) {
            c.copy_from_slice(&COL_BG);
        }
        // border
        for x in 0..HUD_W {
            Self::set(&mut px, x, 0, COL_BORDER);
            Self::set(&mut px, x, HUD_H - 1, COL_BORDER);
        }
        for y in 0..HUD_H {
            Self::set(&mut px, 0, y, COL_BORDER);
            Self::set(&mut px, HUD_W - 1, y, COL_BORDER);
            Self::set(&mut px, 1, y, COL_BORDER);
            Self::set(&mut px, HUD_W - 2, y, COL_BORDER);
        }
        Self { px }
    }

    fn set(px: &mut [u8], x: u32, y: u32, c: [u8; 4]) {
        if x >= HUD_W || y >= HUD_H { return; }
        let i = ((y * HUD_W + x) * 4) as usize;
        px[i..i + 4].copy_from_slice(&c);
    }

    fn text(&mut self, mut x: u32, y: u32, s: &str, col: Rgb) {
        for ch in s.chars() {
            let g = glyph(ch.to_ascii_uppercase()).unwrap_or([0; 7]);
            for (row, bits) in g.iter().enumerate() {
                for cx in 0..5 {
                    if (bits >> (4 - cx)) & 1 == 1 {
                        for sy in 0..SCALE {
                            for sx in 0..SCALE {
                                Self::set(
                                    &mut self.px,
                                    x + cx * SCALE + sx,
                                    y + row as u32 * SCALE + sy,
                                    [col[0], col[1], col[2], 255],
                                );
                            }
                        }
                    }
                }
            }
            x += ADVANCE;
            if x + ADVANCE > HUD_W { break; }
        }
    }

    fn rule(&mut self, y: u32) {
        for x in 4..HUD_W - 4 {
            Self::set(&mut self.px, x, y, [55, 80, 105, 255]);
        }
    }
}

fn on_off(v: bool) -> (&'static str, Rgb) {
    if v { ("ON", COL_GOOD) } else { ("OFF", COL_OFF) }
}

/// Build the complete HUD bitmap for this frame.
pub fn build(
    stat: &FrameStat,
    t: &HudToggle,
    backend: &BackendInfo,
    particles: u32,
    params: &crate::common::EffectParams,
) -> Vec<u8> {
    if !t.enable_hud {
        return vec![0u8; (HUD_W * HUD_H * 4) as usize];
    }

    let mut c = Canvas::new();
    let x = 12u32;
    let mut y = 12u32;

    c.text(x, y, "RUST + WGPU 26 / WGSL", COL_TITLE);
    y += LINE_H;
    c.text(x, y, "CHRISTMAS TREE - GPU PARTICLES", COL_LABEL);
    y += LINE_H + 2;
    c.rule(y);
    y += 8;

    let (all, all_col) = on_off(t.enable_hud);
    c.text(x, y, &format!("[{}] HUD MASTER   F1", all), all_col);
    y += LINE_H;

    if t.show_fps {
        let (s, col) = on_off(t.show_fps);
        c.text(x, y, &format!("[{}] FPS      {:>8.1}", s, stat.fps()), col);
        y += LINE_H;
    }
    if t.show_frame_ms {
        let (s, col) = on_off(t.show_frame_ms);
        c.text(x, y, &format!("[{}] FRAME    {:>7.2} MS", s, stat.avg_ms()), col);
        y += LINE_H;
    }
    if t.show_p1 {
        let (s, col) = on_off(t.show_p1);
        c.text(x, y, &format!("[{}] 1% LOW   {:>7.1} FPS", s, stat.p1_low_fps()), col);
        y += LINE_H / 2 + 3;
        c.text(x + 5 * ADVANCE, y, &format!("{:>7.2} MS", stat.p1_low_ms()), COL_LABEL);
        y += LINE_H;
    }
    if t.show_backend {
        let (s, col) = on_off(t.show_backend);
        c.text(x, y, &format!("[{}] BACKEND  {}", s, backend.active), col);
        y += LINE_H;
    }

    y += 2;
    c.rule(y);
    y += 8;

    c.text(x, y, &format!("ADAPTER  {}", truncate(&backend.adapter_name, 30)), COL_VALUE);
    y += LINE_H;
    c.text(x, y, &format!("DRIVER   {}", truncate(&backend.driver, 30)), COL_LABEL);
    y += LINE_H;
    c.rule(y);
    y += 8;

    // Backend grid: which one is actually in use, and what wgpu 26 can offer.
    c.text(x, y, "RENDER BACKEND", COL_TITLE);
    y += LINE_H;
    c.text(x, y, &format!("  VULKAN {}", mark(backend, "VULKAN")), value_col(backend, "VULKAN"));
    c.text(x + 18 * ADVANCE, y, &format!("GL     {}", mark(backend, "OPENGL")), value_col(backend, "OPENGL"));
    y += LINE_H;
    c.text(x, y, &format!("  DX12   {}", mark(backend, "DX12")), value_col(backend, "DX12"));
    c.text(x + 18 * ADVANCE, y, &format!("METAL  {}", mark(backend, "METAL")), value_col(backend, "METAL"));
    y += LINE_H;
    c.text(x, y, "  DX11   REMOVED (WGPU 26)", COL_WARN);
    y += LINE_H;
    c.rule(y);
    y += 8;

    c.text(x, y, &format!("PARTICLES {}  WIND {:+.2}  T {:.1}", particles, params.wind, params.time), COL_LABEL);
    y += LINE_H;
    c.text(x, y, "F2 FPS F3 MS F4 1% F5 GPU  ESC QUIT", COL_LABEL);

    c.px
}

fn value_col(b: &BackendInfo, name: &str) -> Rgb {
    if b.active == name { COL_GOOD } else if b.has(name) { COL_VALUE } else { COL_OFF }
}

fn mark(b: &BackendInfo, name: &str) -> &'static str {
    if b.active == name { "ACTIVE" } else if b.has(name) { "READY" } else { "N/A" }
}

fn truncate(s: &str, n: usize) -> String {
    let s = s.replace(|c: char| !c.is_ascii_alphanumeric() && c != ' ' && c != '-', "");
    if s.len() > n { s[..n].to_string() } else { s }
}
