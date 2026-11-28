//! Janela desktop sem barra de título do sistema: hospeda a UI (WebView2) e
//! expõe minimizar/maximizar/fechar/arrastar via IPC para o header do app.
#![windows_subsystem = "windows"]

use std::net::{SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::{Duration, Instant};

use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::{WebContext, WebViewBuilder};

const ADDR: &str = "127.0.0.1:7320";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn server_up() -> bool {
    let a: SocketAddr = ADDR.parse().unwrap();
    TcpStream::connect_timeout(&a, Duration::from_millis(300)).is_ok()
}

/// Sobe o laive-server ao lado deste exe se a porta ainda não responde.
fn ensure_server() {
    if server_up() {
        return;
    }
    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default();
    let _ = Command::new(dir.join("laive-server.exe")).current_dir(&dir).creation_flags(CREATE_NO_WINDOW).spawn();
    let t = Instant::now();
    while !server_up() && t.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(150));
    }
}

#[derive(Debug)]
enum Cmd {
    Drag,
    Min,
    ToggleMax,
    Close,
}

fn main() {
    ensure_server();

    let event_loop = EventLoopBuilder::<Cmd>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title("Laive Áudio Driver")
        .with_decorations(false)
        .with_maximized(true)
        .with_inner_size(LogicalSize::new(1400.0, 860.0))
        .with_min_inner_size(LogicalSize::new(900.0, 560.0))
        .build(&event_loop)
        .expect("janela");

    let data = std::env::var_os("LOCALAPPDATA").map(|l| std::path::PathBuf::from(l).join("LaiveAudioDriver").join("webview"));
    let mut ctx = WebContext::new(data);
    let _webview = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_url("http://localhost:7320")
        .with_ipc_handler(move |req| {
            let cmd = match req.body().as_str() {
                "drag" => Cmd::Drag,
                "min" => Cmd::Min,
                "max" => Cmd::ToggleMax,
                "close" => Cmd::Close,
                _ => return,
            };
            let _ = proxy.send_event(cmd);
        })
        .build(&window)
        .expect("webview");

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Cmd::Drag) => {
                let _ = window.drag_window();
            }
            Event::UserEvent(Cmd::Min) => window.set_minimized(true),
            Event::UserEvent(Cmd::ToggleMax) => window.set_maximized(!window.is_maximized()),
            Event::UserEvent(Cmd::Close) | Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                *flow = ControlFlow::Exit
            }
            _ => {}
        }
    });
}
