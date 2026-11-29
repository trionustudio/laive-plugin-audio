//! Co-piloto de mixagem (Fase 2): chat com o Claude e ferramentas só de leitura sobre o estado do mix.
//! O Claude não ouve o áudio nem altera o mix: recebe estado e medições em JSON e aconselha.
//! Chamada HTTP direta (Rust não tem SDK oficial da Anthropic).

use laive_core::model::{Alert, MeterFrame, MixerState};
use serde::Deserialize;
use serde_json::{json, Value};

pub const API_URL: &str = "https://api.anthropic.com/v1/messages";
pub const DEFAULT_MODEL: &str = "claude-sonnet-5-5";
pub const MAX_MESSAGES: usize = 20;
pub const MAX_MESSAGE_CHARS: usize = 4000;
const MAX_ROUNDS: usize = 5;

/// Persona, limites do console, método de diagnóstico e formato de resposta (arquivo ao lado, em Markdown).
const SYSTEM_PROMPT: &str = include_str!("copilot_prompt.md");

#[derive(Debug, Clone, Deserialize)]
pub struct ChatMsg {
    pub role: String,
    pub content: String,
}

/// Foto do que o servidor sabe agora; as ferramentas leem daqui.
pub struct Live {
    pub mixer: MixerState,
    pub meters: Option<MeterFrame>,
    pub alerts: Vec<Alert>,
}

/// Lê uma configuração: primeiro o ambiente do processo; se faltar, no Windows, o ambiente gravado do usuário.
/// Um app aberto antes da variável existir não a herda, e reabrir tudo na ordem certa é frágil.
pub fn config_var(name: &str) -> Option<String> {
    if let Ok(v) = std::env::var(name)
        && !v.trim().is_empty() {
            return Some(v.trim().to_string());
        }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = std::process::Command::new("reg")
            .args(["query", r"HKCU\Environment", "/v", name])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        parse_reg_value(&String::from_utf8_lossy(&out.stdout), name)
    }
    #[cfg(not(windows))]
    None
}

/// Extrai o valor da saída de `reg query` ("    NOME    REG_SZ    valor").
fn parse_reg_value(out: &str, name: &str) -> Option<String> {
    out.lines().find_map(|line| {
        let rest = line.trim().strip_prefix(name)?;
        let (_, value) = rest.split_once("REG_SZ").or_else(|| rest.split_once("REG_EXPAND_SZ"))?;
        let v = value.trim();
        (!v.is_empty()).then(|| v.to_string())
    })
}

/// Limites da entrada (a UI manda o histórico inteiro a cada pergunta): protege o custo.
pub fn validate(msgs: &[ChatMsg]) -> Result<(), String> {
    if msgs.is_empty() || msgs.len() > MAX_MESSAGES {
        return Err(format!("Envie de 1 a {MAX_MESSAGES} mensagens."));
    }
    if msgs[0].role != "user" || msgs[msgs.len() - 1].role != "user" {
        return Err("A conversa deve começar e terminar com uma mensagem do usuário.".into());
    }
    for m in msgs {
        if m.role != "user" && m.role != "assistant" {
            return Err("Papel de mensagem inválido.".into());
        }
        let n = m.content.chars().count();
        if m.content.trim().is_empty() || n > MAX_MESSAGE_CHARS {
            return Err(format!("Cada mensagem deve ter de 1 a {MAX_MESSAGE_CHARS} caracteres."));
        }
    }
    Ok(())
}

fn tools_def() -> Value {
    json!([
        {
            "name": "get_mix_state",
            "description": "Estado atual do mix: cena, canais não mutados (nome, papel, fader, trim, pan, EQ, compressor, gate, sends), canais mutados, subgrupos, master, FX e automação. Use antes de falar de ajustes.",
            "input_schema": {"type": "object", "properties": {}}
        },
        {
            "name": "get_metrics",
            "description": "Medições agora: loudness (momentâneo, curto prazo, integrado, LRA), true peak, correlação L/R, pico do master e dos canais ativos, histórico de 60 s do curto prazo e alertas ativos do monitor.",
            "input_schema": {"type": "object", "properties": {}}
        }
    ])
}

fn r1(x: f32) -> f64 {
    (f64::from(x) * 10.0).round() / 10.0
}

pub fn mix_state_json(m: &MixerState) -> Value {
    let channels: Vec<Value> = m
        .channels
        .iter()
        .filter(|c| !c.mute)
        .map(|c| {
            json!({
                "n": c.index, "nome": c.name, "papel": c.role, "subgrupo": c.subgroup,
                "fader_db": r1(c.fader_db), "trim_db": r1(c.trim_db), "pan": r1(c.pan),
                "eq": c.eq, "comp": c.comp, "gate": c.gate_enabled,
                "send_reverb_db": r1(c.reverb_send_db), "send_delay_db": r1(c.delay_send_db),
            })
        })
        .collect();
    let muted: Vec<String> = m.channels.iter().filter(|c| c.mute).map(|c| format!("{} {}", c.index, c.name.trim())).collect();
    json!({
        "cena": {"id": m.active_scene_id, "alterada_desde_o_preset": m.scene_dirty},
        "canais": channels, "mutados": muted, "subgrupos": m.subgroups,
        "master": m.master, "fx_reverb": m.fx1_reverb, "fx_delay": m.fx2_delay, "automation": m.automation,
    })
}

pub fn metrics_json(live: &Live) -> Value {
    let Some(f) = &live.meters else {
        return json!({"erro": "Ainda sem medições do motor de áudio."});
    };
    let l = &f.loudness;
    let h = &l.history_60s;
    let history: Vec<f64> = h.iter().rev().step_by(5).map(|&v| r1(v)).collect::<Vec<_>>().into_iter().rev().collect();
    let active: Vec<Value> = f
        .channels_db
        .iter()
        .enumerate()
        .filter(|(_, db)| **db > -50.0)
        .map(|(i, &db)| json!({"n": i + 1, "nome": live.mixer.channels.get(i).map_or("", |c| c.name.trim()), "pico_db": r1(db)}))
        .collect();
    json!({
        "loudness": {
            "momentary_lufs": r1(l.momentary_lufs), "short_term_lufs": r1(l.short_term_lufs),
            "integrated_lufs": r1(l.integrated_lufs), "lra_lu": r1(l.lra),
            "true_peak_hold_dbtp": r1(l.true_peak_dbtp), "true_peak_ultimos_3s_dbtp": r1(l.true_peak_window_dbtp),
            "correlacao_lr": r1(l.correlation * 10.0) / 10.0,
        },
        "short_term_ultimos_60s_a_cada_5s": history,
        "master_pico_db": {"l": r1(f.master_l_db), "r": r1(f.master_r_db)},
        "canais_ativos": active,
        "alertas": live.alerts,
        "observacao": "-70 LUFS e -60 dB são o piso (silêncio). O true peak usa interpolação 4x aproximada.",
    })
}

fn run_tool(name: &str, live: &Live) -> (Value, bool) {
    match name {
        "get_mix_state" => (mix_state_json(&live.mixer), false),
        "get_metrics" => (metrics_json(live), false),
        other => (json!({"erro": format!("Ferramenta desconhecida: {other}")}), true),
    }
}

fn api_error(status: u16, body: &Value) -> String {
    match status {
        401 => "Chave da API da Anthropic inválida (confira ANTHROPIC_API_KEY).".into(),
        429 => "Limite de uso da IA atingido; tente de novo em instantes.".into(),
        500..=599 => "A IA está indisponível ou sobrecarregada; tente de novo.".into(),
        _ => format!("Erro da IA ({status}): {}", body["error"]["message"].as_str().unwrap_or("sem detalhe")),
    }
}

fn text_of(content: &Value) -> String {
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Conversa com o Claude: roda o laço de ferramentas (só leitura) até ele responder em texto.
/// `url` é parâmetro para os testes apontarem para um servidor local.
pub async fn chat(
    http: &reqwest::Client,
    url: &str,
    key: &str,
    workspace: Option<&str>,
    model: &str,
    history: &[ChatMsg],
    live: &Live,
) -> Result<String, String> {
    let mut messages: Vec<Value> = history.iter().map(|m| json!({"role": m.role, "content": m.content})).collect();

    for _ in 0..MAX_ROUNDS {
        // Sonnet 5.5: pensamento sempre ligado (não enviar `thinking`), sem tool_choice forçado, sem temperature.
        let body = json!({
            "model": model,
            "max_tokens": 16000,
            "system": SYSTEM_PROMPT,
            "tools": tools_def(),
            "output_config": {"effort": "medium"},
            "fallbacks": "default",
            "messages": messages,
        });
        let mut req = http
            .post(url)
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01")
            .header("anthropic-beta", "server-side-fallback-2026-07-01");
        // Chave sem workspace fixo: a API exige o id do workspace no header.
        if let Some(w) = workspace {
            req = req.header("anthropic-workspace-id", w);
        }
        let resp = req
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Falha de rede ao falar com a IA: {}", e.without_url()))?;
        let status = resp.status();
        let v: Value = resp.json().await.map_err(|_| "Resposta inválida da IA.".to_string())?;
        if !status.is_success() {
            return Err(api_error(status.as_u16(), &v));
        }

        let content = v["content"].clone();
        match v["stop_reason"].as_str() {
            Some("tool_use") => {
                // Todos os tool_result na mesma mensagem; o conteúdo do assistente volta intacto (inclui blocos de thinking).
                let results: Vec<Value> = content
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|b| b["type"] == "tool_use")
                    .map(|b| {
                        let (out, is_err) = run_tool(b["name"].as_str().unwrap_or(""), live);
                        let mut r = json!({"type": "tool_result", "tool_use_id": b["id"], "content": out.to_string()});
                        if is_err {
                            r["is_error"] = json!(true);
                        }
                        r
                    })
                    .collect();
                messages.push(json!({"role": "assistant", "content": content}));
                messages.push(json!({"role": "user", "content": results}));
            }
            Some("refusal") => return Err("A IA recusou responder a esta pergunta.".into()),
            reason => {
                let mut text = text_of(&content);
                if text.is_empty() {
                    return Err("A IA não devolveu texto.".into());
                }
                if reason == Some("max_tokens") {
                    text.push_str("\n\n(resposta cortada pelo limite de tamanho)");
                }
                return Ok(text);
            }
        }
    }
    Err("A IA usou ferramentas demais sem concluir. Tente de novo.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::State, http::HeaderMap, routing::post, Json, Router};
    use std::sync::{Arc, Mutex};

    fn msg(role: &str, content: &str) -> ChatMsg {
        ChatMsg { role: role.into(), content: content.into() }
    }

    fn live() -> Live {
        let mixer = MixerState::default_church_setup();
        let mut meters = MeterFrame::master_only(-6.0, -7.0);
        meters.channels_db = vec![-60.0; 32];
        meters.channels_db[3] = -12.3;
        meters.loudness.short_term_lufs = -14.04;
        Live { mixer, meters: Some(meters), alerts: vec![] }
    }

    #[test]
    fn prompt_cita_as_ferramentas_e_os_controles_do_console() {
        for tool in ["get_mix_state", "get_metrics"] {
            assert!(SYSTEM_PROMPT.contains(tool), "o prompt não cita {tool}");
            assert!(tools_def().to_string().contains(tool));
        }
        for control in ["trim", "eq.mid", "comp", "master.fader", "lip_sync", "automation.target_lufs"] {
            assert!(SYSTEM_PROMPT.contains(control), "o prompt não cita {control}");
        }
    }

    #[test]
    fn le_valor_da_saida_do_reg_query() {
        let out = "\r\nHKEY_CURRENT_USER\\Environment\r\n    ANTHROPIC_WORKSPACE_ID    REG_SZ    wrkspc_abc\r\n\r\n";
        assert_eq!(parse_reg_value(out, "ANTHROPIC_WORKSPACE_ID").as_deref(), Some("wrkspc_abc"));
        assert_eq!(parse_reg_value(out, "ANTHROPIC_API_KEY"), None);
        assert_eq!(parse_reg_value("    X    REG_EXPAND_SZ    a b", "X").as_deref(), Some("a b"));
        assert_eq!(parse_reg_value("    X    REG_SZ    ", "X"), None);
        // sem variável no registro, `reg` responde só em stderr: stdout vazio
        assert_eq!(parse_reg_value("", "X"), None);
    }

    #[test]
    fn valida_a_entrada() {
        assert!(validate(&[msg("user", "oi")]).is_ok());
        assert!(validate(&[]).is_err());
        assert!(validate(&[msg("assistant", "oi")]).is_err());
        assert!(validate(&[msg("user", "oi"), msg("assistant", "olá")]).is_err(), "tem que terminar no usuário");
        assert!(validate(&[msg("user", "   ")]).is_err());
        assert!(validate(&[msg("user", &"a".repeat(MAX_MESSAGE_CHARS + 1))]).is_err());
        assert!(validate(&[msg("system", "x"), msg("user", "oi")]).is_err());
        let many: Vec<ChatMsg> = (0..=MAX_MESSAGES).map(|_| msg("user", "oi")).collect();
        assert!(validate(&many).is_err());
    }

    #[test]
    fn estado_separa_mutados_e_metricas_arredondam() {
        let mut l = live();
        l.mixer.channels[0].mute = true;
        let s = mix_state_json(&l.mixer);
        assert!(s["mutados"][0].as_str().unwrap().starts_with("1 "));
        assert!(s["canais"].as_array().unwrap().iter().all(|c| c["n"] != 1));

        let m = metrics_json(&l);
        assert_eq!(m["loudness"]["short_term_lufs"], -14.0);
        assert_eq!(m["canais_ativos"].as_array().unwrap().len(), 1);
        assert_eq!(m["canais_ativos"][0]["n"], 4);

        l.meters = None;
        assert!(metrics_json(&l)["erro"].is_string());
    }

    #[test]
    fn erros_da_api_viram_mensagem_sem_vazar_detalhe_interno() {
        assert!(api_error(401, &json!({})).contains("ANTHROPIC_API_KEY"));
        assert!(api_error(429, &json!({})).contains("Limite"));
        assert!(api_error(529, &json!({})).contains("indisponível"));
        assert!(api_error(400, &json!({"error": {"message": "xyz"}})).contains("xyz"));
    }

    type Seen = Arc<Mutex<Vec<(String, Value)>>>;

    async fn mock(State(seen): State<Seen>, headers: HeaderMap, Json(body): Json<Value>) -> Json<Value> {
        let h = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let key = format!("{}|{}", h("x-api-key"), h("anthropic-workspace-id"));
        let n = {
            let mut s = seen.lock().unwrap();
            s.push((key, body));
            s.len()
        };
        if n == 1 {
            Json(json!({
                "stop_reason": "tool_use",
                "content": [
                    {"type": "thinking", "thinking": "", "signature": "sig"},
                    {"type": "tool_use", "id": "toolu_1", "name": "get_metrics", "input": {}},
                    {"type": "tool_use", "id": "toolu_2", "name": "nao_existe", "input": {}}
                ]
            }))
        } else {
            Json(json!({"stop_reason": "end_turn", "content": [{"type": "text", "text": "Short-term em -14,0 LUFS: no alvo."}]}))
        }
    }

    #[tokio::test]
    async fn laco_executa_ferramentas_e_devolve_o_texto() {
        let seen: Seen = Arc::default();
        let app = Router::new().route("/v1/messages", post(mock)).with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1/messages", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let out = chat(&reqwest::Client::new(), &url, "k-teste", Some("wrkspc_x"), DEFAULT_MODEL, &[msg("user", "como está o loudness?")], &live())
            .await
            .unwrap();
        assert!(out.contains("no alvo"));

        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].0, "k-teste|wrkspc_x", "chave e workspace nos headers");
        let first = &seen[0].1;
        assert_eq!(first["model"], DEFAULT_MODEL);
        assert!(first.get("temperature").is_none() && first.get("thinking").is_none() && first.get("tool_choice").is_none());
        assert_eq!(first["tools"].as_array().unwrap().len(), 2);

        let msgs = seen[1].1["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[1]["role"], "assistant");
        assert_eq!(msgs[1]["content"][0]["type"], "thinking", "o bloco de thinking volta intacto");
        let results = msgs[2]["content"].as_array().unwrap();
        assert_eq!(results.len(), 2, "todos os tool_result na mesma mensagem");
        assert_eq!(results[0]["tool_use_id"], "toolu_1");
        assert!(results[0]["content"].as_str().unwrap().contains("short_term_lufs"));
        assert_eq!(results[1]["is_error"], true);
    }
}
