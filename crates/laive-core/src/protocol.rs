use serde::{Deserialize, Serialize};

use crate::model::{
    Alert, AutomationConfig, BridgeContent, BridgeRole, ChannelColor, ChannelEq, ChannelRole, CompIntensity, MachineProfile, MeterFrame, MixerState, ScenePreset, SceneScope, SubgroupId,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientCommand {
    SetChannelFader {
        index: usize,
        fader_db: f32,
    },
    SetChannelTrim {
        index: usize,
        trim_db: f32,
    },
    SetChannelPan {
        index: usize,
        pan: f32,
    },
    SetChannelMute {
        index: usize,
        mute: bool,
    },
    SetChannelSolo {
        index: usize,
        solo_pfl: bool,
    },
    SetChannelEq {
        index: usize,
        eq: ChannelEq,
    },
    SetChannelComp {
        index: usize,
        comp: CompIntensity,
    },
    SetChannelGate {
        index: usize,
        gate_enabled: bool,
    },
    SetChannelSends {
        index: usize,
        reverb_send_db: f32,
        delay_send_db: f32,
    },
    SetChannelMeta {
        index: usize,
        name: String,
        role: ChannelRole,
    },
    /// Salva o EQ enviado como novo preset do usuário.
    SaveEqPreset {
        name: String,
        hpf_hz: f32,
        low_db: f32,
        mid_db: f32,
        high_db: f32,
    },
    /// Sobrescreve os valores de um preset existente.
    UpdateEqPreset {
        id: String,
        hpf_hz: f32,
        low_db: f32,
        mid_db: f32,
        high_db: f32,
    },
    RenameEqPreset {
        id: String,
        name: String,
    },
    DeleteEqPreset {
        id: String,
    },
    /// Nome e cor de um canal (mantém a função).
    SetChannelLabel {
        index: usize,
        name: String,
        color: ChannelColor,
    },
    CreateBank {
        name: String,
    },
    RenameBank {
        id: String,
        name: String,
    },
    DeleteBank {
        id: String,
    },
    SetBankChannels {
        id: String,
        channels: Vec<usize>,
    },
    MoveBank {
        id: String,
        delta: i32,
    },
    CreateSubgroup {
        label: String,
    },
    RenameSubgroup {
        id: SubgroupId,
        label: String,
    },
    DeleteSubgroup {
        id: SubgroupId,
    },
    SetChannelSubgroup {
        index: usize,
        subgroup: SubgroupId,
    },
    FocusChannel {
        index: usize,
    },
    SetSubgroup {
        id: SubgroupId,
        fader_db: f32,
        mute: bool,
    },
    SetFxBus {
        bus: u8,
        fader_db: f32,
        mute: bool,
        solo_pfl: bool,
        decay_or_time_ms: f32,
        hpf_hz: f32,
    },
    SetMaster {
        fader_db: f32,
        mute: bool,
        limiter_enabled: bool,
        lip_sync_delay_ms: f32,
    },
    SetLipSyncDelay {
        ms: f32,
    },
    SetAutomation {
        automation: AutomationConfig,
    },
    RecallScene {
        scene_id: String,
    },
    SaveScene {
        name: String,
        description: String,
    },
    UpdateScene {
        scene_id: String,
    },
    RenameScene {
        scene_id: String,
        name: String,
        color: String,
        #[serde(default)]
        description: Option<String>,
    },
    UpdateSceneOptions {
        scene_id: String,
        scope: SceneScope,
        transition_ms: u32,
    },
    ImportScenes {
        scenes: Vec<ScenePreset>,
    },
    DuplicateScene {
        scene_id: String,
    },
    DeleteScene {
        scene_id: String,
    },
    MoveScene {
        scene_id: String,
        delta: i32,
    },
    ResetIntegratedLoudness,
    ToggleRecording,
    ToggleTestTone,
    SetAudioDevices {
        input_device: String,
        output_device: String,
    },
    ConnectConsole {
        console_ip: String,
        bridge_mode: String,
    },
    /// Liga o Laive Bridge. `peer_ip` só vale para a fonte; `code` é o código de pareamento.
    StartBridge {
        role: BridgeRole,
        #[serde(default)]
        content: BridgeContent,
        /// Opcional na fonte: destino fixo para redes onde o anúncio por broadcast não chega.
        #[serde(default)]
        peer_ip: String,
        /// Segundo IP do destino, em outra rede (redundância): a fonte envia cada pacote pelos dois.
        #[serde(default)]
        peer_ip_b: String,
        port: u16,
        code: String,
        /// Nome do stream publicado pela fonte.
        #[serde(default)]
        stream_name: String,
    },
    StopBridge,
    /// Destino: `true` começa a pedir o código às fontes da rede; `false` cancela.
    PairSearch {
        enable: bool,
    },
    /// Fonte: aceita ou recusa o receptor que pediu pareamento.
    PairAnswer {
        request_id: String,
        accept: bool,
    },
    /// Bloco do motor: `true` = 5 ms (baixa latência, mais CPU), `false` = 20 ms.
    SetEngineLatency {
        low_latency: bool,
    },
    /// Destino: assina o stream com este nome (ou `None` para cancelar).
    SetSubscription {
        name: Option<String>,
    },
    /// Define o perfil operacional desta máquina (`mixer` ou `receiver`).
    SetMachineProfile {
        profile: MachineProfile,
    },
    /// Define se a saída local (fone) acompanha automaticamente o barramento Solo/PFL.
    SetLocalMonitorFollowSolo {
        enabled: bool,
    },
    /// Reavalia diagnóstico de driver ASIO/CoreAudio, OBS e cabos virtuais.
    RefreshDiagnostics,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerEvent {
    FullState { state: MixerState },
    /// Lista completa de alertas ativos; vem a cada mudança e ao conectar.
    Alerts { alerts: Vec<Alert> },
    Meters { frame: MeterFrame },
    Error { message: String },
}
