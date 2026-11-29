use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::{Duration, Instant};

use reqwest::{Url, blocking::Client, redirect::Policy};
use serde_json::Value;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use windows_sys::Win32::UI::{
    Shell::ShellExecuteW,
    WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL},
};
use wry::{WebContext, WebViewBuilder};

const PANEL_URL: &str = "http://localhost:7320/";
const PROBE_URL: &str = "http://127.0.0.1:7320";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn is_laive_host(info: &Value) -> bool {
    info["app_id"] == "com.laive.audio" && info["panel_api"] == 2 && info["ws_path"] == "/ws"
}

fn is_panel_url(url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| {
        url.scheme() == "http"
            && url.host_str() == Some("localhost")
            && url.port() == Some(7320)
            && url.username().is_empty()
            && url.password().is_none()
    })
}

fn panel_address(info: &Value) -> Option<Url> {
    if !is_laive_host(info) {
        return None;
    }
    let address = Url::parse(info["lan_url"].as_str()?).ok()?;
    if address.username().is_empty()
        && address.password().is_none()
        && address.path() == "/"
        && address.query().is_none()
        && address.fragment().is_none()
        && (is_panel_url(address.as_str()) || address.scheme() == "https")
    {
        Some(address)
    } else {
        None
    }
}

fn server_panel(http: &Client) -> Option<Url> {
    let response = http.get(format!("{PROBE_URL}/api/info")).send().ok()?;
    if !response.status().is_success() {
        return None;
    }
    let info = serde_json::from_reader(response.take(8192)).ok()?;
    let address = panel_address(&info)?;
    let root = http.get(format!("{PROBE_URL}/")).send().ok()?;
    root.status().is_success().then_some(address)
}

fn ensure_server() -> Result<Url, String> {
    let http = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_millis(500))
        .build()
        .map_err(|error| format!("Falha ao preparar a conexão local. {error}"))?;
    if let Some(address) = server_panel(&http) {
        return Ok(address);
    }
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let dir = exe.parent().ok_or("Pasta do aplicativo indisponível.")?;
    let mut child = Command::new(dir.join("laive-server.exe"))
        .current_dir(dir)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|error| format!("Falha ao iniciar o motor Laive. {error}"))?;
    let until = Instant::now() + Duration::from_secs(8);
    while Instant::now() < until {
        if let Some(address) = server_panel(&http) {
            return Ok(address);
        }
        if let Some(exit) = child.try_wait().map_err(|error| error.to_string())? {
            return Err(format!(
                "O motor encerrou antes de disponibilizar o painel ({exit}). Verifique a porta 7320 e a instalação."
            ));
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    Err("O motor iniciou, mas o painel não respondeu na porta 7320.".into())
}

fn open_panel_in_browser(address: &Url) -> bool {
    let verb: Vec<u16> = "open".encode_utf16().chain([0]).collect();
    let address: Vec<u16> = address.as_str().encode_utf16().chain([0]).collect();
    // Buffers UTF-16 terminados em NUL e válidos durante a chamada.
    (unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            address.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize) > 32
}

fn show_startup_error(message: &str) {
    let title: Vec<u16> = "Laive Áudio Driver".encode_utf16().chain([0]).collect();
    let message: Vec<u16> = message.encode_utf16().chain([0]).collect();
    // Buffers UTF-16 terminados em NUL e válidos durante a chamada.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[derive(Debug)]
enum Cmd {
    Drag,
    Min,
    ToggleMax,
    Close,
}

pub fn run() -> std::process::ExitCode {
    let address = match ensure_server() {
        Ok(address) => address,
        Err(message) => {
            show_startup_error(&message);
            return std::process::ExitCode::FAILURE;
        }
    };
    if address.scheme() == "https" {
        if open_panel_in_browser(&address) {
            return std::process::ExitCode::SUCCESS;
        }
        show_startup_error("Falha ao abrir o painel HTTPS no navegador padrão.");
        return std::process::ExitCode::FAILURE;
    }

    let event_loop = EventLoopBuilder::<Cmd>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = match WindowBuilder::new()
        .with_title("Laive Áudio Driver")
        .with_decorations(false)
        .with_maximized(true)
        .with_inner_size(LogicalSize::new(1400.0, 860.0))
        .with_min_inner_size(LogicalSize::new(900.0, 560.0))
        .build(&event_loop)
    {
        Ok(window) => window,
        Err(error) => {
            show_startup_error(&format!("Falha ao abrir a janela. {error}"));
            return std::process::ExitCode::FAILURE;
        }
    };

    let data = std::env::var_os("LOCALAPPDATA").map(|l| std::path::PathBuf::from(l).join("LaiveAudioDriver").join("webview"));
    let mut ctx = WebContext::new(data);
    let _webview = match WebViewBuilder::new_with_web_context(&mut ctx)
        .with_url(PANEL_URL)
        .with_ipc_handler(move |req| {
            if !is_panel_url(&req.uri().to_string()) {
                return;
            }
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
    {
        Ok(webview) => webview,
        Err(error) => {
            if open_panel_in_browser(&address) {
                return std::process::ExitCode::SUCCESS;
            }
            show_startup_error(&format!("Falha ao inicializar o WebView2. {error}"));
            return std::process::ExitCode::FAILURE;
        }
    };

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
    })
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
