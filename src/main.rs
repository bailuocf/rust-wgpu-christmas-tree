//! Rust + wgpu 26 / WGSL Christmas tree
//!
//!   cargo run --release
//!
//! Environment:
//!   WGPU_BACKEND=vulkan|gl|dx12|metal   select backend (wgpu's own env var)
//!   RUST_LOG=info                       print detected backend / adapter
//!
//! Keys:
//!   F1  toggle whole HUD
//!   F2  toggle FPS
//!   F3  toggle frame time
//!   F4  toggle 1% low
//!   F5  toggle backend panel
//!   Esc quit

mod common;
mod geometry;
mod hud;
mod renderer;

use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};
use winit::event::KeyEvent;

use renderer::Renderer;

struct App {
    renderer: Option<Renderer>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.renderer.is_some() { return; }

        let attrs = Window::default_attributes()
            .with_title("Rust + wgpu 26 - Christmas Tree")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0f64, 800.0f64));
        let window = Arc::new(el.create_window(attrs).expect("create window"));

        match Renderer::new(window.clone()) {
            Ok(r) => {
                window.set_title(&format!(
                    "Christmas Tree | {} | {}",
                    r.backend.active, r.backend.adapter_name
                ));
                println!("Backend   : {}", r.backend.active);
                println!("Adapter   : {}", r.backend.adapter_name);
                println!("Driver    : {}", r.backend.driver);
                println!("Available : {:?}", r.backend.available);
                println!("Particles : 4096 (GPU compute)  |  F1..F5 = HUD switches, Esc = quit");
                window.request_redraw();
                self.renderer = Some(r);
            }
            Err(e) => {
                eprintln!("failed to initialise renderer: {e:#}");
                el.exit();
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(r) = self.renderer.as_mut() else { return; };

        match event {
            WindowEvent::CloseRequested => el.exit(),

            WindowEvent::KeyboardInput { event, .. } => {
                let KeyEvent { physical_key, state, repeat, .. } = event;
                if state != ElementState::Pressed || repeat { return; }
                if let PhysicalKey::Code(code) = physical_key {
                    if code == KeyCode::Escape {
                        el.exit();
                    } else if r.toggle_key(code) {
                        r.window.request_redraw();
                    }
                }
            }

            WindowEvent::Resized(size) => {
                r.resize(size.width, size.height);
            }

            WindowEvent::RedrawRequested => {
                r.render();
                r.window.request_redraw();
            }

            _ => {}
        }
    }
}

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("warn"),
    ).init();

    let event_loop = EventLoop::new()?;
    let mut app = App { renderer: None };
    event_loop.run_app(&mut app)?;
    Ok(())
}
