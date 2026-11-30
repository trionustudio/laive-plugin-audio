use serde::{Deserialize, Serialize};

pub const MAX_CHANNELS: usize = 32;
pub const SAMPLE_RATE_HZ: u32 = 48_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelRole {
    Voice,
    Preacher,
    Instrument,
    Ambience,
    Playback,
}

/// Id livre do subgrupo (criado pelo usuário). Vazio = canal sem grupo.
pub type SubgroupId = String;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelColor {
    Yellow,
    Cyan,
    Red,
    Purple,
    Green,
    Blue,
    Orange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EqPreset {
    Flat,
    MaleVoice,
    FemaleVoice,
    Preaching,
    AcousticGuitar,
    Keyboard,
    Drums,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompIntensity {
    Off,
    Soft,
    Medium,
    Strong,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelEq {
    pub enabled: bool,
    pub preset: EqPreset,
    pub hpf_hz: f32,
    pub low_db: f32,
    pub mid_db: f32,
    pub high_db: f32,
    /// Id do preset do usuário aplicado ao canal; vazio = nenhum.
    #[serde(default)]
    pub user_preset: String,
}

/// Banco de canais exibido no console; o usuário escolhe quais canais entram em cada um.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bank {
    pub id: String,
    pub name: String,
    /// Índices de canal (1-based).
    pub channels: Vec<usize>,
}

impl Bank {
    pub fn defaults() -> Vec<Self> {
        (0..4)
            .map(|i| Self {
                id: format!("bank-{}", i + 1),
                name: format!("{}–{}", i * 8 + 1, i * 8 + 8),
                channels: (i * 8 + 1..=i * 8 + 8).collect(),
            })
            .collect()
    }
}

/// Preset de EQ criado pelo usuário (valores copiados para o canal ao aplicar).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EqUserPreset {
    pub id: String,
    pub name: String,
    pub hpf_hz: f32,
    pub low_db: f32,
    pub mid_db: f32,
    pub high_db: f32,
}

impl EqUserPreset {
    /// Ponto de partida na primeira execução; depois disso o usuário edita ou apaga tudo.
    pub fn factory_defaults() -> Vec<Self> {
        let p = |id: &str, name: &str, hpf_hz: f32, low_db: f32, mid_db: f32, high_db: f32| Self {
            id: id.into(),
            name: name.into(),
            hpf_hz,
            low_db,
            mid_db,
            high_db,
        };
        vec![
            p("flat", "Flat", 0.0, 0.0, 0.0, 0.0),
            p("male_voice", "Voz masculina", 100.0, -1.0, 1.5, 2.0),
            p("female_voice", "Voz feminina", 120.0, -1.5, 1.0, 2.5),
            p("preaching", "Pregação", 110.0, -2.0, 2.5, 1.5),
            p("acoustic_guitar", "Violão", 90.0, -1.0, 0.5, 2.0),
            p("keyboard", "Teclado", 60.0, 0.0, -1.0, 1.0),
            p("drums", "Bateria", 40.0, 2.0, -1.5, 2.5),
        ]
    }
}

impl Default for ChannelEq {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: EqPreset::Flat,
            hpf_hz: 0.0,
            low_db: 0.0,
            mid_db: 0.0,
            high_db: 0.0,
            user_preset: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelState {
    pub index: usize,
    pub name: String,
    pub role: ChannelRole,
    pub subgroup: SubgroupId,
    pub color: ChannelColor,
    pub fader_db: f32,
    pub trim_db: f32,
    pub pan: f32,
    pub mute: bool,
    pub solo_pfl: bool,
    pub eq: ChannelEq,
    pub comp: CompIntensity,
    pub gate_enabled: bool,
    pub reverb_send_db: f32,
    pub delay_send_db: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubgroupState {
    pub id: SubgroupId,
    pub label: String,
    pub fader_db: f32,
    pub mute: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FxBusState {
    pub fader_db: f32,
    pub mute: bool,
    pub solo_pfl: bool,
    pub decay_or_time_ms: f32,
    pub hpf_hz: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MasterState {
    pub fader_db: f32,
    pub mute: bool,
    pub limiter_enabled: bool,
    pub ceiling_dbtp: f32,
    pub lip_sync_delay_ms: f32,
    pub monitor_pfl_db: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutomationConfig {
    pub level_assistant: bool,
    pub speech_automixer: bool,
    pub auto_ducking: bool,
    pub loudness_auto: bool,
    pub target_lufs: f32,
}

impl Default for AutomationConfig {
    fn default() -> Self {
        Self {
            level_assistant: false,
            speech_automixer: true,
            auto_ducking: false,
            loudness_auto: true,
            target_lufs: -14.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenePreset {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub color: String,
    pub automation: AutomationConfig,
    pub channel_faders_db: Vec<f32>,
    pub channel_mutes: Vec<bool>,
    /// Foto completa do mix (EQ, dinâmica, roteamento, grupos, FX, master). Cenas antigas não têm.
    #[serde(default)]
    pub snapshot: Option<SceneSnapshot>,
    /// O que esta cena restaura ao ser ativada.
    #[serde(default)]
    pub scope: SceneScope,
    /// Duração do fade dos faders ao entrar nesta cena (0 = instantâneo).
    #[serde(default)]
    pub transition_ms: u32,
}

/// Partes do mix que uma cena restaura. Tudo ligado = foto completa.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneScope {
    pub faders: bool,
    pub mutes: bool,
    pub eq: bool,
    pub dynamics: bool,
    pub sends: bool,
    pub groups: bool,
    pub master: bool,
}

impl Default for SceneScope {
    fn default() -> Self {
        Self { faders: true, mutes: true, eq: true, dynamics: true, sends: true, groups: true, master: true }
    }
}

/// Níveis de fader do mix inteiro, para o fade entre cenas.
#[derive(Debug, Clone)]
pub struct FaderLevels {
    pub channels: Vec<f32>,
    pub subgroups: Vec<(String, f32)>,
    pub fx: [f32; 2],
    pub master: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneSnapshot {
    pub channels: Vec<ChannelState>,
    pub subgroups: Vec<SubgroupState>,
    pub fx1_reverb: FxBusState,
    pub fx2_delay: FxBusState,
    pub master: MasterState,
}

/// Resultado da última checagem da mesa (OSC). `Idle` = nunca testada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsoleStatus {
    #[default]
    Idle,
    Checking,
    Ok,
    Unreachable,
    InvalidIp,
    /// Transporte sem OSC (USB local): o IP não é usado.
    NotUsed,
}

/// Papel desta máquina no Laive Bridge (áudio entre duas máquinas pela rede local).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BridgeRole {
    /// Junto da mesa: envia o Master pela rede.
    Source,
    /// Na máquina do OBS/vMix: recebe e entrega ao driver ASIO.
    Destination,
}

/// O que a ponte carrega.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BridgeContent {
    /// O Master já mixado (estéreo): vai ao driver da máquina de destino.
    #[default]
    Master,
    /// As 32 entradas da mesa: o destino mixa com o motor dele (motor remoto).
    Inputs,
    /// O barramento de monitoração (Solo/PFL): toca no fone da máquina de destino (técnico).
    Cue,
}

impl BridgeContent {
    pub fn wire(self) -> u8 {
        match self {
            Self::Master => 0,
            Self::Inputs => 1,
            Self::Cue => 2,
        }
    }

    pub fn from_wire(b: u8) -> Option<Self> {
        match b {
            0 => Some(Self::Master),
            1 => Some(Self::Inputs),
            2 => Some(Self::Cue),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BridgeState {
    #[default]
    Off,
    /// Ligado, mas sem par: destino sem pacotes ou fonte sem resposta.
    Waiting,
    Streaming,
    Error,
}

/// Stream anunciado por outra máquina Laive na rede.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredStream {
    pub stream_id: u32,
    pub name: String,
    pub channels: u8,
    pub flows: u8,
    #[serde(default)]
    pub content: BridgeContent,
    /// IP de quem publica.
    pub host: String,
}

/// Estado do Laive Bridge para a interface. Nunca carrega o código de pareamento.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BridgeStatus {
    pub role: Option<BridgeRole>,
    #[serde(default)]
    pub content: BridgeContent,
    pub state: BridgeState,
    /// IP do destino (fonte) ou da fonte que está transmitindo (destino).
    pub peer: String,
    pub port: u16,
    pub error: String,
    pub loss_percent: f32,
    /// Áudio retido pela rede (destino) ou reportado pelo destino (fonte).
    pub buffer_ms: f32,
    /// Retenção total até o driver (só no destino).
    pub latency_ms: f32,
    /// Diferença entre os relógios de áudio das duas máquinas (só no destino).
    pub drift_ppm: f32,
    pub packets: u64,
    pub lost: u64,
    pub underruns: u64,
    /// Nome do stream que esta máquina publica (fonte).
    #[serde(default)]
    pub stream_name: String,
    /// Destinos recebendo o stream (fonte).
    #[serde(default)]
    pub subscribers: u32,
    /// Streams de outras máquinas vistos na rede (destino).
    #[serde(default)]
    pub streams: Vec<DiscoveredStream>,
    /// Redes pelas quais o áudio chega (destino) ou é enviado (fonte); 2 = redundância ativa.
    #[serde(default)]
    pub paths: u32,
    /// Nome do stream que o destino quer receber.
    #[serde(default)]
    pub subscribed: Option<String>,
    /// Destino: pedindo o código às fontes da rede (pareamento por 1 clique).
    #[serde(default)]
    pub pairing: bool,
    /// Fonte: receptor esperando o aceite para receber o código.
    #[serde(default)]
    pub pair_request: Option<PairRequest>,
    /// Destino: PIN de 4 dígitos que a fonte também mostra; só aceite se forem iguais.
    #[serde(default)]
    pub pair_pin: Option<String>,
}

/// Receptor que pediu pareamento: a fonte mostra nome e IP para o usuário aceitar ou recusar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairRequest {
    pub request_id: String,
    pub name: String,
    pub ip: String,
    /// PIN de conferência: precisa ser igual ao que o receptor mostra.
    pub pin: String,
}

/// Perfil operacional desta máquina (persistido em disco).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineProfile {
    /// Estação do Técnico de Som: mixa canais, controla EQ/cenas e publica na rede.
    Mixer,
    /// Estação da Transmissão (OBS / vMix): interface limpa focada em receber o Master da rede.
    Receiver,
}

/// Diagnóstico da integração com OBS Studio / vMix / drivers de saída no sistema local.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ObsDiagnostics {
    /// Driver `Laive Audio ASIO` registrado no Windows (ou CoreAudio HAL instalado no macOS).
    pub asio_registered: bool,
    /// OBS Studio encontrado nos caminhos padrão do sistema.
    pub obs_installed: bool,
    /// Plugin `obs-asio` instalado no OBS Studio (no macOS não é necessário, CoreAudio é nativo).
    pub obs_asio_installed: bool,
    /// Cabo virtual detectado nas saídas do sistema (VB-Cable / Voicemeeter / BlackHole).
    pub virtual_cable_detected: bool,
    /// Nome do primeiro cabo virtual encontrado, se houver.
    #[serde(default)]
    pub virtual_cable_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionInfo {
    pub console_type: String,
    pub console_ip: String,
    pub console_connected: bool,
    pub console_status: ConsoleStatus,
    pub sample_rate_hz: u32,
    pub network_quality: String,
    pub bridge_mode: String,
    pub driver_target: String,
    pub recording: bool,
    pub recording_file: Option<String>,
    #[serde(default)]
    pub recording_error: Option<String>,
    #[serde(default)]
    pub input_error: Option<String>,
    #[serde(default)]
    pub output_error: Option<String>,
    pub input_device: String,
    pub output_device: String,
    pub available_inputs: Vec<String>,
    pub available_outputs: Vec<String>,
    pub test_tone: bool,
    /// Bloco do motor de mixagem: 20 ms (padrão, transmissão) ou 5 ms (baixa latência).
    #[serde(default = "default_block_ms")]
    pub engine_block_ms: u32,
    /// Canais que a placa de entrada escolhida entrega (0 = simulação ou sem entrada).
    #[serde(default)]
    pub input_channels: u32,
    pub asio_shm_active: bool,
    #[serde(default)]
    pub bridge: BridgeStatus,
    /// Perfil escolhido para esta máquina (`None` = primeira abertura, exibe seletor).
    #[serde(default)]
    pub machine_profile: Option<MachineProfile>,
    /// Quando `true`, a saída local (fone WASAPI/CoreAudio) comuta para `Cue/PFL` se houver Solo ativo.
    #[serde(default)]
    pub local_monitor_follow_solo: bool,
    /// Diagnóstico em tempo real de driver ASIO/CoreAudio, OBS e `obs-asio`.
    #[serde(default)]
    pub obs_diagnostics: ObsDiagnostics,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoudnessMetrics {
    pub short_term_lufs: f32,
    pub momentary_lufs: f32,
    pub integrated_lufs: f32,
    /// Maior true peak (4x) desde o último reset.
    pub true_peak_dbtp: f32,
    pub history_60s: Vec<f32>,
    /// Faixa de loudness (EBU Tech 3342), em LU.
    #[serde(default)]
    pub lra: f32,
    /// Maior true peak nos últimos 3 s (o `true_peak_dbtp` acima não desce).
    #[serde(default)]
    pub true_peak_window_dbtp: f32,
    /// Correlação L/R nos últimos 3 s: +1 mono, -1 fase invertida.
    #[serde(default)]
    pub correlation: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertSeverity {
    Info,
    Warn,
    Critical,
}

/// Alerta ativo do monitor de áudio. `key` identifica a regra (e o canal, se houver).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Alert {
    pub key: String,
    pub severity: AlertSeverity,
    pub message: String,
    /// Canal (1-based) a que o alerta se refere.
    #[serde(default)]
    pub channel: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeterFrame {
    pub channels_db: Vec<f32>,
    pub fx1_db: f32,
    pub fx2_db: f32,
    pub master_l_db: f32,
    pub master_r_db: f32,
    pub pfl_active: bool,
    pub loudness: LoudnessMetrics,
    /// Espectro (dBFS) do canal em foco, em bandas log de 20 Hz a 20 kHz.
    #[serde(default)]
    pub spectrum_db: Vec<f32>,
}

impl MeterFrame {
    /// Quadro sem sinal, só com o pico do Master: usado quando esta máquina apenas recebe áudio.
    pub fn master_only(master_l_db: f32, master_r_db: f32) -> Self {
        const FLOOR_DB: f32 = -90.0;
        Self {
            channels_db: vec![FLOOR_DB; MAX_CHANNELS],
            fx1_db: FLOOR_DB,
            fx2_db: FLOOR_DB,
            master_l_db,
            master_r_db,
            pfl_active: false,
            loudness: LoudnessMetrics {
                short_term_lufs: -70.0,
                momentary_lufs: -70.0,
                integrated_lufs: -70.0,
                true_peak_dbtp: master_l_db.max(master_r_db),
                history_60s: Vec::new(),
                lra: 0.0,
                true_peak_window_dbtp: master_l_db.max(master_r_db),
                correlation: 0.0,
            },
            spectrum_db: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MixerState {
    pub version: String,
    pub active_scene_id: String,
    pub channels: Vec<ChannelState>,
    pub subgroups: Vec<SubgroupState>,
    pub fx1_reverb: FxBusState,
    pub fx2_delay: FxBusState,
    pub master: MasterState,
    pub automation: AutomationConfig,
    pub scenes: Vec<ScenePreset>,
    pub connection: ConnectionInfo,
    /// Canal (1-based) analisado pelo espectro.
    #[serde(default = "default_spectrum_channel")]
    pub spectrum_channel: usize,
    /// Presets de EQ do usuário (persistidos em disco pelo servidor).
    #[serde(default)]
    pub eq_presets: Vec<EqUserPreset>,
    /// Bancos de canais do console (editáveis).
    #[serde(default = "Bank::defaults")]
    pub banks: Vec<Bank>,
    /// O mix atual difere da cena ativa (dentro do escopo dela).
    #[serde(default)]
    pub scene_dirty: bool,
    /// Cena ativa antes da última troca, para "voltar".
    #[serde(default)]
    pub previous_scene_id: String,
}

fn default_block_ms() -> u32 {
    20
}

fn default_spectrum_channel() -> usize {
    1
}

impl MixerState {
    pub fn any_solo_active(&self) -> bool {
        self.channels.iter().any(|c| c.solo_pfl) || self.fx1_reverb.solo_pfl || self.fx2_delay.solo_pfl
    }

    pub fn capture_snapshot(&self) -> SceneSnapshot {
        SceneSnapshot {
            channels: self.channels.clone(),
            subgroups: self.subgroups.clone(),
            fx1_reverb: self.fx1_reverb.clone(),
            fx2_delay: self.fx2_delay.clone(),
            master: self.master.clone(),
        }
    }

    /// Aplica a foto de uma cena, só nas partes do escopo. Solo/PFL e o mute geral nunca são
    /// restaurados por segurança; nome, cor e função do canal são do usuário, não da cena.
    pub fn apply_snapshot(&mut self, snap: &SceneSnapshot, scope: &SceneScope) {
        for (cur, saved) in self.channels.iter_mut().zip(&snap.channels) {
            cur.solo_pfl = false;
            if scope.faders {
                cur.fader_db = saved.fader_db;
                cur.trim_db = saved.trim_db;
                cur.pan = saved.pan;
            }
            if scope.mutes {
                cur.mute = saved.mute;
            }
            if scope.eq {
                cur.eq = saved.eq.clone();
            }
            if scope.dynamics {
                cur.comp = saved.comp;
                cur.gate_enabled = saved.gate_enabled;
            }
            if scope.sends {
                cur.reverb_send_db = saved.reverb_send_db;
                cur.delay_send_db = saved.delay_send_db;
            }
            if scope.groups {
                cur.subgroup = saved.subgroup.clone();
            }
        }
        if scope.groups {
            self.subgroups = snap.subgroups.clone();
        }
        if scope.sends {
            self.fx1_reverb = FxBusState { solo_pfl: false, ..snap.fx1_reverb.clone() };
            self.fx2_delay = FxBusState { solo_pfl: false, ..snap.fx2_delay.clone() };
        }
        if scope.master {
            self.master = MasterState {
                mute: self.master.mute,
                monitor_pfl_db: self.master.monitor_pfl_db,
                ..snap.master.clone()
            };
        }
    }

    pub fn apply_legacy_scene(&mut self, scene: &ScenePreset) {
        for (channel, &fader) in self.channels.iter_mut().zip(&scene.channel_faders_db) {
            channel.fader_db = fader;
        }
        for (channel, &mute) in self.channels.iter_mut().zip(&scene.channel_mutes) {
            channel.mute = mute;
        }
    }

    pub fn fader_levels(&self) -> FaderLevels {
        FaderLevels {
            channels: self.channels.iter().map(|c| c.fader_db).collect(),
            subgroups: self.subgroups.iter().map(|s| (s.id.clone(), s.fader_db)).collect(),
            fx: [self.fx1_reverb.fader_db, self.fx2_delay.fader_db],
            master: self.master.fader_db,
        }
    }

    pub fn set_fader_levels(&mut self, l: &FaderLevels) {
        for (c, &v) in self.channels.iter_mut().zip(&l.channels) {
            c.fader_db = v;
        }
        for s in self.subgroups.iter_mut() {
            if let Some((_, v)) = l.subgroups.iter().find(|(id, _)| *id == s.id) {
                s.fader_db = *v;
            }
        }
        self.fx1_reverb.fader_db = l.fx[0];
        self.fx2_delay.fader_db = l.fx[1];
        self.master.fader_db = l.master;
    }

    /// Mix atual difere da foto da cena ativa (dentro do escopo)? Solo/PFL não contam.
    pub fn compute_scene_dirty(&self) -> bool {
        let Some(scene) = self.scenes.iter().find(|s| s.id == self.active_scene_id) else {
            return false;
        };
        let Some(snap) = &scene.snapshot else {
            return false;
        };
        let mut expected = self.clone();
        expected.apply_snapshot(snap, &scene.scope);
        let strip = |mut s: SceneSnapshot| {
            s.channels.iter_mut().for_each(|c| c.solo_pfl = false);
            s.fx1_reverb.solo_pfl = false;
            s.fx2_delay.solo_pfl = false;
            serde_json::to_value(s).ok()
        };
        strip(self.capture_snapshot()) != strip(expected.capture_snapshot())
    }

    pub fn default_church_setup() -> Self {
        let presets: [(&str, ChannelRole, &str, ChannelColor, f32); 32] = [
            ("Bumbo", ChannelRole::Instrument, "band", ChannelColor::Yellow, -4.0),
            ("Caixa", ChannelRole::Instrument, "band", ChannelColor::Yellow, -3.5),
            ("Chimbal", ChannelRole::Instrument, "band", ChannelColor::Yellow, -8.0),
            ("Tons", ChannelRole::Instrument, "band", ChannelColor::Yellow, -6.0),
            ("Over L", ChannelRole::Instrument, "band", ChannelColor::Yellow, -7.0),
            ("Over R", ChannelRole::Instrument, "band", ChannelColor::Yellow, -7.0),
            ("Baixo", ChannelRole::Instrument, "band", ChannelColor::Orange, -2.5),
            ("Violão", ChannelRole::Instrument, "band", ChannelColor::Orange, -3.0),
            ("Guitarra 1", ChannelRole::Instrument, "band", ChannelColor::Orange, -4.5),
            ("Guitarra 2", ChannelRole::Instrument, "band", ChannelColor::Orange, -6.0),
            ("Teclado L", ChannelRole::Instrument, "band", ChannelColor::Purple, -2.0),
            ("Teclado R", ChannelRole::Instrument, "band", ChannelColor::Purple, -2.0),
            ("VS L", ChannelRole::Playback, "media", ChannelColor::Blue, -5.0),
            ("VS R", ChannelRole::Playback, "media", ChannelColor::Blue, -5.0),
            ("Click/Pad", ChannelRole::Playback, "media", ChannelColor::Blue, -12.0),
            ("Mídia PC", ChannelRole::Playback, "media", ChannelColor::Blue, -4.0),
            ("Voz Lead 1", ChannelRole::Voice, "voices", ChannelColor::Cyan, 0.0),
            ("Voz Lead 2", ChannelRole::Voice, "voices", ChannelColor::Cyan, -1.0),
            ("Back 1", ChannelRole::Voice, "voices", ChannelColor::Cyan, -3.0),
            ("Back 2", ChannelRole::Voice, "voices", ChannelColor::Cyan, -3.0),
            ("Back 3", ChannelRole::Voice, "voices", ChannelColor::Cyan, -4.0),
            ("Back 4", ChannelRole::Voice, "voices", ChannelColor::Cyan, -4.0),
            ("Coral L", ChannelRole::Voice, "voices", ChannelColor::Cyan, -5.0),
            ("Coral R", ChannelRole::Voice, "voices", ChannelColor::Cyan, -5.0),
            ("Amb Sala L", ChannelRole::Ambience, "ambience", ChannelColor::Green, -8.0),
            ("Amb Sala R", ChannelRole::Ambience, "ambience", ChannelColor::Green, -8.0),
            ("Aux 1", ChannelRole::Instrument, "band", ChannelColor::Purple, -10.0),
            ("Aux 2", ChannelRole::Instrument, "band", ChannelColor::Purple, -10.0),
            ("Pastor PR", ChannelRole::Preacher, "preaching", ChannelColor::Red, 0.0),
            ("Púlpito", ChannelRole::Preacher, "preaching", ChannelColor::Red, -1.5),
            ("Sem Fio 1", ChannelRole::Preacher, "preaching", ChannelColor::Red, -2.0),
            ("Sem Fio 2", ChannelRole::Preacher, "preaching", ChannelColor::Red, -2.0),
        ];

        let channels: Vec<ChannelState> = presets
            .iter()
            .enumerate()
            .map(|(i, (name, role, subgroup, color, fader_db))| {
                let is_voice = matches!(role, ChannelRole::Voice | ChannelRole::Preacher);
                ChannelState {
                    index: i + 1,
                    name: (*name).to_string(),
                    role: *role,
                    subgroup: (*subgroup).to_string(),
                    color: *color,
                    fader_db: *fader_db,
                    trim_db: 0.0,
                    pan: 0.0,
                    mute: false,
                    solo_pfl: false,
                    eq: ChannelEq {
                        enabled: is_voice,
                        preset: if matches!(role, ChannelRole::Preacher) {
                            EqPreset::Preaching
                        } else if is_voice {
                            EqPreset::MaleVoice
                        } else {
                            EqPreset::Flat
                        },
                        hpf_hz: if is_voice { 100.0 } else { 0.0 },
                        low_db: 0.0,
                        mid_db: if is_voice { 1.5 } else { 0.0 },
                        high_db: if is_voice { 1.0 } else { 0.0 },
                        user_preset: if matches!(role, ChannelRole::Preacher) {
                            "preaching"
                        } else if is_voice {
                            "male_voice"
                        } else {
                            "flat"
                        }
                        .to_string(),
                    },
                    comp: if is_voice {
                        CompIntensity::Medium
                    } else {
                        CompIntensity::Soft
                    },
                    gate_enabled: matches!(role, ChannelRole::Preacher),
                    reverb_send_db: if matches!(role, ChannelRole::Voice) {
                        -14.0
                    } else {
                        -60.0
                    },
                    delay_send_db: -60.0,
                }
            })
            .collect();

        let default_faders: Vec<f32> = channels.iter().map(|c| c.fader_db).collect();
        let default_mutes: Vec<bool> = channels.iter().map(|c| c.mute).collect();

        let palavra_mutes: Vec<bool> = channels
            .iter()
            .map(|c| matches!(c.role, ChannelRole::Instrument | ChannelRole::Voice))
            .collect();

        let scenes = vec![
            ScenePreset {
                id: "culto".to_string(),
                name: "CULTO".to_string(),
                description: "Mixagem balanceada geral (Louvor + Palavra)".to_string(),
                color: "coral".to_string(),
                automation: AutomationConfig::default(),
                channel_faders_db: default_faders.clone(),
                channel_mutes: default_mutes.clone(),
                snapshot: None,
                scope: SceneScope::default(),
                transition_ms: 0,
            },
            ScenePreset {
                id: "louvor".to_string(),
                name: "LOUVOR".to_string(),
                description: "Banda e vozes abertas, automação de nível ativa".to_string(),
                color: "cyan".to_string(),
                automation: AutomationConfig {
                    level_assistant: true,
                    speech_automixer: false,
                    auto_ducking: false,
                    loudness_auto: true,
                    target_lufs: -14.0,
                },
                channel_faders_db: default_faders.clone(),
                channel_mutes: default_mutes,
                snapshot: None,
                scope: SceneScope::default(),
                transition_ms: 0,
            },
            ScenePreset {
                id: "palavra".to_string(),
                name: "PALAVRA".to_string(),
                description: "Foco na pregação com automixer e ducking ativos".to_string(),
                color: "amber".to_string(),
                automation: AutomationConfig {
                    level_assistant: false,
                    speech_automixer: true,
                    auto_ducking: true,
                    loudness_auto: true,
                    target_lufs: -14.0,
                },
                channel_faders_db: default_faders,
                channel_mutes: palavra_mutes,
                snapshot: None,
                scope: SceneScope::default(),
                transition_ms: 0,
            },
        ];

        Self {
            version: env!("CARGO_PKG_VERSION").to_string(),
            active_scene_id: "culto".to_string(),
            channels,
            subgroups: vec![
                SubgroupState {
                    id: "voices".to_string(),
                    label: "Vozes".to_string(),
                    fader_db: 0.0,
                    mute: false,
                },
                SubgroupState {
                    id: "band".to_string(),
                    label: "Banda".to_string(),
                    fader_db: 0.0,
                    mute: false,
                },
                SubgroupState {
                    id: "preaching".to_string(),
                    label: "Pregação".to_string(),
                    fader_db: 0.0,
                    mute: false,
                },
                SubgroupState {
                    id: "ambience".to_string(),
                    label: "Ambiência".to_string(),
                    fader_db: -3.0,
                    mute: false,
                },
                SubgroupState {
                    id: "media".to_string(),
                    label: "Mídia / VS".to_string(),
                    fader_db: 0.0,
                    mute: false,
                },
            ],
            fx1_reverb: FxBusState {
                fader_db: -6.0,
                mute: false,
                solo_pfl: false,
                decay_or_time_ms: 1800.0,
                hpf_hz: 220.0,
            },
            fx2_delay: FxBusState {
                fader_db: -12.0,
                mute: false,
                solo_pfl: false,
                decay_or_time_ms: 380.0,
                hpf_hz: 300.0,
            },
            master: MasterState {
                fader_db: 0.0,
                mute: false,
                limiter_enabled: true,
                ceiling_dbtp: -1.0,
                lip_sync_delay_ms: 0.0,
                monitor_pfl_db: 0.0,
            },
            automation: AutomationConfig::default(),
            scenes,
            connection: ConnectionInfo {
                console_type: "Behringer X32".to_string(),
                console_ip: "192.168.1.50".to_string(),
                console_connected: false,
                console_status: ConsoleStatus::Idle,
                sample_rate_hz: SAMPLE_RATE_HZ,
                network_quality: "Áudio Local Ativo".to_string(),
                bridge_mode: "USB Local (X-USB)".to_string(),
                driver_target: "OBS / vMix".to_string(),
                recording: false,
                recording_file: None,
                recording_error: None,
                input_error: None,
                output_error: None,
                input_device: "Nenhuma entrada".to_string(),
                output_device: "Padrão do Sistema (OBS / Monitor)".to_string(),
                available_inputs: vec!["Simulação de Culto (Teste)".to_string()],
                available_outputs: vec!["Padrão do Sistema (OBS / Monitor)".to_string()],
                test_tone: false,
                engine_block_ms: 20,
                input_channels: 0,
                asio_shm_active: false,
                bridge: BridgeStatus::default(),
                machine_profile: None,
                local_monitor_follow_solo: false,
                obs_diagnostics: ObsDiagnostics::default(),
            },
            spectrum_channel: 1,
            eq_presets: EqUserPreset::factory_defaults(),
            banks: Bank::defaults(),
            scene_dirty: false,
            previous_scene_id: String::new(),
        }
    }
}

#[cfg(test)]
mod snapshot_tests {
    use super::*;

    #[test]
    fn snapshot_restores_mix_but_not_solo_or_master_mute() {
        let mut m = MixerState::default_church_setup();
        m.channels[0].eq.mid_db = 4.0;
        let snap = m.capture_snapshot();

        m.channels[0].eq.mid_db = -3.0;
        m.channels[0].solo_pfl = true;
        m.master.mute = true;
        m.apply_snapshot(&snap, &SceneScope::default());

        assert_eq!(m.channels[0].eq.mid_db, 4.0);
        assert!(!m.channels[0].solo_pfl);
        assert!(m.master.mute);
    }

    #[test]
    fn scope_limits_recall_and_dirty_flag() {
        let mut m = MixerState::default_church_setup();
        let snap = m.capture_snapshot();
        m.scenes[0].snapshot = Some(snap.clone());
        m.active_scene_id = m.scenes[0].id.clone();
        assert!(!m.compute_scene_dirty());

        let original = m.channels[0].fader_db;
        m.channels[0].fader_db = -20.0;
        assert!(m.compute_scene_dirty());

        // Fora do escopo: nem conta como alterada, nem é restaurada.
        m.scenes[0].scope.faders = false;
        assert!(!m.compute_scene_dirty());
        let scope = m.scenes[0].scope.clone();
        m.apply_snapshot(&snap, &scope);
        assert_eq!(m.channels[0].fader_db, -20.0);

        m.apply_snapshot(&snap, &SceneScope::default());
        assert_eq!(m.channels[0].fader_db, original);
    }
}
