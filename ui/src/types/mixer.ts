export type ChannelRole = 'voice' | 'preacher' | 'instrument' | 'ambience' | 'playback';
/** Id livre do subgrupo; vazio = canal sem grupo. */
export type SubgroupId = string;
export type ChannelColor = 'yellow' | 'cyan' | 'red' | 'purple' | 'green' | 'blue' | 'orange';
export type EqPreset =
  | 'flat'
  | 'male_voice'
  | 'female_voice'
  | 'preaching'
  | 'acoustic_guitar'
  | 'keyboard'
  | 'drums';
export type CompIntensity = 'off' | 'soft' | 'medium' | 'strong';
export interface Bank {
  id: string;
  name: string;
  /** Índices de canal (1-based). */
  channels: number[];
}

export const CHANNEL_COLORS: ChannelColor[] = ['yellow', 'cyan', 'red', 'purple', 'green', 'blue', 'orange'];
export type MainTab = 'mixer' | 'scenes' | 'assistant' | 'connection' | 'account';

export interface ChannelEq {
  enabled: boolean;
  preset: EqPreset;
  hpf_hz: number;
  low_db: number;
  mid_db: number;
  high_db: number;
  /** Id do preset do usuário aplicado; vazio = nenhum. */
  user_preset: string;
}

export interface EqUserPreset {
  id: string;
  name: string;
  hpf_hz: number;
  low_db: number;
  mid_db: number;
  high_db: number;
}

export interface ChannelState {
  index: number;
  name: string;
  role: ChannelRole;
  subgroup: SubgroupId;
  color: ChannelColor;
  fader_db: number;
  trim_db: number;
  pan: number;
  mute: boolean;
  solo_pfl: boolean;
  eq: ChannelEq;
  comp: CompIntensity;
  gate_enabled: boolean;
  reverb_send_db: number;
  delay_send_db: number;
}

export interface SubgroupState {
  id: SubgroupId;
  label: string;
  fader_db: number;
  mute: boolean;
}

export interface FxBusState {
  fader_db: number;
  mute: boolean;
  solo_pfl: boolean;
  decay_or_time_ms: number;
  hpf_hz: number;
}

export interface MasterState {
  fader_db: number;
  mute: boolean;
  limiter_enabled: boolean;
  ceiling_dbtp: number;
  lip_sync_delay_ms: number;
  monitor_pfl_db: number;
}

export interface AutomationConfig {
  level_assistant: boolean;
  speech_automixer: boolean;
  auto_ducking: boolean;
  loudness_auto: boolean;
  target_lufs: number;
}

export interface ScenePreset {
  id: string;
  name: string;
  description: string;
  color: string;
  automation: AutomationConfig;
  channel_faders_db: number[];
  channel_mutes: boolean[];
  scope: SceneScope;
  /** Duração do fade dos faders ao entrar na cena (0 = instantâneo). */
  transition_ms: number;
}

export interface SceneScope {
  faders: boolean;
  mutes: boolean;
  eq: boolean;
  dynamics: boolean;
  sends: boolean;
  groups: boolean;
  master: boolean;
}

export type ConsoleStatus = 'idle' | 'checking' | 'ok' | 'unreachable' | 'invalid_ip' | 'not_used';

/** Transportes que o servidor aceita em `connect_console`. */
export const TRANSPORT_USB = 'USB Local (X-USB)';
export const TRANSPORT_OSC = 'OSC na X32 + Captura L-R';
export const TRANSPORT_BRIDGE = 'Laive Bridge (UDP Gigabit)';

export type BridgeRole = 'source' | 'destination';
/** `master` = estéreo já mixado; `inputs` = as 32 entradas (motor remoto). */
export type BridgeContent = 'master' | 'inputs' | 'cue';
export type BridgeState = 'off' | 'waiting' | 'streaming' | 'error';

/** Stream anunciado por outra máquina Laive. */
export interface DiscoveredStream {
  stream_id: number;
  name: string;
  channels: number;
  flows: number;
  content: BridgeContent;
  host: string;
}

/** Estado do Laive Bridge. O código da rede nunca volta do servidor. */
export interface BridgeStatus {
  role: BridgeRole | null;
  content: BridgeContent;
  state: BridgeState;
  peer: string;
  port: number;
  error: string;
  loss_percent: number;
  buffer_ms: number;
  latency_ms: number;
  drift_ppm: number;
  packets: number;
  lost: number;
  underruns: number;
  /** Nome do stream publicado por esta máquina (fonte). */
  stream_name: string;
  /** Destinos recebendo o stream (fonte). */
  subscribers: number;
  /** Streams de outras máquinas vistos na rede (destino). */
  streams: DiscoveredStream[];
  /** Redes ativas (2 = redundância funcionando). */
  paths: number;
  /** Stream que o destino quer receber, pelo nome. */
  subscribed: string | null;
  /** Destino: pedindo o código às fontes da rede (pareamento por 1 clique). */
  pairing?: boolean;
  /** Fonte: receptor esperando o aceite. */
  pair_request?: { request_id: string; name: string; ip: string; pin: string } | null;
  /** Destino: PIN de 4 dígitos; precisa ser igual ao da fonte. */
  pair_pin?: string | null;
}

export type MachineProfile = 'mixer' | 'receiver';

export interface ObsDiagnostics {
  asio_registered: boolean;
  obs_installed: boolean;
  obs_asio_installed: boolean;
  virtual_cable_detected: boolean;
  virtual_cable_name: string | null;
}

export interface ConnectionInfo {
  console_type: string;
  console_ip: string;
  console_connected: boolean;
  console_status: ConsoleStatus;
  sample_rate_hz: number;
  network_quality: string;
  bridge_mode: string;
  driver_target: string;
  recording: boolean;
  recording_file: string | null;
  recording_error?: string | null;
  input_error?: string | null;
  output_error?: string | null;
  input_device: string;
  output_device: string;
  available_inputs: string[];
  available_outputs: string[];
  test_tone: boolean;
  /** Bloco do motor: 20 ms (padrão) ou 5 ms (baixa latência). */
  engine_block_ms: number;
  /** Canais que a placa de entrada entrega (0 = simulação). */
  input_channels: number;
  asio_shm_active: boolean;
  /** Ausente em servidor antigo (ainda não reiniciado). */
  bridge?: BridgeStatus;
  machine_profile?: MachineProfile | null;
  local_monitor_follow_solo?: boolean;
  obs_diagnostics?: ObsDiagnostics;
}

export interface LoudnessMetrics {
  short_term_lufs: number;
  momentary_lufs: number;
  integrated_lufs: number;
  true_peak_dbtp: number;
  history_60s: number[];
  lra?: number;
  true_peak_window_dbtp?: number;
  correlation?: number;
}

export interface MeterFrame {
  channels_db: number[];
  fx1_db: number;
  fx2_db: number;
  master_l_db: number;
  master_r_db: number;
  pfl_active: boolean;
  loudness: LoudnessMetrics;
  /** Espectro (dBFS) do canal em foco: 96 bandas log de 20 Hz a 20 kHz. */
  spectrum_db?: number[];
}

export interface MixerState {
  version: string;
  active_scene_id: string;
  channels: ChannelState[];
  subgroups: SubgroupState[];
  fx1_reverb: FxBusState;
  fx2_delay: FxBusState;
  master: MasterState;
  automation: AutomationConfig;
  scenes: ScenePreset[];
  connection: ConnectionInfo;
  spectrum_channel: number;
  eq_presets: EqUserPreset[];
  banks: Bank[];
  scene_dirty: boolean;
  previous_scene_id: string;
}

export interface HostInfo {
  name: string;
  version: string;
  lan_url: string;
  ws_path: string;
  os: string;
}

export type ClientCommand =
  | { type: 'set_channel_fader'; index: number; fader_db: number }
  | { type: 'set_channel_trim'; index: number; trim_db: number }
  | { type: 'set_channel_pan'; index: number; pan: number }
  | { type: 'set_channel_mute'; index: number; mute: boolean }
  | { type: 'set_channel_solo'; index: number; solo_pfl: boolean }
  | { type: 'set_channel_eq'; index: number; eq: ChannelEq }
  | { type: 'set_channel_comp'; index: number; comp: CompIntensity }
  | { type: 'set_channel_gate'; index: number; gate_enabled: boolean }
  | { type: 'set_channel_sends'; index: number; reverb_send_db: number; delay_send_db: number }
  | { type: 'save_eq_preset'; name: string; hpf_hz: number; low_db: number; mid_db: number; high_db: number }
  | { type: 'update_eq_preset'; id: string; hpf_hz: number; low_db: number; mid_db: number; high_db: number }
  | { type: 'rename_eq_preset'; id: string; name: string }
  | { type: 'delete_eq_preset'; id: string }
  | { type: 'set_channel_label'; index: number; name: string; color: ChannelColor }
  | { type: 'create_bank'; name: string }
  | { type: 'rename_bank'; id: string; name: string }
  | { type: 'delete_bank'; id: string }
  | { type: 'set_bank_channels'; id: string; channels: number[] }
  | { type: 'move_bank'; id: string; delta: number }
  | { type: 'create_subgroup'; label: string }
  | { type: 'rename_subgroup'; id: SubgroupId; label: string }
  | { type: 'delete_subgroup'; id: SubgroupId }
  | { type: 'set_channel_subgroup'; index: number; subgroup: SubgroupId }
  | { type: 'focus_channel'; index: number }
  | { type: 'set_subgroup'; id: SubgroupId; fader_db: number; mute: boolean }
  | {
      type: 'set_fx_bus';
      bus: number;
      fader_db: number;
      mute: boolean;
      solo_pfl: boolean;
      decay_or_time_ms: number;
      hpf_hz: number;
    }
  | {
      type: 'set_master';
      fader_db: number;
      mute: boolean;
      limiter_enabled: boolean;
      lip_sync_delay_ms: number;
    }
  | { type: 'set_lip_sync_delay'; ms: number }
  | { type: 'set_automation'; automation: AutomationConfig }
  | { type: 'recall_scene'; scene_id: string }
  | { type: 'save_scene'; name: string; description: string }
  | { type: 'update_scene'; scene_id: string }
  | { type: 'rename_scene'; scene_id: string; name: string; color: string; description?: string }
  | { type: 'update_scene_options'; scene_id: string; scope: SceneScope; transition_ms: number }
  | { type: 'import_scenes'; scenes: ScenePreset[] }
  | { type: 'duplicate_scene'; scene_id: string }
  | { type: 'delete_scene'; scene_id: string }
  | { type: 'move_scene'; scene_id: string; delta: number }
  | { type: 'reset_integrated_loudness' }
  | { type: 'toggle_recording' }
  | { type: 'toggle_test_tone' }
  | { type: 'set_audio_devices'; input_device: string; output_device: string }
  | { type: 'connect_console'; console_ip: string; bridge_mode: string }
  | { type: 'start_bridge'; role: BridgeRole; content: BridgeContent; peer_ip: string; peer_ip_b: string; port: number; code: string; stream_name: string }
  | { type: 'stop_bridge' }
  | { type: 'pair_search'; enable: boolean }
  | { type: 'pair_answer'; request_id: string; accept: boolean }
  | { type: 'set_engine_latency'; low_latency: boolean }
  | { type: 'set_subscription'; name: string | null }
  | { type: 'set_machine_profile'; profile: MachineProfile }
  | { type: 'set_local_monitor_follow_solo'; enabled: boolean }
  | { type: 'refresh_diagnostics' };

export type AlertSeverity = 'info' | 'warn' | 'critical';

export interface Alert {
  key: string;
  severity: AlertSeverity;
  message: string;
  /** Canal (1-based) a que o alerta se refere. */
  channel?: number | null;
}

export type ServerEvent =
  | { type: 'full_state'; state: MixerState }
  | { type: 'alerts'; alerts: Alert[] }
  | { type: 'meters'; frame: MeterFrame }
  | { type: 'error'; message: string };
