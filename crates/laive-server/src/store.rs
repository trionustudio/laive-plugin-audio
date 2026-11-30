//! Presets de EQ do usuário, gravados em disco para sobreviver a reinícios.
//! Pasta: %APPDATA%\LaiveAudioDriver (Windows) ou ~/.local/share/laive-audio-driver.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use laive_core::model::{Bank, ChannelColor, EqUserPreset, MachineProfile, MixerState, ScenePreset};
use serde::{Deserialize, Serialize};
use tracing::warn;

pub(crate) fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|p| PathBuf::from(p).join("LaiveAudioDriver"))
        .or_else(|| {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share/laive-audio-driver"))
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

fn presets_path() -> PathBuf {
    data_dir().join("eq-presets.json")
}

fn load_from(path: &Path) -> Vec<EqUserPreset> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Grava em arquivo temporário e renomeia: queda de energia não corrompe a lista.
fn save_to(path: &Path, presets: &[EqUserPreset]) -> std::io::Result<()> {
    write_json_path(path, presets)
}

/// `None` = primeira execução (sem arquivo): o chamador mantém os padrões e os grava.
pub fn load_presets() -> Option<Vec<EqUserPreset>> {
    let path = presets_path();
    path.exists().then(|| load_from(&path))
}

pub fn save_presets(presets: &[EqUserPreset]) -> io::Result<()> {
    save_to(&presets_path(), presets)
}

#[derive(Serialize, Deserialize)]
struct ChannelLabel {
    index: usize,
    name: String,
    color: ChannelColor,
}

#[derive(Serialize, Deserialize)]
struct Layout {
    banks: Vec<Bank>,
    channels: Vec<ChannelLabel>,
}

#[derive(Serialize, Deserialize)]
struct SceneStore {
    active_scene_id: String,
    scenes: Vec<ScenePreset>,
}

fn try_write_json<T: Serialize>(name: &str, value: &T) -> io::Result<()> {
    write_json_path(&data_dir().join(name), value)
}

pub(crate) fn write_json_path<T: Serialize + ?Sized>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        serde_json::to_writer_pretty(&mut file, value)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Pasta de conversas com a IA. O servidor só valida a forma e guarda; quem organiza é a interface.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChatFolder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub collapsed: bool,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SavedChat {
    pub id: String,
    pub title: String,
    /// `None` = fora de pastas (aparece no histórico por data).
    #[serde(default)]
    pub folder_id: Option<String>,
    /// Milissegundos desde 1970.
    pub created_at: u64,
    pub updated_at: u64,
    pub messages: Vec<ChatMessage>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChatHistory {
    #[serde(default)]
    pub folders: Vec<ChatFolder>,
    #[serde(default)]
    pub chats: Vec<SavedChat>,
}

const CHAT_HISTORY_FILE: &str = "copilot-chats.json";
pub const MAX_CHAT_FOLDERS: usize = 100;
pub const MAX_SAVED_CHATS: usize = 500;
static CHAT_HISTORY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod chat_isolation_tests {
    use super::*;

    #[test]
    fn history_scopes_users_and_keeps_legacy_local() {
        assert_eq!(chat_history_file(None), CHAT_HISTORY_FILE);
        assert_ne!(chat_history_file(Some("user_first")), chat_history_file(Some("user_second")));
        assert_ne!(chat_history_file(Some("user_first")), CHAT_HISTORY_FILE);
    }

    #[test]
    fn history_rejects_a_stale_revision() {
        let history = ChatHistory::default();
        let initial = VersionedChatHistory::default();
        let saved = initial.replace(history.clone(), None).unwrap();
        assert!(matches!(saved.replace(history, None), Err(ChatHistoryError::Conflict)));
    }
}

fn chat_history_file(user_id: Option<&str>) -> String {
    user_id.map_or_else(|| CHAT_HISTORY_FILE.to_owned(), |id| format!("copilot-{id}.json"))
}

#[derive(Serialize, Deserialize, Default)]
pub struct VersionedChatHistory {
    #[serde(default)]
    pub revision: Option<uuid::Uuid>,
    #[serde(flatten)]
    pub history: ChatHistory,
}

#[derive(Debug)]
pub enum ChatHistoryError {
    Conflict,
    Limit,
    Storage(std::io::Error),
}

impl VersionedChatHistory {
    fn replace(self, history: ChatHistory, expected: Option<uuid::Uuid>) -> Result<Self, ChatHistoryError> {
        if self.revision != expected {
            return Err(ChatHistoryError::Conflict);
        }
        if history.folders.len() > MAX_CHAT_FOLDERS || history.chats.len() > MAX_SAVED_CHATS {
            return Err(ChatHistoryError::Limit);
        }
        Ok(Self { revision: Some(uuid::Uuid::new_v4()), history })
    }
}

fn read_chat_history(file: &str) -> Result<VersionedChatHistory, ChatHistoryError> {
    match fs::read(data_dir().join(file)) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|error| ChatHistoryError::Storage(std::io::Error::other(error))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(VersionedChatHistory::default()),
        Err(error) => Err(ChatHistoryError::Storage(error)),
    }
}

pub fn load_chat_history(user_id: Option<&str>) -> Result<VersionedChatHistory, ChatHistoryError> {
    let _guard = CHAT_HISTORY_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    read_chat_history(&chat_history_file(user_id))
}

pub fn save_chat_history(
    user_id: Option<&str>,
    request: VersionedChatHistory,
) -> Result<Option<uuid::Uuid>, ChatHistoryError> {
    let _guard = CHAT_HISTORY_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let file = chat_history_file(user_id);
    let next = read_chat_history(&file)?.replace(request.history, request.revision)?;
    try_write_json(&file, &next).map_err(ChatHistoryError::Storage)?;
    Ok(next.revision)
}

fn read_json<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_str(&fs::read_to_string(data_dir().join(name)).ok()?).ok()
}

#[derive(Serialize, Deserialize)]
struct UserData {
    layout: Layout,
    scene_store: SceneStore,
}

/// Layout e cenas são substituídos juntos por uma única operação.
pub fn save_user_data(m: &MixerState) -> io::Result<()> {
    try_write_json("mixer.json", &UserData {
        layout: Layout {
            banks: m.banks.clone(),
            channels: m.channels.iter()
                .map(|c| ChannelLabel { index: c.index, name: c.name.clone(), color: c.color })
                .collect(),
        },
        scene_store: SceneStore { active_scene_id: m.active_scene_id.clone(), scenes: m.scenes.clone() },
    })
}

pub fn apply_user_data(m: &mut MixerState) {
    let (layout, scenes) = match read_json::<UserData>("mixer.json") {
        Some(data) => (Some(data.layout), Some(data.scene_store)),
        None => (read_json("layout.json"), read_json("scenes.json")),
    };
    apply_layout_and_scenes(m, layout, scenes);
}

fn apply_layout_and_scenes(m: &mut MixerState, layout: Option<Layout>, scenes: Option<SceneStore>) {
    if let Some(layout) = layout {
        m.banks = layout.banks;
        for l in layout.channels {
            if let Some(ch) = l.index.checked_sub(1).and_then(|index| m.channels.get_mut(index)) {
                ch.name = l.name;
                ch.color = l.color;
            }
        }
    }
    if let Some(s) = scenes
        && !s.scenes.is_empty()
    {
        m.active_scene_id = if s.scenes.iter().any(|x| x.id == s.active_scene_id) {
            s.active_scene_id
        } else {
            s.scenes[0].id.clone()
        };
        m.scenes = s.scenes;
    }
    restore_active_scene(m);
}

fn restore_active_scene(m: &mut MixerState) {
    let active = m.scenes.iter()
        .find(|scene| scene.id == m.active_scene_id)
        .cloned();
    if let Some(scene) = active {
        m.automation = scene.automation.clone();
        if let Some(snapshot) = &scene.snapshot {
            m.apply_snapshot(snapshot, &scene.scope);
        } else {
            m.apply_legacy_scene(&scene);
        }
    }
    m.scene_dirty = m.compute_scene_dirty();
}

/// Preferências desta máquina (perfil Mixer/Receptor e comportamento do fone local).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MachineSettings {
    #[serde(default)]
    pub machine_profile: Option<MachineProfile>,
    #[serde(default)]
    pub local_monitor_follow_solo: bool,
    #[serde(default)]
    pub input_device: Option<String>,
    #[serde(default)]
    pub output_device: Option<String>,
}

impl Default for MachineSettings {
    fn default() -> Self {
        Self {
            machine_profile: None,
            local_monitor_follow_solo: false,
            input_device: None,
            output_device: None,
        }
    }
}

pub fn load_machine_settings() -> MachineSettings {
    read_json("machine.json").unwrap_or_default()
}

pub fn save_machine_settings(settings: &MachineSettings) -> io::Result<()> {
    try_write_json("machine.json", settings)
}

/// Configuração para a ponte voltar depois do reinício. O código é protegido pelo sistema.
#[derive(Serialize, Deserialize)]
pub struct BridgeFile {
    pub enabled: bool,
    #[serde(flatten)]
    pub config: crate::net_bridge::BridgeConfig,
}

pub fn load_bridge() -> Option<BridgeFile> {
    let mut file: BridgeFile = read_json("bridge.json")?;
    let legacy = !crate::secret::is_protected(&file.config.code);
    file.config.code = crate::secret::unprotect(&file.config.code)?;
    if legacy && let Err(error) = save_bridge(&file) {
        warn!("Não foi possível migrar o código salvo do Bridge: {error}");
    }
    Some(file)
}

pub fn disable_bridge() -> Result<(), String> {
    if let Some(mut saved) = read_json::<BridgeFile>("bridge.json") {
        saved.enabled = false;
        try_write_json("bridge.json", &saved).map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub fn save_bridge(file: &BridgeFile) -> Result<(), String> {
    let previous = read_json::<BridgeFile>("bridge.json").map(|saved| saved.config.code);
    let existing = previous.as_deref().filter(|stored| {
        crate::secret::is_protected(stored)
            && crate::secret::unprotect(stored).as_deref() == Some(file.config.code.as_str())
    });
    let stored = match existing {
        Some(stored) => stored.to_string(),
        None => crate::secret::protect(&file.config.code)?,
    };
    let mut on_disk = BridgeFile { enabled: file.enabled, config: file.config.clone() };
    on_disk.config.code = stored.clone();
    if let Err(error) = try_write_json("bridge.json", &on_disk) {
        if existing.is_none() { crate::secret::discard(&stored); }
        return Err(error.to_string());
    }
    if let Some(previous) = previous.filter(|previous| previous != &stored) {
        crate::secret::discard(&previous);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn historico_do_chat_usa_camel_case_e_respeita_limites() {
        let h = ChatHistory {
            folders: vec![ChatFolder { id: "f1".into(), name: "Culto".into(), collapsed: true }],
            chats: vec![SavedChat {
                id: "c1".into(),
                title: "Loudness".into(),
                folder_id: Some("f1".into()),
                created_at: 1_700_000_000_000,
                updated_at: 1_700_000_100_000,
                messages: vec![ChatMessage { role: "user".into(), content: "oi".into() }],
            }],
        };
        let json = serde_json::to_string(&h).unwrap();
        assert!(json.contains("\"folderId\":\"f1\"") && json.contains("\"updatedAt\""), "{json}");
        assert_eq!(serde_json::from_str::<ChatHistory>(&json).unwrap(), h);

        // arquivo/JSON mínimo e conversa sem pasta
        let min: ChatHistory = serde_json::from_str(r#"{"chats":[{"id":"a","title":"t","createdAt":1,"updatedAt":2,"messages":[]}]}"#).unwrap();
        assert_eq!(min.chats[0].folder_id, None);
        assert!(min.folders.is_empty());
        assert!(serde_json::from_str::<ChatHistory>("{}").is_ok());

        let too_many = ChatHistory { folders: vec![], chats: vec![SavedChat::default(); MAX_SAVED_CHATS + 1] };
        assert!(matches!(
            VersionedChatHistory::default().replace(too_many, None),
            Err(ChatHistoryError::Limit)
        ), "acima do limite não grava");
    }

    #[test]
    fn restores_distinct_legacy_scenes() {
        let mut saved = MixerState::default_church_setup().scenes;
        for (index, (fader, mute)) in [(-12.0, true), (-3.0, false)].into_iter().enumerate() {
            saved[index].channel_faders_db = vec![fader];
            saved[index].channel_mutes = vec![mute];
        }
        let json = serde_json::to_vec(&SceneStore { active_scene_id: saved[0].id.clone(), scenes: saved }).unwrap();
        let mut mixer = MixerState::default_church_setup();
        apply_layout_and_scenes(&mut mixer, None, Some(serde_json::from_slice(&json).unwrap()));
        assert_eq!((mixer.channels[0].fader_db, mixer.channels[0].mute), (-12.0, true));

        let other = mixer.scenes[1].clone();
        assert!(other.snapshot.is_none());
        mixer.apply_legacy_scene(&other);
        assert_eq!((mixer.channels[0].fader_db, mixer.channels[0].mute), (-3.0, false));
    }

    #[test]
    fn restores_the_mix_of_the_active_saved_scene() {
        let mut mixer = MixerState::default_church_setup();
        mixer.channels[0].fader_db = -37.0;
        let snapshot = mixer.capture_snapshot();
        let active = mixer.scenes.iter_mut().find(|scene| scene.id == mixer.active_scene_id).unwrap();
        active.snapshot = Some(snapshot);
        mixer.channels[0].fader_db = 0.0;
        restore_active_scene(&mut mixer);
        assert_eq!(mixer.channels[0].fader_db, -37.0);
    }

    #[test]
    fn presets_roundtrip_through_disk() {
        let path = std::env::temp_dir().join("laive-test-eq-presets").join("eq-presets.json");
        let p = EqUserPreset {
            id: "a".into(),
            name: "Voz do pastor".into(),
            hpf_hz: 110.0,
            low_db: -1.5,
            mid_db: 2.0,
            high_db: 1.0,
        };
        save_to(&path, std::slice::from_ref(&p)).unwrap();
        let back = load_from(&path);
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].name, "Voz do pastor");
        assert_eq!(back[0].mid_db, 2.0);
        assert!(load_from(&path.with_file_name("nao-existe.json")).is_empty());
    }

    #[test]
    fn bridge_file_serde_roundtrip() {
        use laive_core::model::BridgeRole;

        let file = BridgeFile {
            enabled: true,
            config: {
                let mut c = crate::net_bridge::BridgeConfig::new(BridgeRole::Source, laive_core::model::BridgeContent::Inputs, "192.168.1.20", 7321, "culto-2024", "Palco");
                c.subscription = Some("Master ST".into());
                c
            },
        };
        let json = serde_json::to_string(&file).unwrap();
        assert!(json.contains("\"role\":\"source\"") && json.contains("\"enabled\":true"), "{json}");
        let back: BridgeFile = serde_json::from_str(&json).unwrap();
        assert!(back.enabled);
        assert_eq!(back.config.peer_ip, "192.168.1.20");
        assert_eq!(back.config.content, laive_core::model::BridgeContent::Inputs);
        assert_eq!((back.config.stream_name.as_str(), back.config.subscription.as_deref()), ("Palco", Some("Master ST")));
        assert_eq!(back.config.discovery_port, crate::discovery::DISCOVERY_PORT);
        assert_eq!(back.config.role, BridgeRole::Source);
        // Arquivo antigo/mínimo: porta e IP têm padrão.
        let minimal: BridgeFile = serde_json::from_str(r#"{"enabled":false,"role":"destination","code":"abcd"}"#).unwrap();
        assert_eq!(minimal.config.port, crate::net_bridge::DEFAULT_PORT);
        assert_eq!(minimal.config.stream_name, crate::net_bridge::DEFAULT_STREAM_NAME);
    }
}
