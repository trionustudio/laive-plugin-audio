//! Presets de EQ do usuário, gravados em disco para sobreviver a reinícios.
//! Pasta: %APPDATA%\LaiveAudioDriver (Windows) ou ~/.local/share/laive-audio-driver.

use std::fs;
use std::path::{Path, PathBuf};

use laive_core::model::{Bank, ChannelColor, EqUserPreset, MachineProfile, MixerState, ScenePreset};
use serde::{Deserialize, Serialize};
use tracing::warn;

fn data_dir() -> PathBuf {
    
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
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(presets)?)?;
    fs::rename(&tmp, path)
}

/// `None` = primeira execução (sem arquivo): o chamador mantém os padrões e os grava.
pub fn load_presets() -> Option<Vec<EqUserPreset>> {
    let path = presets_path();
    path.exists().then(|| load_from(&path))
}

pub fn save_presets(presets: &[EqUserPreset]) {
    if let Err(e) = save_to(&presets_path(), presets) {
        warn!("Não foi possível gravar os presets de EQ: {e}");
    }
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

fn try_write_json<T: Serialize>(name: &str, value: &T) -> std::io::Result<()> {
    let path = data_dir().join(name);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(value)?)?;
    fs::rename(&tmp, &path)
}

fn write_json<T: Serialize>(name: &str, value: &T) {
    if let Err(e) = try_write_json(name, value) {
        warn!("Não foi possível gravar {name}: {e}");
    }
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

pub fn load_chat_history() -> ChatHistory {
    let _g = CHAT_HISTORY_LOCK.lock();
    read_json(CHAT_HISTORY_FILE).unwrap_or_default()
}

/// Rejeita o que não cabe nos limites; o resto o chamador grava como veio.
pub fn save_chat_history(h: &ChatHistory) -> Result<(), String> {
    if h.folders.len() > MAX_CHAT_FOLDERS || h.chats.len() > MAX_SAVED_CHATS {
        return Err(format!("Limite de {MAX_CHAT_FOLDERS} pastas e {MAX_SAVED_CHATS} conversas."));
    }
    let _g = CHAT_HISTORY_LOCK.lock();
    try_write_json(CHAT_HISTORY_FILE, h).map_err(|e| format!("Não foi possível gravar o histórico: {e}"))
}

fn read_json<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_str(&fs::read_to_string(data_dir().join(name)).ok()?).ok()
}

/// Grava bancos, nomes/cores dos canais e cenas (o que o usuário personaliza).
pub fn save_user_data(m: &MixerState) {
    write_json(
        "layout.json",
        &Layout {
            banks: m.banks.clone(),
            channels: m
                .channels
                .iter()
                .map(|c| ChannelLabel { index: c.index, name: c.name.clone(), color: c.color })
                .collect(),
        },
    );
    write_json(
        "scenes.json",
        &SceneStore { active_scene_id: m.active_scene_id.clone(), scenes: m.scenes.clone() },
    );
}

/// Aplica o que foi gravado antes sobre o estado padrão; sem arquivo, mantém os padrões.
pub fn apply_user_data(m: &mut MixerState) {
    if let Some(layout) = read_json::<Layout>("layout.json") {
        m.banks = layout.banks;
        for l in layout.channels {
            if let Some(ch) = m.channels.get_mut(l.index.saturating_sub(1)) {
                ch.name = l.name;
                ch.color = l.color;
            }
        }
    }
    if let Some(s) = read_json::<SceneStore>("scenes.json")
        && !s.scenes.is_empty() {
            m.active_scene_id = if s.scenes.iter().any(|x| x.id == s.active_scene_id) {
                s.active_scene_id
            } else {
                s.scenes[0].id.clone()
            };
            m.scenes = s.scenes;
        }
}

/// Preferências desta máquina (perfil Mixer/Receptor e comportamento do fone local).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MachineSettings {
    #[serde(default)]
    pub machine_profile: Option<MachineProfile>,
    #[serde(default = "default_true")]
    pub local_monitor_follow_solo: bool,
}

fn default_true() -> bool {
    true
}

impl Default for MachineSettings {
    fn default() -> Self {
        Self {
            machine_profile: None,
            local_monitor_follow_solo: true,
        }
    }
}

pub fn load_machine_settings() -> MachineSettings {
    read_json("machine.json").unwrap_or_default()
}

pub fn save_machine_settings(settings: &MachineSettings) {
    write_json("machine.json", settings);
}

/// Configuração do Laive Bridge, guardada para a ponte voltar sozinha depois de um reinício.
/// Inclui o código de pareamento em texto: o arquivo fica na pasta do usuário.
#[derive(Serialize, Deserialize)]
pub struct BridgeFile {
    pub enabled: bool,
    #[serde(flatten)]
    pub config: crate::net_bridge::BridgeConfig,
}

fn bridge_path() -> PathBuf {
    data_dir().join("bridge.json")
}

pub fn load_bridge() -> Option<BridgeFile> {
    let mut file: BridgeFile = serde_json::from_str(&fs::read_to_string(bridge_path()).ok()?).ok()?;
    // Código protegido que este usuário não consegue abrir (arquivo de outra conta ou máquina): ignora.
    file.config.code = crate::secret::unprotect(&file.config.code)?;
    Some(file)
}

pub fn save_bridge(file: &BridgeFile) {
    let path = bridge_path();
    let result = (|| -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        let mut on_disk = BridgeFile { enabled: file.enabled, config: file.config.clone() };
        on_disk.config.code = crate::secret::protect(&file.config.code);
        fs::write(&tmp, serde_json::to_string_pretty(&on_disk)?)?;
        fs::rename(&tmp, &path)
    })();
    if let Err(e) = result {
        warn!("Não foi possível gravar a configuração do Laive Bridge: {e}");
    }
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
        assert!(save_chat_history(&too_many).is_err(), "acima do limite não grava");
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
