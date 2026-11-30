mod audio_io;
mod auth;
mod copilot;
mod discovery;
mod net_bridge;
mod obs_check;
mod pairing;
mod recording;
mod panel_access;
mod secret;
mod shm;
mod store;
mod web_monitor;

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, State,
    },
    http::{header::AUTHORIZATION, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use laive_core::{
    model::{
        Alert, BridgeContent, BridgeRole, BridgeState, BridgeStatus, ConnectionInfo, ConsoleStatus, MeterFrame, MixerState, ScenePreset,
        SubgroupState, MAX_CHANNELS, SAMPLE_RATE_HZ,
    },
    monitor::Monitor,
    protocol::{ClientCommand, ServerEvent},
};
use laive_dsp::{gain_to_db, LiveAudioEngine};
use laive_x32::{AdapterError, X32OscAdapter};
use serde::Serialize;
use tokio::sync::{broadcast, RwLock};
use tower_http::services::ServeDir;
use tracing::{info, warn};
use uuid::Uuid;

const HTTP_PORT: u16 = 7320;
/// Transportes implementados (a UI mostra "Laive Bridge" como indisponível).
const MODE_USB: &str = "USB Local (X-USB)";
const MODE_OSC: &str = "OSC na X32 + Captura L-R";
const MODE_BRIDGE: &str = "Laive Bridge (UDP Gigabit)";

struct AudioRuntime {
    input_queue: Arc<Mutex<VecDeque<f32>>>,
    output_queue: Arc<Mutex<VecDeque<f32>>>,
    audio_handle: audio_io::AudioDeviceHandle,
    input_channels: Arc<std::sync::atomic::AtomicUsize>,
    remote_queue: Arc<Mutex<VecDeque<f32>>>,
    virtual_output: bool,
    shm_writer: Option<shm::ShmAudioWriter>,
    /// Master para a thread do Laive Bridge (modo fonte).
    bridge_tx: Option<std::sync::mpsc::SyncSender<Vec<f32>>>,
    /// O que a fonte envia: Master, as 32 entradas (motor remoto) ou o Cue.
    bridge_content: BridgeContent,
}

#[derive(Clone)]
struct AppState {
    mixer: Arc<RwLock<MixerState>>,
    engine: Arc<RwLock<LiveAudioEngine>>,
    runtime: Arc<Mutex<AudioRuntime>>,
    tx: broadcast::Sender<String>,
    lan_url: String,
    /// `None` = login desligado (WORKOS_CLIENT_ID ausente).
    auth: Option<Arc<auth::Auth>>,
    /// Geração da troca de cena em andamento; uma troca nova cancela o fade da anterior.
    scene_gen: Arc<std::sync::atomic::AtomicU64>,
    /// Serializa apenas operações que precisam persistir ou reconfigurar recursos.
    operations: Arc<tokio::sync::Mutex<()>>,
    recorder: Arc<Mutex<Option<recording::Recording>>>,
    bridge_config: Arc<Mutex<Option<net_bridge::BridgeConfig>>>,
    /// Laive Bridge ligado (fonte ou destino).
    bridge: Arc<Mutex<Option<net_bridge::BridgeHandle>>>,
    /// Último erro ao ligar a ponte; limpo ao ligar ou parar.
    bridge_error: Arc<Mutex<String>>,
    /// Pareamento por 1 clique; `None` se a porta estava ocupada.
    pairing: Option<Arc<pairing::Pairing>>,
    /// Esta máquina só recebe áudio da rede: o laço local de mixagem fica parado.
    dest_mode: Arc<std::sync::atomic::AtomicBool>,
    /// As entradas do motor vêm da rede (destino do tipo `Inputs`), não da placa.
    remote_inputs: Arc<std::sync::atomic::AtomicBool>,
    /// Alertas ativos do monitor de áudio (quem conecta agora precisa recebê-los de cara).
    alerts: Arc<Mutex<Vec<Alert>>>,
    /// Último quadro de medidores, para as ferramentas do co-piloto.
    last_meters: Arc<Mutex<Option<MeterFrame>>>,
    http: reqwest::Client,
    /// Conversas simultâneas com a IA (cada uma custa tokens).
    chat_slots: Arc<tokio::sync::Semaphore>,
    /// Retorno de áudio em tempo real para o navegador (`/ws/monitor`).
    monitor_hub: web_monitor::WebMonitorHub,
}

#[derive(Serialize)]
struct HostInfo {
    app_id: &'static str,
    panel_api: u8,
    name: String,
    version: String,
    lan_url: String,
    ws_path: String,
    os: String,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter("laive_server=info,laive_x32=info")
        .init();

    let public_origin = std::env::var("LAIVE_PUBLIC_ORIGIN").ok().map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let (access, auth) = match auth::Auth::from_env(store::data_dir(), public_origin.is_some())
        .and_then(|auth| Ok((panel_access::PanelAccess::new(public_origin, auth.is_some())?, auth)))
    {
        Ok(config) => config,
        Err(error) => {
            warn!("Painel desativado por erro de configuração: {error}");
            (panel_access::PanelAccess::disabled(), None)
        }
    };
    let lan_url = access.url().to_owned();
    let addr = SocketAddr::from(([127, 0, 0, 1], HTTP_PORT));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Falha ao abrir porta HTTP/WebSocket 7320");

    let mut initial_mixer = MixerState::default_church_setup();
    // Cenas de fábrica nascem sem foto: dá a elas o mix inicial para escopo, fade e "alterada" funcionarem.
    let base = initial_mixer.capture_snapshot();
    for sc in initial_mixer.scenes.iter_mut().filter(|s| s.snapshot.is_none()) {
        sc.snapshot = Some(base.clone());
    }
    store::apply_user_data(&mut initial_mixer);
    match store::load_presets() {
        Some(saved) => initial_mixer.eq_presets = saved,
        None => {
            if let Err(error) = store::save_presets(&initial_mixer.eq_presets) {
                warn!("Não foi possível gravar os presets de EQ: {error}");
            }
        }
    }
    initial_mixer.connection.available_inputs = audio_io::list_input_devices();
    initial_mixer.connection.available_outputs = audio_io::list_output_devices();
    let machine_settings = store::load_machine_settings();
    initial_mixer.connection.machine_profile = machine_settings.machine_profile;
    if let Some(name) = machine_settings.input_device {
        initial_mixer.connection.input_device = name;
    }
    if let Some(name) = machine_settings.output_device {
        initial_mixer.connection.output_device = name;
    }
    for (devices, selected) in [
        (&mut initial_mixer.connection.available_inputs, &initial_mixer.connection.input_device),
        (&mut initial_mixer.connection.available_outputs, &initial_mixer.connection.output_device),
    ] {
        if !devices.contains(selected) {
            devices.push(selected.clone());
        }
    }
    initial_mixer.connection.local_monitor_follow_solo = machine_settings.local_monitor_follow_solo;
    initial_mixer.connection.obs_diagnostics = obs_check::detect(&initial_mixer.connection.available_outputs);

    let input_queue = Arc::new(Mutex::new(VecDeque::with_capacity(16_384)));
    let output_queue = Arc::new(Mutex::new(VecDeque::with_capacity(16_384)));
    let input_channels = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let dest_mode = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let audio_handle = audio_io::AudioDeviceHandle::spawn(
        initial_mixer.connection.input_device.clone(),
        initial_mixer.connection.output_device.clone(),
        input_queue.clone(),
        output_queue.clone(),
        input_channels.clone(),
        dest_mode.clone(),
    );
    let sample_rate = SAMPLE_RATE_HZ;
    initial_mixer.connection.sample_rate_hz = sample_rate;

    let shm_writer = shm::ShmAudioWriter::open_or_create(sample_rate);
    initial_mixer.connection.asio_shm_active = shm_writer.is_some();

    let runtime = Arc::new(Mutex::new(AudioRuntime {
        input_queue,
        output_queue,
        audio_handle,
        input_channels,
        remote_queue: Arc::new(Mutex::new(VecDeque::new())),
        virtual_output: output_carries_program(&initial_mixer.connection.output_device),
        shm_writer,
        bridge_tx: None,
        bridge_content: BridgeContent::Master,
    }));

    let (tx, _) = broadcast::channel::<String>(64);
    let state = AppState {
        mixer: Arc::new(RwLock::new(initial_mixer)),
        engine: Arc::new(RwLock::new(LiveAudioEngine::new(sample_rate))),
        runtime,
        tx,
        lan_url: lan_url.clone(),
        auth,
        scene_gen: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        operations: Arc::default(),
        recorder: Arc::default(),
        bridge_config: Arc::default(),
        bridge: Arc::default(),
        bridge_error: Arc::default(),
        pairing: pairing::Pairing::start().map(Arc::new).map_err(|e| warn!("{e}")).ok(),
        dest_mode,
        remote_inputs: Arc::default(),
        alerts: Arc::default(),
        last_meters: Arc::default(),
        http: reqwest::Client::builder()
            .timeout(Duration::from_secs(120))
            .build()
            .expect("cliente HTTP"),
        chat_slots: Arc::new(tokio::sync::Semaphore::new(2)),
        monitor_hub: web_monitor::WebMonitorHub::new(),
    };
    if state.auth.is_none() {
        info!("Sem sessão WorkOS: o painel só admite acesso local se a configuração estiver válida.");
    } else {
        info!("Login WorkOS ativo: o WebSocket exige token válido.");
    }

    resume_bridge(&state).await;
    spawn_audio_loop(state.clone(), sample_rate);
    spawn_console_heartbeat(state.clone());
    spawn_bridge_watcher(state.clone());

    let ui_dist = resolve_ui_dist();
    info!("Servindo interface a partir de: {}", ui_dist.display());

    let app = Router::new()
        .route("/api/info", get(get_host_info))
        .route("/api/auth/config", get(get_auth_config))
        .route("/ws", get(ws_handler))
        .route("/ws/monitor", get(ws_monitor_handler))
        .route("/api/copilot/chat", axum::routing::post(copilot_chat))
        .route("/api/copilot/history", get(copilot_history_get).put(copilot_history_put))
        .fallback_service(ServeDir::new(ui_dist))
        .layer(axum::middleware::from_fn_with_state(access, panel_access::restrict))
        .with_state(state);

    info!("Laive Áudio Driver Host rodando em http://localhost:{HTTP_PORT}");
    info!("Endereço do painel: {lan_url}");
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
        .await
        .expect("Servidor encerrado");
}

#[derive(serde::Deserialize)]
struct CopilotRequest {
    messages: Vec<copilot::ChatMsg>,
}

fn copilot_error(status: StatusCode, msg: &str) -> Response {
    (status, Json(serde_json::json!({ "error": msg }))).into_response()
}

/// Acesso ao co-piloto e ao histórico. Com login ligado exige o mesmo token do WebSocket; sem login só
/// aceita a própria máquina, porque cada pergunta gasta créditos da API e o histórico é do usuário.
async fn copilot_gate(state: &AppState, peer: SocketAddr, headers: &HeaderMap) -> Result<Option<String>, Response> {
    match &state.auth {
        Some(auth) => {
            let token = headers
                .get(AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer "));
            if let Some(token) = token
                && let Some(session) = auth.verify(token).await
            {
                return Ok(Some(session.user_id));
            }
            Err(copilot_error(StatusCode::UNAUTHORIZED, "unauthorized"))
        }
        None if !peer.ip().is_loopback() => {
            Err(copilot_error(StatusCode::FORBIDDEN, "Sem login ligado, a IA só aceita acesso da própria máquina."))
        }
        None => Ok(None),
    }
}

fn chat_history_error(error: store::ChatHistoryError) -> Response {
    match error {
        store::ChatHistoryError::Conflict => {
            copilot_error(StatusCode::CONFLICT, "O histórico foi atualizado em outra sessão.")
        }
        store::ChatHistoryError::Limit => {
            copilot_error(StatusCode::BAD_REQUEST, "Limite de pastas ou conversas excedido.")
        }
        store::ChatHistoryError::Storage(error) => {
            warn!("Falha de armazenamento no histórico do co-piloto: {error}");
            copilot_error(StatusCode::INTERNAL_SERVER_ERROR, "Falha ao acessar o histórico.")
        }
    }
}

async fn copilot_history_get(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    let user_id = match copilot_gate(&state, peer, &headers).await {
        Ok(user_id) => user_id,
        Err(response) => return response,
    };
    match tokio::task::spawn_blocking(move || store::load_chat_history(user_id.as_deref())).await {
        Ok(Ok(history)) => ([(axum::http::header::CACHE_CONTROL, "no-store")], Json(history)).into_response(),
        Ok(Err(error)) => chat_history_error(error),
        Err(_) => copilot_error(StatusCode::INTERNAL_SERVER_ERROR, "Falha ao ler o histórico."),
    }
}

async fn copilot_history_put(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(history): Json<store::VersionedChatHistory>,
) -> Response {
    let user_id = match copilot_gate(&state, peer, &headers).await {
        Ok(user_id) => user_id,
        Err(response) => return response,
    };
    match tokio::task::spawn_blocking(move || store::save_chat_history(user_id.as_deref(), history)).await {
        Ok(Ok(revision)) => Json(serde_json::json!({ "revision": revision })).into_response(),
        Ok(Err(error)) => chat_history_error(error),
        Err(_) => copilot_error(StatusCode::INTERNAL_SERVER_ERROR, "Falha ao gravar o histórico."),
    }
}

/// Chat com o co-piloto.
async fn copilot_chat(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<CopilotRequest>,
) -> Response {
    if let Err(r) = copilot_gate(&state, peer, &headers).await {
        return r;
    }
    let Some(key) = copilot::config_var("ANTHROPIC_API_KEY") else {
        return copilot_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "IA desligada: defina a variável ANTHROPIC_API_KEY (no Windows, nas variáveis de ambiente do usuário).",
        );
    };
    if let Err(msg) = copilot::validate(&req.messages) {
        return copilot_error(StatusCode::BAD_REQUEST, &msg);
    }
    let Ok(_slot) = state.chat_slots.try_acquire() else {
        return copilot_error(StatusCode::TOO_MANY_REQUESTS, "A IA está respondendo outras perguntas; tente em instantes.");
    };

    let live = copilot::Live {
        mixer: state.mixer.read().await.clone(),
        meters: state.last_meters.lock().ok().and_then(|m| m.clone()),
        alerts: state.alerts.lock().map(|a| a.clone()).unwrap_or_default(),
    };
    let model = copilot::config_var("LAIVE_COPILOT_MODEL").unwrap_or_else(|| copilot::DEFAULT_MODEL.to_string());
    let workspace = copilot::config_var("ANTHROPIC_WORKSPACE_ID");
    match copilot::chat(&state.http, copilot::API_URL, &key, workspace.as_deref(), &model, &req.messages, &live).await {
        Ok(reply) => Json(serde_json::json!({ "reply": reply })).into_response(),
        Err(msg) => {
            warn!("co-piloto: {msg}");
            copilot_error(StatusCode::BAD_GATEWAY, &msg)
        }
    }
}

fn resolve_ui_dist() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent() {
            let beside = dir.join("ui");
            if beside.join("index.html").exists() {
                return beside;
            }
        }
    PathBuf::from("ui/dist")
}

async fn get_host_info(State(state): State<AppState>) -> Json<HostInfo> {
    Json(HostInfo {
        app_id: "com.laive.audio",
        panel_api: 2,
        name: "Laive Áudio Driver".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        lan_url: state.lan_url,
        ws_path: "/ws".to_string(),
        os: std::env::consts::OS.to_string(),
    })
}

async fn get_auth_config(State(state): State<AppState>) -> impl IntoResponse {
    let auth = state.auth.as_deref();
    (
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({
            "clientId": auth.map(auth::Auth::client_id),
            "apiHostname": auth.map(auth::Auth::api_hostname),
        })),
    )
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> impl IntoResponse {
    ws.max_message_size(2 * 1024 * 1024)
        .max_frame_size(2 * 1024 * 1024)
        .on_upgrade(move |socket| handle_socket(socket, state))
}

async fn ws_monitor_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> impl IntoResponse {
    ws.max_message_size(20 * 1024)
        .max_frame_size(20 * 1024)
        .on_upgrade(move |socket| web_monitor::handle_monitor_socket(socket, state.monitor_hub, state.auth))
}

async fn handle_socket(mut socket: WebSocket, state: AppState) {
    let mut session = match auth::begin_session(&mut socket, state.auth.as_deref()).await {
        Ok(session) => session,
        Err(()) => return,
    };
    let mut rx = state.tx.subscribe();

    let initial = {
        let guard = state.mixer.read().await;
        serde_json::to_string(&ServerEvent::FullState {
            state: guard.clone(),
        })
        .unwrap_or_default()
    };
    if socket.send(Message::Text(initial.into())).await.is_err() {
        return;
    }
    let alerts = state.alerts.lock().map(|a| a.clone()).unwrap_or_default();
    if !alerts.is_empty()
        && let Ok(json) = serde_json::to_string(&ServerEvent::Alerts { alerts }) {
            let _ = socket.send(Message::Text(json.into())).await;
        }

    loop {
        tokio::select! {
            biased;
            _ = auth::wait_for_expiry(session.as_ref()) => {
                let Some(auth) = &state.auth else { break; };
                let Some(renewed) = auth::renew_session(&mut socket, auth, session.as_ref()).await else { break; };
                session = Some(renewed);
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        match serde_json::from_str::<ClientCommand>(&text) {
                            Ok(cmd) => apply_command(&state, cmd).await,
                            Err(err) => warn!("Comando WebSocket inválido: {err}"),
                        }
                    }
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    _ => {}
                }
            }
            message = rx.recv() => {
                let msg = match message {
                    Ok(msg) => msg,
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let state = state.mixer.read().await.clone();
                        match serde_json::to_string(&ServerEvent::FullState { state }) {
                            Ok(snapshot) => snapshot,
                            Err(_) => break,
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                };
                if socket.send(Message::Text(msg.into())).await.is_err() {
                    break;
                }
            }
        }
    }
}

async fn apply_bridge_command(state: &AppState, cmd: ClientCommand) -> Option<ClientCommand> {
    if !matches!(cmd,
        ClientCommand::StartBridge { .. }
            | ClientCommand::StopBridge
            | ClientCommand::SetSubscription { .. }
            | ClientCommand::PairSearch { .. }
            | ClientCommand::PairAnswer { .. }
    ) {
        return Some(cmd);
    }
    let _operation = state.operations.lock().await;
    if matches!(cmd, ClientCommand::StartBridge { .. } | ClientCommand::StopBridge)
        && let Some(pairing) = &state.pairing
    {
        pairing.reset();
    }
    match cmd {
        ClientCommand::StartBridge { role, content, peer_ip, peer_ip_b, port, code, stream_name } => {
            // Fonte sem código: reaproveita o salvo (receptores já pareados continuam valendo) ou cria um.
            let code = if code.trim().is_empty() && role == BridgeRole::Source {
                store::load_bridge()
                    .filter(|f| f.config.role == BridgeRole::Source)
                    .map(|f| f.config.code)
                    .filter(|c| !c.trim().is_empty())
                    .unwrap_or_else(|| Uuid::new_v4().simple().to_string())
            } else {
                code
            };
            let mut config = net_bridge::BridgeConfig::new(role, content, &peer_ip, port, &code, &stream_name);
            config.peer_ip_b = peer_ip_b.trim().to_string();
            // O stream assinado antes continua valendo (o destino reassina pelo nome).
            config.subscription = store::load_bridge().and_then(|f| f.config.subscription);
            if let Err(error) = config.validate_new_code() {
                report_command_error(state, error);
                return None;
            }
            let started = start_bridge(state, config.clone()).await;
            let save_error = if started {
                store::save_bridge(&store::BridgeFile { enabled: true, config }).err()
            } else {
                None
            };
            publish_bridge_status(state).await;
            if let Some(error) = save_error {
                report_command_error(state, format!("A ponte está ativa, mas a configuração não foi gravada: {error}"));
            }
        }
        ClientCommand::SetSubscription { name } => {
            let name = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
            if let Some(handle) = state.bridge.lock().ok().as_deref().and_then(Option::as_ref) {
                handle.set_subscription(name.clone());
            }
            if let Ok(mut current) = state.bridge_config.lock()
                && let Some(config) = current.as_mut() {
                    config.subscription = name.clone();
                }
            let save_error = store::load_bridge().and_then(|mut saved| {
                saved.config.subscription = name;
                store::save_bridge(&saved).err()
            });
            publish_bridge_status(state).await;
            if let Some(error) = save_error {
                report_command_error(state, format!("Não foi possível gravar a assinatura do Bridge: {error}"));
            }
        }
        ClientCommand::StopBridge => {
            let st = state.clone();
            let _ = tokio::task::spawn_blocking(move || stop_bridge_sync(&st)).await;
            let save_error = store::disable_bridge().err();
            publish_bridge_status(state).await;
            if let Some(error) = save_error {
                report_command_error(state, format!("Não foi possível gravar a parada do Bridge: {error}"));
            }
        }
        ClientCommand::PairSearch { enable } => {
            match &state.pairing {
                Some(p) if enable => p.search(),
                Some(p) => p.cancel(),
                None => report_command_error(state, "Pareamento indisponível: a porta de pareamento está ocupada.".to_string()),
            }
            publish_bridge_status(state).await;
        }
        ClientCommand::PairAnswer { request_id, accept } => {
            if let Some(p) = &state.pairing {
                let source = state.bridge_config.lock().ok().and_then(|c| c.clone()).filter(|c| c.role == BridgeRole::Source);
                let result = match (accept, source) {
                    (true, Some(c)) => p.accept(&request_id, &pairing::Payload { code: c.code, stream_name: c.stream_name, content: c.content }),
                    (true, None) => Err("Inicie o Bridge como Fonte antes de aceitar o receptor.".to_string()),
                    (false, _) => p.decline(&request_id),
                };
                if let Err(error) = result {
                    report_command_error(state, error);
                }
            }
            publish_bridge_status(state).await;
        }
        _ => unreachable!("comando de Bridge já selecionado"),
    }
    None
}

async fn apply_command(state: &AppState, cmd: ClientCommand) {
    let Some(cmd) = apply_bridge_command(state, cmd).await else { return };
    // Comandos que mudam dados do usuário (cenas, bancos, nomes) vão para o disco.
    let persist = matches!(
        cmd,
        ClientCommand::SetChannelLabel { .. }
            | ClientCommand::CreateBank { .. }
            | ClientCommand::RenameBank { .. }
            | ClientCommand::DeleteBank { .. }
            | ClientCommand::SetBankChannels { .. }
            | ClientCommand::MoveBank { .. }
            | ClientCommand::RecallScene { .. }
            | ClientCommand::SaveScene { .. }
            | ClientCommand::UpdateScene { .. }
            | ClientCommand::RenameScene { .. }
            | ClientCommand::UpdateSceneOptions { .. }
            | ClientCommand::ImportScenes { .. }
            | ClientCommand::DuplicateScene { .. }
            | ClientCommand::DeleteScene { .. }
            | ClientCommand::MoveScene { .. }
    );
    let save_eq = matches!(cmd,
        ClientCommand::SaveEqPreset { .. } | ClientCommand::UpdateEqPreset { .. }
            | ClientCommand::RenameEqPreset { .. } | ClientCommand::DeleteEqPreset { .. });
    let needs_operation = persist || save_eq || matches!(cmd,
        ClientCommand::SetAudioDevices { .. }
            | ClientCommand::SetMachineProfile { .. }
            | ClientCommand::SetLocalMonitorFollowSolo { .. }
            | ClientCommand::ToggleRecording
            | ClientCommand::ConnectConsole { .. }
    );
    let _operation = if needs_operation { Some(state.operations.lock().await) } else { None };
    let mut persistence_error = None;
    let save_machine = matches!(cmd, ClientCommand::SetAudioDevices { .. }
        | ClientCommand::SetMachineProfile { .. } | ClientCommand::SetLocalMonitorFollowSolo { .. });
    match cmd {
        ClientCommand::ResetIntegratedLoudness => {
            state.engine.write().await.reset_integrated();
            return;
        }
        ClientCommand::SetAudioDevices { input_device, output_device } => {
            let change_input = state.mixer.read().await.connection.input_device != input_device;
            let queued = state.runtime.lock().is_ok_and(|mut runtime| {
                if change_input {
                    runtime.input_channels.store(0, std::sync::atomic::Ordering::Release);
                }
                runtime.virtual_output = output_carries_program(&output_device);
                runtime.audio_handle.switch_devices(input_device.clone(), output_device.clone())
            });
            if queued {
                let mut m = state.mixer.write().await;
                if m.connection.input_device != input_device {
                    m.connection.input_channels = 0;
                    m.connection.input_error = audio_io::is_physical_input(&input_device)
                        .then(|| "Conectando à entrada selecionada…".to_string());
                }
                if m.connection.output_device != output_device {
                    m.connection.output_error = Some("Conectando à saída selecionada…".to_string());
                }
                m.connection.input_device = input_device;
                m.connection.output_device = output_device;
                refresh_audio_devices(&mut m.connection);
            } else {
                persistence_error = Some("O serviço de dispositivos de áudio está indisponível.".to_string());
            }
        }
        ClientCommand::SetMachineProfile { profile } => {
            state.mixer.write().await.connection.machine_profile = Some(profile);
        }
        ClientCommand::SetLocalMonitorFollowSolo { enabled } => {
            state.mixer.write().await.connection.local_monitor_follow_solo = enabled;
        }
        ClientCommand::RefreshDiagnostics => {
            let mut m = state.mixer.write().await;
            refresh_audio_devices(&mut m.connection);
        }
        ClientCommand::ToggleRecording => {
            if state.bridge_config.lock().is_ok_and(|config| {
                config.as_ref().is_some_and(|c| c.role == BridgeRole::Destination && c.content == BridgeContent::Cue)
            }) {
                report_command_error(state, "Master indisponível para gravação: o Bridge recebe apenas Cue/PFL.".to_string());
                return;
            }
            let current = state.recorder.lock().ok().and_then(|mut slot| slot.take());
            let (path, error) = if let Some(recording) = current {
                let result = tokio::task::spawn_blocking(move || recording.finish()).await;
                (None, result.unwrap_or_else(|e| Err(e.to_string())).err())
            } else {
                let result = tokio::task::spawn_blocking(recording::Recording::start).await;
                match result.unwrap_or_else(|e| Err(e.to_string())) {
                    Ok(recording) => {
                        let path = recording.path();
                        match state.recorder.lock() {
                            Ok(mut slot) => {
                                *slot = Some(recording);
                                (Some(path), None)
                            }
                            Err(_) => (None, Some("Gravador indisponível.".to_string())),
                        }
                    }
                    Err(error) => (None, Some(error)),
                }
            };
            let mut m = state.mixer.write().await;
            m.connection.recording = path.is_some();
            m.connection.recording_file = path;
            m.connection.recording_error = error;
        }
        ClientCommand::SetEngineLatency { low_latency } => {
            state.mixer.write().await.connection.engine_block_ms = if low_latency { 5 } else { 20 };
        }
        ClientCommand::ToggleTestTone => {
            let mut m = state.mixer.write().await;
            m.connection.test_tone = !m.connection.test_tone;
        }
        ClientCommand::ConnectConsole {
            console_ip,
            bridge_mode,
        } => {
            let uses_osc = match bridge_mode.as_str() {
                MODE_OSC => true,
                MODE_USB => false,
                other => {
                    warn!("Transporte ainda não suportado: {other}");
                    return;
                }
            };
            let console_ip = console_ip.trim().to_string();
            if let Some(pairing) = &state.pairing {
                pairing.reset();
            }
            // Trocar para USB/OSC desliga o Laive Bridge: os dois não dividem a memória compartilhada.
            if state.bridge.lock().is_ok_and(|b| b.is_some()) {
                let st = state.clone();
                let _ = tokio::task::spawn_blocking(move || stop_bridge_sync(&st)).await;
                persistence_error = store::disable_bridge().err()
                    .map(|error| format!("Não foi possível gravar a parada do Bridge: {error}"));
                publish_bridge_status(state).await;
            }
            {
                let mut m = state.mixer.write().await;
                m.connection.console_ip = console_ip.clone();
                m.connection.bridge_mode = bridge_mode;
                set_console_status(
                    &mut m.connection,
                    if uses_osc { ConsoleStatus::Checking } else { ConsoleStatus::NotUsed },
                );
            }
            if uses_osc {
                // Mostra "Conectando…" nos clientes enquanto o ping (até 450 ms) roda.
                broadcast_full_state(state).await;
                let status = probe_console(&console_ip).await;
                set_console_status(&mut state.mixer.write().await.connection, status);
            }
        }
        other => {
            let mut m = state.mixer.write().await;
            match other {
                ClientCommand::SetChannelFader { index, fader_db } => {
                    if let Some(ch) = m.channels.get_mut(index.saturating_sub(1)) {
                        ch.fader_db = fader_db.clamp(-60.0, 10.0);
                    }
                }
                ClientCommand::SetChannelTrim { index, trim_db } => {
                    if let Some(ch) = m.channels.get_mut(index.saturating_sub(1)) {
                        ch.trim_db = trim_db.clamp(-18.0, 18.0);
                    }
                }
                ClientCommand::SetChannelPan { index, pan } => {
                    if let Some(ch) = m.channels.get_mut(index.saturating_sub(1)) {
                        ch.pan = pan.clamp(-1.0, 1.0);
                    }
                }
                ClientCommand::SetChannelMute { index, mute } => {
                    if let Some(ch) = m.channels.get_mut(index.saturating_sub(1)) {
                        ch.mute = mute;
                    }
                }
                ClientCommand::SetChannelSolo { index, solo_pfl } => {
                    if let Some(ch) = m.channels.get_mut(index.saturating_sub(1)) {
                        ch.solo_pfl = solo_pfl;
                    }
                }
                ClientCommand::SetChannelEq { index, eq } => {
                    if let Some(ch) = m.channels.get_mut(index.saturating_sub(1)) {
                        ch.eq = eq;
                    }
                }
                ClientCommand::SetChannelComp { index, comp } => {
                    if let Some(ch) = m.channels.get_mut(index.saturating_sub(1)) {
                        ch.comp = comp;
                    }
                }
                ClientCommand::SetChannelGate {
                    index,
                    gate_enabled,
                } => {
                    if let Some(ch) = m.channels.get_mut(index.saturating_sub(1)) {
                        ch.gate_enabled = gate_enabled;
                    }
                }
                ClientCommand::SetChannelSends {
                    index,
                    reverb_send_db,
                    delay_send_db,
                } => {
                    if let Some(ch) = m.channels.get_mut(index.saturating_sub(1)) {
                        ch.reverb_send_db = reverb_send_db.clamp(-60.0, 6.0);
                        ch.delay_send_db = delay_send_db.clamp(-60.0, 6.0);
                    }
                }
                ClientCommand::SetChannelMeta { index, name, role } => {
                    if let Some(ch) = m.channels.get_mut(index.saturating_sub(1)) {
                        ch.name = name;
                        ch.role = role;
                    }
                }
                ClientCommand::SetChannelLabel { index, name, color } => {
                    let name: String = name.trim().chars().take(24).collect();
                    if let Some(ch) = m.channels.get_mut(index.saturating_sub(1)) {
                        if !name.is_empty() {
                            ch.name = name;
                        }
                        ch.color = color;
                    }
                }
                ClientCommand::CreateBank { name } => {
                    let name: String = name.trim().chars().take(24).collect();
                    if !name.is_empty() {
                        m.banks.push(laive_core::model::Bank {
                            id: Uuid::new_v4().to_string(),
                            name,
                            channels: Vec::new(),
                        });
                    }
                }
                ClientCommand::RenameBank { id, name } => {
                    let name: String = name.trim().chars().take(24).collect();
                    if let Some(b) = m.banks.iter_mut().find(|b| b.id == id)
                        && !name.is_empty() {
                            b.name = name;
                        }
                }
                ClientCommand::DeleteBank { id } => m.banks.retain(|b| b.id != id),
                ClientCommand::SetBankChannels { id, mut channels } => {
                    channels.retain(|c| (1..=MAX_CHANNELS).contains(c));
                    channels.sort_unstable();
                    channels.dedup();
                    if let Some(b) = m.banks.iter_mut().find(|b| b.id == id) {
                        b.channels = channels;
                    }
                }
                ClientCommand::MoveBank { id, delta } => {
                    if let Some(pos) = m.banks.iter().position(|b| b.id == id) {
                        let to = (pos as i32 + delta).clamp(0, m.banks.len() as i32 - 1) as usize;
                        let bank = m.banks.remove(pos);
                        m.banks.insert(to, bank);
                    }
                }
                ClientCommand::SetSubgroup { id, fader_db, mute } => {
                    if let Some(sg) = m.subgroups.iter_mut().find(|s| s.id == id) {
                        sg.fader_db = fader_db.clamp(-60.0, 10.0);
                        sg.mute = mute;
                    }
                }
                ClientCommand::CreateSubgroup { label } => {
                    let label = label.trim();
                    if !label.is_empty() {
                        m.subgroups.push(SubgroupState {
                            id: Uuid::new_v4().to_string(),
                            label: label.to_string(),
                            fader_db: 0.0,
                            mute: false,
                        });
                    }
                }
                ClientCommand::RenameSubgroup { id, label } => {
                    let label = label.trim();
                    if let Some(sg) = m.subgroups.iter_mut().find(|s| s.id == id)
                        && !label.is_empty() {
                            sg.label = label.to_string();
                        }
                }
                ClientCommand::DeleteSubgroup { id } => {
                    m.subgroups.retain(|s| s.id != id);
                    // Canais do grupo excluído ficam sem grupo (ganho neutro), nunca em id inexistente.
                    for ch in m.channels.iter_mut().filter(|c| c.subgroup == id) {
                        ch.subgroup = String::new();
                    }
                }
                ClientCommand::SetChannelSubgroup { index, subgroup } => {
                    let valid = subgroup.is_empty() || m.subgroups.iter().any(|s| s.id == subgroup);
                    if valid
                        && let Some(ch) = m.channels.get_mut(index.saturating_sub(1)) {
                            ch.subgroup = subgroup;
                        }
                }
                ClientCommand::SaveEqPreset { name, hpf_hz, low_db, mid_db, high_db } => {
                    let name = name.trim();
                    if !name.is_empty() {
                        m.eq_presets.push(laive_core::model::EqUserPreset {
                            id: Uuid::new_v4().to_string(),
                            name: name.chars().take(40).collect(),
                            hpf_hz: hpf_hz.clamp(0.0, 400.0),
                            low_db: low_db.clamp(-12.0, 12.0),
                            mid_db: mid_db.clamp(-12.0, 12.0),
                            high_db: high_db.clamp(-12.0, 12.0),
                        });

                    }
                }
                ClientCommand::UpdateEqPreset { id, hpf_hz, low_db, mid_db, high_db } => {
                    if let Some(p) = m.eq_presets.iter_mut().find(|p| p.id == id) {
                        p.hpf_hz = hpf_hz.clamp(0.0, 400.0);
                        p.low_db = low_db.clamp(-12.0, 12.0);
                        p.mid_db = mid_db.clamp(-12.0, 12.0);
                        p.high_db = high_db.clamp(-12.0, 12.0);

                    }
                }
                ClientCommand::RenameEqPreset { id, name } => {
                    let name = name.trim();
                    if let Some(p) = m.eq_presets.iter_mut().find(|p| p.id == id)
                        && !name.is_empty() {
                            p.name = name.chars().take(40).collect();

                        }
                }
                ClientCommand::DeleteEqPreset { id } => {
                    m.eq_presets.retain(|p| p.id != id);
                    // Canais mantêm os valores de EQ, só perdem a referência ao preset apagado.
                    for ch in m.channels.iter_mut().filter(|c| c.eq.user_preset == id) {
                        ch.eq.user_preset = String::new();
                    }

                }
                ClientCommand::FocusChannel { index } => {
                    if (1..=MAX_CHANNELS).contains(&index) {
                        m.spectrum_channel = index;
                    }
                }
                ClientCommand::SetFxBus {
                    bus,
                    fader_db,
                    mute,
                    solo_pfl,
                    decay_or_time_ms,
                    hpf_hz,
                } => {
                    let target = if bus == 1 {
                        &mut m.fx1_reverb
                    } else {
                        &mut m.fx2_delay
                    };
                    target.fader_db = fader_db.clamp(-60.0, 10.0);
                    target.mute = mute;
                    target.solo_pfl = solo_pfl;
                    target.decay_or_time_ms = decay_or_time_ms.clamp(50.0, 5000.0);
                    target.hpf_hz = hpf_hz.clamp(20.0, 1000.0);
                }
                ClientCommand::SetMaster {
                    fader_db,
                    mute,
                    limiter_enabled,
                    lip_sync_delay_ms,
                } => {
                    m.master.fader_db = fader_db.clamp(-60.0, 10.0);
                    m.master.mute = mute;
                    m.master.limiter_enabled = limiter_enabled;
                    m.master.lip_sync_delay_ms = lip_sync_delay_ms.clamp(0.0, 300.0);
                }
                ClientCommand::SetLipSyncDelay { ms } => {
                    m.master.lip_sync_delay_ms = ms.clamp(0.0, 300.0);
                }
                ClientCommand::SetAutomation { automation } => {
                    m.automation = automation;
                }
                ClientCommand::RecallScene { scene_id } => recall_scene(state, &mut m, &scene_id),
                ClientCommand::SaveScene { name, description } => {
                    let id = Uuid::new_v4().to_string();
                    let snapshot = Some(m.capture_snapshot());
                    let scene = ScenePreset {
                        id: id.clone(),
                        name: name.trim().to_string(),
                        description,
                        color: "coral".to_string(),
                        automation: m.automation.clone(),
                        channel_faders_db: m.channels.iter().map(|c| c.fader_db).collect(),
                        channel_mutes: m.channels.iter().map(|c| c.mute).collect(),
                        snapshot,
                        scope: Default::default(),
                        transition_ms: 0,
                    };
                    m.scenes.push(scene);
                    m.active_scene_id = id;
                }
                ClientCommand::UpdateScene { scene_id } => {
                    let faders: Vec<f32> = m.channels.iter().map(|c| c.fader_db).collect();
                    let mutes: Vec<bool> = m.channels.iter().map(|c| c.mute).collect();
                    let automation = m.automation.clone();
                    let snapshot = Some(m.capture_snapshot());
                    if let Some(s) = m.scenes.iter_mut().find(|s| s.id == scene_id) {
                        s.snapshot = snapshot;
                        s.channel_faders_db = faders;
                        s.channel_mutes = mutes;
                        s.automation = automation;
                    }
                }
                ClientCommand::RenameScene { scene_id, name, color, description } => {
                    let name: String = name.trim().chars().take(40).collect();
                    if let Some(s) = m.scenes.iter_mut().find(|s| s.id == scene_id) {
                        if !name.is_empty() {
                            s.name = name;
                        }
                        s.color = color;
                        if let Some(d) = description {
                            s.description = d.chars().take(200).collect();
                        }
                    }
                }
                ClientCommand::UpdateSceneOptions { scene_id, scope, transition_ms } => {
                    if let Some(s) = m.scenes.iter_mut().find(|s| s.id == scene_id) {
                        s.scope = scope;
                        s.transition_ms = transition_ms.min(10_000);
                    }
                }
                ClientCommand::ImportScenes { scenes } => {
                    for mut sc in scenes.into_iter().take(64) {
                        if m.scenes.len() >= 64 {
                            break;
                        }
                        sc.id = Uuid::new_v4().to_string();
                        sc.name = sc.name.trim().chars().take(40).collect();
                        if sc.name.is_empty() {
                            sc.name = "Cena importada".to_string();
                        }
                        sc.transition_ms = sc.transition_ms.min(10_000);
                        if sc.snapshot.as_ref().is_some_and(|s| s.channels.len() > MAX_CHANNELS) {
                            sc.snapshot = None;
                        }
                        m.scenes.push(sc);
                    }
                }
                ClientCommand::DuplicateScene { scene_id } => {
                    if let Some(pos) = m.scenes.iter().position(|s| s.id == scene_id) {
                        let mut copy = m.scenes[pos].clone();
                        copy.id = Uuid::new_v4().to_string();
                        copy.name = format!("{} (cópia)", copy.name);
                        m.scenes.insert(pos + 1, copy);
                    }
                }
                ClientCommand::DeleteScene { scene_id } => {
                    // Mantém ao menos uma cena para o motor sempre ter um estado válido.
                    if m.scenes.len() > 1 {
                        m.scenes.retain(|s| s.id != scene_id);
                        if m.active_scene_id == scene_id {
                            m.active_scene_id = m.scenes[0].id.clone();
                        }
                    }
                }
                ClientCommand::MoveScene { scene_id, delta } => {
                    if let Some(pos) = m.scenes.iter().position(|s| s.id == scene_id) {
                        let to = (pos as i32 + delta).clamp(0, m.scenes.len() as i32 - 1) as usize;
                        let scene = m.scenes.remove(pos);
                        m.scenes.insert(to, scene);
                    }
                }
                _ => {}
            }
        }
    }

    let snapshot = {
        let mut m = state.mixer.write().await;
        m.scene_dirty = m.compute_scene_dirty();
        m.clone()
    };
    if persist || save_eq || save_machine {
        let persisted = snapshot.clone();
        let save = tokio::task::spawn_blocking(move || {
            if persist {
                store::save_user_data(&persisted)
                    .map_err(|error| format!("Não foi possível gravar o mix: {error}"))?;
            }
            if save_eq {
                store::save_presets(&persisted.eq_presets)
                    .map_err(|error| format!("Não foi possível gravar os presets de EQ: {error}"))?;
            }
            if save_machine {
                let connection = persisted.connection;
                store::save_machine_settings(&store::MachineSettings {
                    machine_profile: connection.machine_profile,
                    local_monitor_follow_solo: connection.local_monitor_follow_solo,
                    input_device: Some(connection.input_device),
                    output_device: Some(connection.output_device),
                }).map_err(|error| format!("Não foi possível gravar as preferências: {error}"))?;
            }
            Ok::<(), String>(())
        }).await;
        if let Err(error) = save.unwrap_or_else(|error| Err(error.to_string())) {
            persistence_error = Some(error);
        }
    }
    if let Ok(json) = serde_json::to_string(&ServerEvent::FullState { state: snapshot }) {
        let _ = state.tx.send(json);
    }
    if let Some(error) = persistence_error {
        report_command_error(state, error);
    }
}

fn report_command_error(state: &AppState, message: String) {
    warn!("{message}");
    if let Ok(json) = serde_json::to_string(&ServerEvent::Error { message }) {
        let _ = state.tx.send(json);
    }
}

fn refresh_audio_devices(connection: &mut ConnectionInfo) {
    connection.available_inputs = audio_io::list_input_devices();
    connection.available_outputs = audio_io::list_output_devices();
    connection.obs_diagnostics = obs_check::detect(&connection.available_outputs);
    for (devices, selected) in [
        (&mut connection.available_inputs, &connection.input_device),
        (&mut connection.available_outputs, &connection.output_device),
    ] {
        if !devices.contains(selected) {
            devices.push(selected.clone());
        }
    }
}

fn output_carries_program(name: &str) -> bool {
    name == audio_io::DEFAULT_OUTPUT_NAME || obs_check::find_virtual_cable(&[name.to_string()]).is_some()
}

async fn broadcast_full_state(state: &AppState) {
    let snapshot = state.mixer.read().await.clone();
    if let Ok(json) = serde_json::to_string(&ServerEvent::FullState { state: snapshot }) {
        let _ = state.tx.send(json);
    }
}

async fn probe_console(ip: &str) -> ConsoleStatus {
    match X32OscAdapter::connect(ip).await {
        Ok(adapter) if adapter.ping_info().await.unwrap_or(false) => ConsoleStatus::Ok,
        Ok(_) => ConsoleStatus::Unreachable,
        Err(AdapterError::InvalidAddress(_)) => ConsoleStatus::InvalidIp,
        Err(_) => ConsoleStatus::Unreachable,
    }
}

fn set_console_status(c: &mut ConnectionInfo, status: ConsoleStatus) {
    c.console_status = status;
    c.console_connected = status == ConsoleStatus::Ok;
    c.network_quality = if c.console_connected {
        "Conexão boa (X32 OSC)".to_string()
    } else {
        "Áudio Local Ativo".to_string()
    };
}

/// Reconfere a mesa a cada 5 s, mas só depois que o usuário já pediu conexão em modo OSC.
fn spawn_console_heartbeat(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        loop {
            tick.tick().await;
            let (ip, status) = {
                let m = state.mixer.read().await;
                let c = &m.connection;
                if c.bridge_mode != MODE_OSC {
                    continue;
                }
                (c.console_ip.clone(), c.console_status)
            };
            if !matches!(status, ConsoleStatus::Ok | ConsoleStatus::Unreachable) {
                continue;
            }
            let next = probe_console(&ip).await;
            {
                let mut m = state.mixer.write().await;
                // O usuário pode ter reconfigurado durante o ping: descarta o resultado antigo.
                if next == status || m.connection.console_ip != ip || m.connection.console_status != status {
                    continue;
                }
                set_console_status(&mut m.connection, next);
            }
            broadcast_full_state(&state).await;
        }
    });
}

fn recall_scene(state: &AppState, m: &mut MixerState, scene_id: &str) {
    if let Some(scene) = m.scenes.iter().find(|s| s.id == scene_id).cloned() {
        if m.active_scene_id != scene.id {
            m.previous_scene_id = m.active_scene_id.clone();
        }
        m.active_scene_id = scene.id.clone();
        m.automation = scene.automation.clone();
        let fade_id = state.scene_gen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        match &scene.snapshot {
            Some(snap) => {
                let before = m.fader_levels();
                let was_muted: Vec<bool> = m.channels.iter().map(|c| c.mute).collect();
                m.apply_snapshot(snap, &scene.scope);
                if scene.transition_ms > 0 && scene.scope.faders {
                    let target = m.fader_levels();
                    let late_mutes: Vec<usize> = m
                        .channels
                        .iter()
                        .enumerate()
                        .filter(|(i, c)| c.mute && !was_muted[*i])
                        .map(|(i, _)| i)
                        .collect();
                    // Faders voltam ao ponto de partida e descem/sobem no fade;
                    // canais que serão mutados só mutam no fim.
                    m.set_fader_levels(&before);
                    for &i in &late_mutes {
                        m.channels[i].mute = false;
                    }
                    spawn_scene_fade(state.clone(), fade_id, before, target, scene.transition_ms, late_mutes);
                }
            }
            None => {
                m.apply_legacy_scene(&scene);
            }
        }
    }
}

/// Fade dos faders entre cenas: passos de 40 ms, cancelado por uma troca mais nova.
fn spawn_scene_fade(
    state: AppState,
    fade_id: u64,
    from: laive_core::model::FaderLevels,
    to: laive_core::model::FaderLevels,
    ms: u32,
    late_mutes: Vec<usize>,
) {
    tokio::spawn(async move {
        // Tempo real (não contagem de passos): o fade dura `ms` mesmo se algum passo atrasar.
        let start = std::time::Instant::now();
        loop {
            tokio::time::sleep(Duration::from_millis(40)).await;
            if state.scene_gen.load(std::sync::atomic::Ordering::SeqCst) != fade_id {
                return;
            }
            let t = (start.elapsed().as_secs_f32() * 1000.0 / ms as f32).min(1.0);
            let last = t >= 1.0;
            let lerp = |a: f32, b: f32| a + (b - a) * t;
            let snapshot = {
                let mut m = state.mixer.write().await;
                let levels = laive_core::model::FaderLevels {
                    channels: from.channels.iter().zip(&to.channels).map(|(a, b)| lerp(*a, *b)).collect(),
                    subgroups: to
                        .subgroups
                        .iter()
                        .map(|(id, b)| {
                            let a = from.subgroups.iter().find(|(i, _)| i == id).map_or(*b, |(_, v)| *v);
                            (id.clone(), lerp(a, *b))
                        })
                        .collect(),
                    fx: [lerp(from.fx[0], to.fx[0]), lerp(from.fx[1], to.fx[1])],
                    master: lerp(from.master, to.master),
                };
                m.set_fader_levels(&levels);
                if last {
                    for &i in &late_mutes {
                        m.channels[i].mute = true;
                    }
                }
                m.scene_dirty = !last || m.compute_scene_dirty();
                m.clone()
            };
            if let Ok(json) = serde_json::to_string(&ServerEvent::FullState { state: snapshot }) {
                let _ = state.tx.send(json);
            }
            if last {
                return;
            }
        }
    });
}

/// Liga o Laive Bridge. `false` = não ligou (o motivo fica em `bridge_error`).
async fn start_bridge(state: &AppState, config: net_bridge::BridgeConfig) -> bool {
    let cue_only = config.role == BridgeRole::Destination && config.content == BridgeContent::Cue;
    let st = state.clone();
    let result = tokio::task::spawn_blocking(move || start_bridge_sync(&st, &config))
        .await
        .unwrap_or_else(|e| Err(format!("Falha interna ao ligar o Laive Bridge: {e}")));
    match result {
        Ok(()) => {
            if cue_only {
                let recording = state.recorder.lock().ok().and_then(|mut slot| slot.take());
                if let Some(recording) = recording {
                    let result = tokio::task::spawn_blocking(move || recording.finish()).await;
                    let mut mixer = state.mixer.write().await;
                    mixer.connection.recording = false;
                    mixer.connection.recording_file = None;
                    mixer.connection.recording_error = Some(match result {
                        Ok(Ok(())) => "Gravação encerrada: o Bridge recebe apenas Cue/PFL.".to_string(),
                        Ok(Err(error)) => error,
                        Err(error) => format!("Falha ao finalizar a gravação: {error}"),
                    });
                }
            }
            true
        }
        Err(message) => {
            warn!("Laive Bridge não iniciou: {message}");
            if let Ok(mut e) = state.bridge_error.lock() {
                *e = message.clone();
            }
            report_command_error(state, message);
            false
        }
    }
}

fn start_bridge_sync(state: &AppState, config: &net_bridge::BridgeConfig) -> Result<(), String> {
    config.validate()?;
    let previous = state.bridge_config.lock().map_err(|_| "Estado do bridge indisponível.")?.clone();
    let same_bound_port = previous.as_ref().is_some_and(|old|
        old.role == BridgeRole::Destination && old.port == config.port);
    if config.role == BridgeRole::Destination && !same_bound_port {
        net_bridge::verify_destination_port(config.port)?;
    }
    stop_bridge_sync(state);
    if let Err(error) = install_bridge(state, config) {
        if let Some(previous) = previous
            && let Err(restore_error) = install_bridge(state, &previous) {
                return Err(format!("{error} A ponte anterior também não voltou: {restore_error}"));
            }
        return Err(error);
    }
    Ok(())
}

fn bridge_audio_tap(
    hub: web_monitor::WebMonitorHub,
    recorder: Arc<Mutex<Option<recording::Recording>>>,
    content: BridgeContent,
) -> net_bridge::DestinationTap {
    let sequence = std::sync::atomic::AtomicU16::new(0);
    Arc::new(move |pcm| {
        if hub.has_listeners() {
            let seq = sequence.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            hub.publish_bridge(SAMPLE_RATE_HZ, seq, content, pcm);
        }
        if content == BridgeContent::Master {
            send_recording(&recorder, || pcm.to_vec());
        }
    })
}

fn install_bridge(state: &AppState, config: &net_bridge::BridgeConfig) -> Result<(), String> {
    let mut rt = state.runtime.lock().map_err(|_| "Estado de áudio indisponível.".to_string())?;
    let handle = match config.role {
        BridgeRole::Source => {
            let (handle, tx) = net_bridge::start_source(config, SAMPLE_RATE_HZ)?;
            rt.bridge_tx = Some(tx);
            rt.bridge_content = config.content;
            handle
        }
        BridgeRole::Destination if config.content == BridgeContent::Cue => {
            let tap = bridge_audio_tap(state.monitor_hub.clone(), state.recorder.clone(), BridgeContent::Cue);
            net_bridge::start_destination_cue(config, rt.output_queue.clone(), tap)?
        }
        BridgeRole::Destination if config.content == BridgeContent::Inputs => {
            net_bridge::start_destination_inputs(config, rt.remote_queue.clone())?
        }
        BridgeRole::Destination => {
            let writer = rt.shm_writer.take().ok_or_else(||
                "A saída virtual não está disponível neste host.".to_string())?;
            let tap = bridge_audio_tap(state.monitor_hub.clone(), state.recorder.clone(), BridgeContent::Master);
            match net_bridge::start_destination(config, writer, tap) {
                Ok(handle) => handle,
                Err((message, writer)) => {
                    rt.shm_writer = writer;
                    return Err(message);
                }
            }
        }
    };
    use std::sync::atomic::Ordering::Release;
    state.dest_mode.store(config.role == BridgeRole::Destination && config.content != BridgeContent::Inputs, Release);
    state.remote_inputs.store(config.role == BridgeRole::Destination && config.content == BridgeContent::Inputs, Release);
    drop(rt);
    *state.bridge_config.lock().map_err(|_| "Estado do bridge indisponível.")? = Some(config.clone());
    *state.bridge.lock().map_err(|_| "Estado do bridge indisponível.")? = Some(handle);
    info!("Laive Bridge ligado como {:?}.", config.role);
    Ok(())
}

fn stop_bridge_sync(state: &AppState) {
    let handle = state.bridge.lock().ok().and_then(|mut slot| slot.take());
    // Espera a thread sair antes de reativar o DSP local e limpar suas filas.
    let writer = handle.and_then(net_bridge::BridgeHandle::stop);
    if let Ok(mut rt) = state.runtime.lock() {
        rt.bridge_tx = None;
        rt.bridge_content = BridgeContent::Master;
        if let Some(writer) = writer {
            rt.shm_writer = Some(writer);
        }
        if let Ok(mut q) = rt.remote_queue.lock() {
            q.clear();
        }
        if state.dest_mode.load(std::sync::atomic::Ordering::Acquire)
            && let Ok(mut q) = rt.output_queue.lock() {
                q.clear();
            }
    }
    state.dest_mode.store(false, std::sync::atomic::Ordering::Release);
    state.remote_inputs.store(false, std::sync::atomic::Ordering::Release);
    if let Ok(mut config) = state.bridge_config.lock() {
        *config = None;
    }
    if let Ok(mut e) = state.bridge_error.lock() {
        e.clear();
    }
}

fn send_recording(recorder: &Mutex<Option<recording::Recording>>, pcm: impl FnOnce() -> Vec<f32>) {
    if let Ok(slot) = recorder.lock()
        && let Some(recording) = slot.as_ref() {
            recording.push(pcm());
        }
}

/// Religa a ponte sozinha se ela estava ligada quando o servidor foi fechado.
async fn resume_bridge(state: &AppState) {
    if let Some(saved) = store::load_bridge().filter(|f| f.enabled) {
        start_bridge(state, saved.config).await;
        publish_bridge_status(state).await;
    }
}

fn bridge_snapshot(state: &AppState) -> BridgeStatus {
    let mut status = bridge_core_snapshot(state);
    if let Some(p) = &state.pairing {
        status.pairing = p.searching();
        status.pair_pin = p.pin();
        if status.role == Some(BridgeRole::Source) && status.state != BridgeState::Error {
            status.pair_request = p.incoming();
        }
    }
    status
}

/// Destino recém-pareado: liga a ponte com o código recebido e já assina o stream da fonte.
async fn apply_pairing(state: &AppState) {
    let Some(pairing) = &state.pairing else { return };
    let Some((_operation, payload)) = pairing.take_granted_for_operation(&state.operations).await else { return };
    let mut config = net_bridge::BridgeConfig::new(
        BridgeRole::Destination,
        payload.content,
        "",
        net_bridge::DEFAULT_PORT,
        &payload.code,
        "",
    );
    config.subscription = Some(payload.stream_name).filter(|n| !n.trim().is_empty());
    if let Err(error) = config.validate_new_code() {
        report_command_error(state, error);
        return;
    }
    if start_bridge(state, config.clone()).await
        && let Err(error) = store::save_bridge(&store::BridgeFile { enabled: true, config })
    {
        report_command_error(state, format!("Pareado, mas a configuração não foi gravada: {error}"));
    }
    publish_bridge_status(state).await;
}

fn bridge_core_snapshot(state: &AppState) -> BridgeStatus {
    let guard = state.bridge.lock().unwrap_or_else(|e| e.into_inner());
    let error = state.bridge_error.lock().map(|e| e.clone()).unwrap_or_default();
    match guard.as_ref() {
        Some(h) if h.is_finished() => BridgeStatus {
            role: Some(h.role),
            state: BridgeState::Error,
            error: "A ponte parou inesperadamente.".to_string(),
            ..Default::default()
        },
        Some(h) => {
            let mut snapshot = h.snapshot();
            if !error.is_empty() {
                snapshot.error = error;
            }
            snapshot
        },
        None => {
            if error.is_empty() {
                BridgeStatus::default()
            } else {
                BridgeStatus { state: BridgeState::Error, error, ..Default::default() }
            }
        }
    }
}

fn bridge_quality_text(b: &BridgeStatus) -> Option<String> {
    let text = match (b.role?, b.state) {
        (_, BridgeState::Off | BridgeState::Error) => return None,
        (BridgeRole::Source, BridgeState::Waiting) => format!("Bridge: aguardando destino {}", b.peer),
        (BridgeRole::Source, BridgeState::Streaming) => {
            format!("Bridge → {} · perda {:.1}%", b.peer, b.loss_percent)
        }
        (BridgeRole::Destination, BridgeState::Waiting) => "Bridge: aguardando fonte".to_string(),
        (BridgeRole::Destination, BridgeState::Streaming) => {
            format!("Bridge ← {} · {:.0} ms", b.peer, b.latency_ms)
        }
    };
    Some(text)
}

/// Copia o estado da ponte para o mix e avisa os clientes se algo mudou.
async fn publish_bridge_status(state: &AppState) -> bool {
    let snapshot = bridge_snapshot(state);
    let changed = {
        let mut m = state.mixer.write().await;
        if m.connection.bridge == snapshot {
            false
        } else {
            if snapshot.role.is_some() {
                m.connection.bridge_mode = MODE_BRIDGE.to_string();
            } else if m.connection.bridge_mode == MODE_BRIDGE {
                m.connection.bridge_mode = MODE_USB.to_string();
            }
            match bridge_quality_text(&snapshot) {
                Some(text) => m.connection.network_quality = text,
                None => {
                    let status = m.connection.console_status;
                    set_console_status(&mut m.connection, status);
                }
            }
            m.connection.bridge = snapshot;
            true
        }
    };
    if changed {
        broadcast_full_state(state).await;
    }
    changed
}

fn spawn_bridge_watcher(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tick.tick().await;
            apply_pairing(&state).await;
            publish_bridge_status(&state).await;
            use std::sync::atomic::Ordering::Acquire;
            let remote = state.remote_inputs.load(Acquire);
            let (channels, output_ready) = state.runtime.lock().map_or((0, false), |rt| {
                let count = if remote { MAX_CHANNELS } else { rt.input_channels.load(Acquire) };
                (count as u32, rt.audio_handle.output_active.load(Acquire))
            });
            let recording_error = state.recorder.lock().ok()
                .and_then(|slot| slot.as_ref().and_then(recording::Recording::error));
            let _operation = if recording_error.is_some() { Some(state.operations.lock().await) } else { None };
            let failed_recording = _operation.as_ref().and_then(|_| {
                state.recorder.lock().ok().and_then(|mut slot| {
                    let error = slot.as_ref()?.error()?;
                    slot.take().map(|recording| (recording, error))
                })
            });
            let changed = {
                let mut m = state.mixer.write().await;
                let connection = &mut m.connection;
                let input_error = (channels == 0 && audio_io::is_physical_input(&connection.input_device))
                    .then(|| "Entrada indisponível. Aguardando reconexão.".to_string());
                let output_error = (!output_ready)
                    .then(|| "Saída local indisponível. Aguardando reconexão.".to_string());
                let changed = connection.input_channels != channels || connection.input_error != input_error
                    || connection.output_error != output_error || failed_recording.is_some();
                connection.input_channels = channels;
                connection.input_error = input_error;
                connection.output_error = output_error;
                if let Some((recording, error)) = failed_recording {
                    connection.recording = false;
                    connection.recording_file = None;
                    connection.recording_error = Some(error);
                    tokio::task::spawn_blocking(move || {
                        if let Err(error) = recording.finish() { warn!("{error}"); }
                    });
                }
                if changed {
                    refresh_audio_devices(connection);
                }
                changed
            };
            if changed {
                broadcast_full_state(&state).await;
            }
        }
    });
}

fn spawn_audio_loop(state: AppState, sample_rate: u32) {
    tokio::spawn(async move {
        // Temporizador de 1 ms no Windows (o padrão, ~15 ms, não sustenta blocos de 5 ms).
        #[cfg(windows)]
        // SAFETY: chamada simples da API winmm, sem ponteiros; vale até o fim do processo.
        unsafe {
            windows_sys::Win32::Media::timeBeginPeriod(1);
        }
        let mut block_ms = 20u32; // 20 ms (~960 samples @ 48 kHz) ou 5 ms no modo de baixa latência
        let mut frames = (sample_rate / 50) as usize;
        let mut meter_every = 2u32; // medidores a cada ~40 ms
        let mut interval = tokio::time::interval(Duration::from_millis(20));
        let mut phase = 0.0_f32;
        let mut capture = audio_io::CaptureReader::new();
        let mut capture_device = String::new();
        let mut ui_tick = 0u32;
        let mut monitor_seq = 0u16;
        let max_frames = (sample_rate / 50) as usize;
        let mut inputs = (0..MAX_CHANNELS).map(|_| Vec::with_capacity(max_frames)).collect::<Vec<_>>();
        let mut result = laive_dsp::DspMixResult::with_capacity(max_frames);
        let mut monitor = Monitor::new();
        let started = std::time::Instant::now();

        loop {
            interval.tick().await;

            // Destino do Laive Bridge: o áudio vem da rede direto para o driver; aqui só os medidores.
            if state.dest_mode.load(std::sync::atomic::Ordering::Acquire) {
                ui_tick += 1;
                if ui_tick.is_multiple_of(meter_every) {
                    let [l, r] = state
                        .bridge
                        .lock()
                        .ok()
                        .and_then(|slot| slot.as_ref().map(|h| h.take_peaks()))
                        .unwrap_or_default();
                    let frame = MeterFrame::master_only(gain_to_db(l), gain_to_db(r));
                    if let Ok(json) = serde_json::to_string(&ServerEvent::Meters { frame }) {
                        let _ = state.tx.send(json);
                    }
                }
                continue;
            }
            let (want_ms, simulated_input) = {
                let mixer = state.mixer.read().await;
                let connection = &mixer.connection;
                if capture_device != connection.input_device {
                    capture_device.clone_from(&connection.input_device);
                    capture = audio_io::CaptureReader::new();
                }
                (
                    if connection.engine_block_ms <= 5 { 5 } else { 20 },
                    connection.input_device == audio_io::SIM_INPUT_NAME,
                )
            };
            if want_ms != block_ms {
                block_ms = want_ms;
                frames = (u64::from(sample_rate) * u64::from(block_ms) / 1000) as usize;
                meter_every = (40 / block_ms).max(1);
                interval = tokio::time::interval(Duration::from_millis(u64::from(block_ms)));
                info!("Bloco do motor: {block_ms} ms");
            }
            phase += 0.12 * block_ms as f32 / 20.0;
            for input in &mut inputs {
                input.resize(frames, 0.0);
                input.fill(0.0);
            }

            let remote = state.remote_inputs.load(std::sync::atomic::Ordering::Acquire);
            let (queue, channels) = match state.runtime.lock() {
                Ok(rt) if remote => (rt.remote_queue.clone(), MAX_CHANNELS),
                Ok(rt) => (rt.input_queue.clone(), rt.input_channels.load(std::sync::atomic::Ordering::Acquire)),
                Err(_) => continue,
            };
            if remote {
                if let Ok(mut q) = queue.lock() {
                    for f in 0..frames.min(q.len() / channels) {
                        for channel in &mut inputs {
                            channel[f] = q.pop_front().unwrap_or_default();
                        }
                    }
                }
            } else {
                capture.read(&queue, channels, frames, &mut inputs);
            }
            if !remote && simulated_input {
                for (ch_idx, buf) in inputs.iter_mut().enumerate() {
                    let activity =
                        ((phase * (0.35 + (ch_idx as f32 * 0.07))).sin() * 0.5 + 0.5).powf(2.0);
                    let amp = match ch_idx {
                        0..=11 => 0.05 * activity,
                        16..=23 => 0.07 * activity,
                        28 => 0.11 * ((phase * 0.25).cos().abs()),
                        _ => 0.02 * activity,
                    };
                    let freq = 110.0 + (ch_idx as f32) * 35.0;
                    for (f, sample) in buf.iter_mut().enumerate() {
                        let t = (f as f32) / (sample_rate as f32);
                        *sample = (2.0 * std::f32::consts::PI * freq * t + phase).sin() * amp;
                    }
                }
            }

            let (follow_solo, alerts) = {
                let mut engine = state.engine.write().await;
                let mixer = state.mixer.read().await;
                engine.process_block_into(&inputs, &mixer, &mut result);
                let alerts = monitor.update(started.elapsed().as_secs_f64(), &result.meters, &mixer);
                (mixer.connection.local_monitor_follow_solo, alerts)
            };

            // Retorno de áudio em tempo real para o navegador (`/ws/monitor`)
            let solo_active = result.meters.pfl_active;
            state.monitor_hub.publish(
                sample_rate,
                monitor_seq,
                solo_active,
                (&result.master_l, &result.master_r),
                (&result.cue_l, &result.cue_r),
            );
            monitor_seq = monitor_seq.wrapping_add(1);

            // Entrega real para: (1) Saída WASAPI / fone local (com auto Solo/PFL), (2) Memória Compartilhada ASIO, (3) Gravador WAV
            if let Ok(mut rt) = state.runtime.lock() {
                if state.dest_mode.load(std::sync::atomic::Ordering::Acquire)
                    || state.remote_inputs.load(std::sync::atomic::Ordering::Acquire) != remote {
                    continue;
                }
                if let Some(shm) = rt.shm_writer.as_mut() {
                    shm.push_stereo(&result.master_l, &result.master_r);
                }

                // Laive Bridge (fonte): nunca bloqueia o áudio local; se a rede travar, o bloco é descartado.
                if let Some(tx) = rt.bridge_tx.as_ref() {
                    let pcm: Vec<f32> = match rt.bridge_content {
                        BridgeContent::Inputs => (0..frames).flat_map(|f| inputs.iter().map(move |ch| ch[f])).collect(),
                        BridgeContent::Cue => result.cue_l.iter().zip(&result.cue_r).flat_map(|(l, r)| [*l, *r]).collect(),
                        BridgeContent::Master => {
                            result.master_l.iter().zip(&result.master_r).flat_map(|(l, r)| [*l, *r]).collect()
                        }
                    };
                    let _ = tx.try_send(pcm);
                }

                let (mon_l, mon_r) = if !rt.virtual_output && follow_solo && solo_active {
                    (&result.cue_l, &result.cue_r)
                } else {
                    (&result.master_l, &result.master_r)
                };

                if rt.audio_handle.output_active.load(std::sync::atomic::Ordering::Acquire)
                    && let Ok(mut out_q) = rt.output_queue.lock() {
                    // Retém frames inteiros para preservar alinhamento L/R sob atraso do consumidor.
                    let excess = out_q.len().saturating_add(frames * 2).saturating_sub(frames * 8);
                    let discard = excess.min(out_q.len());
                    out_q.drain(..discard);
                    for f in 0..frames {
                        out_q.push_back(mon_l[f]);
                        out_q.push_back(mon_r[f]);
                    }
                }

            }

            send_recording(&state.recorder, || {
                result.master_l.iter().zip(&result.master_r).flat_map(|(l, r)| [*l, *r]).collect()
            });

            if let Some(alerts) = alerts {
                if let Ok(mut slot) = state.alerts.lock() {
                    slot.clone_from(&alerts);
                }
                if let Ok(json) = serde_json::to_string(&ServerEvent::Alerts { alerts }) {
                    let _ = state.tx.send(json);
                }
            }

            ui_tick += 1;
            if ui_tick.is_multiple_of(meter_every) {
                if let Ok(mut slot) = state.last_meters.lock() {
                    *slot = Some(result.meters.clone());
                }
                if let Ok(json) = serde_json::to_string(&ServerEvent::Meters { frame: result.meters.clone() }) {
                    let _ = state.tx.send(json);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn probe_rejects_invalid_ip() {
        assert_eq!(probe_console("não-é-ip").await, ConsoleStatus::InvalidIp);
    }

    #[test]
    fn status_ok_marks_connected() {
        let mut c = MixerState::default_church_setup().connection;
        set_console_status(&mut c, ConsoleStatus::Ok);
        assert!(c.console_connected);
        set_console_status(&mut c, ConsoleStatus::Unreachable);
        assert!(!c.console_connected);
    }
}
