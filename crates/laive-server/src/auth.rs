use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::ws::{Message, WebSocket};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header, jwk::JwkSet};
use serde::Deserialize;
use tokio::sync::{Mutex, RwLock};
use tokio::time::Instant;
use tracing::{info, warn};

const REFRESH_OK: Duration = Duration::from_secs(6 * 3600);
const REFRESH_RETRY: Duration = Duration::from_secs(60);
pub const SESSION_EXPIRED: &str = "session_expired";
pub const SESSION_RENEWED: &str = "session_renewed";

pub struct Auth {
    client_id: String,
    issuer: String,
    audience: Option<String>,
    permission: Option<String>,
    api_hostname: String,
    jwks_url: String,
    cache_path: PathBuf,
    jwks: RwLock<Option<JwkSet>>,
    last_refresh: Mutex<Option<Instant>>,
    http: reqwest::Client,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    sid: String,
    client_id: String,
    exp: u64,
    #[serde(default)]
    permissions: Vec<String>,
}

pub struct Session {
    pub user_id: String,
    expires_at: u64,
}

impl Session {
    pub fn expired(&self) -> bool {
        unix_time() >= self.expires_at
    }
}

fn unix_time() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

pub async fn wait_for_expiry(session: Option<&Session>) {
    let Some(session) = session else {
        std::future::pending::<()>().await;
        return;
    };
    while !session.expired() {
        let remaining = session.expires_at.saturating_sub(unix_time());
        tokio::time::sleep(Duration::from_secs(remaining.clamp(1, 60))).await;
    }
}

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

impl Auth {
    pub fn from_env(cache_dir: PathBuf, remote: bool) -> Result<Option<Arc<Self>>, String> {
        let Some(client_id) = setting("WORKOS_CLIENT_ID") else {
            return Ok(None);
        };
        if !valid_id(&client_id, "client_") {
            return Err("WORKOS_CLIENT_ID inválido.".to_string());
        }
        let issuer = setting("WORKOS_ISSUER")
            .ok_or_else(|| "Defina WORKOS_ISSUER com o emissor exato do AuthKit.".to_string())?;
        let issuer_url = reqwest::Url::parse(&issuer).map_err(|_| "WORKOS_ISSUER inválido.")?;
        if issuer_url.scheme() != "https" || issuer_url.host_str().is_none()
            || !issuer_url.username().is_empty() || issuer_url.password().is_some()
            || issuer_url.query().is_some() || issuer_url.fragment().is_some()
        {
            return Err("WORKOS_ISSUER deve ser uma URL HTTPS exata.".to_string());
        }

        let api_hostname = setting("WORKOS_API_HOSTNAME").unwrap_or_else(|| "api.workos.com".into());
        if !api_hostname.split('.').all(|part| {
            !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        }) {
            return Err("WORKOS_API_HOSTNAME deve conter apenas o nome DNS do servidor.".to_string());
        }
        if remote && api_hostname == "api.workos.com" {
            return Err("Configure WORKOS_API_HOSTNAME no mesmo site do painel remoto para renovar o login.".into());
        }

        let cache_path = cache_dir.join(format!("workos-jwks-{api_hostname}-{client_id}.json"));
        let cached = std::fs::read_to_string(&cache_path)
            .ok()
            .and_then(|s| serde_json::from_str::<JwkSet>(&s).ok());
        let auth = Arc::new(Self {
            jwks_url: format!("https://{api_hostname}/sso/jwks/{client_id}"),
            client_id,
            issuer,
            audience: setting("WORKOS_AUDIENCE"),
            permission: setting("WORKOS_PERMISSION").or_else(|| remote.then(|| "audio:operate".into())),
            api_hostname,
            cache_path,
            jwks: RwLock::new(cached),
            last_refresh: Mutex::new(None),
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(4))
                .build()
                .map_err(|err| err.to_string())?,
        });

        let background = auth.clone();
        tokio::spawn(async move {
            loop {
                let wait = if background.refresh().await { REFRESH_OK } else { REFRESH_RETRY };
                tokio::time::sleep(wait).await;
            }
        });
        Ok(Some(auth))
    }

    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    pub fn api_hostname(&self) -> &str {
        &self.api_hostname
    }

    async fn refresh(&self) -> bool {
        let Ok(mut last_attempt) = self.last_refresh.try_lock() else {
            return false;
        };
        if last_attempt.is_some_and(|time| time.elapsed() < REFRESH_RETRY) {
            return false;
        }
        *last_attempt = Some(Instant::now());
        let fetched = async {
            let set = self.http.get(&self.jwks_url).send().await?.error_for_status()?.json::<JwkSet>().await?;
            Ok::<_, reqwest::Error>(set)
        }.await;

        match fetched {
            Ok(set) if !set.keys.is_empty() => {
                *self.jwks.write().await = Some(set.clone());
                let cache_path = self.cache_path.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    if let Err(error) = crate::store::write_json_path(&cache_path, &set) {
                        warn!("Não foi possível gravar as chaves do WorkOS: {error}");
                    }
                }).await;
                info!("Chaves do WorkOS atualizadas.");
                true
            }
            Ok(_) => {
                warn!("JWKS do WorkOS veio vazio: confira o WORKOS_CLIENT_ID.");
                false
            }
            Err(e) => {
                warn!("Não foi possível buscar as chaves do WorkOS (usando cache): {e}");
                false
            }
        }
    }

    pub async fn verify(&self, token: &str) -> Option<Session> {
        if token.len() > 16 * 1024 {
            return None;
        }
        let header = decode_header(token).ok()?;
        if header.alg != Algorithm::RS256 {
            return None;
        }
        let kid = header.kid?;
        let key = match self.key_for(&kid).await {
            Some(key) => key,
            None => {
                self.refresh().await;
                self.key_for(&kid).await?
            }
        };
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_issuer(&[&self.issuer]);
        validation.set_required_spec_claims(&["exp", "iss", "sub"]);
        validation.leeway = 0;
        validation.validate_nbf = true;
        if let Some(audience) = &self.audience {
            validation.set_audience(&[audience]);
            validation.required_spec_claims.insert("aud".to_owned());
        }
        let claims = decode::<Claims>(token, &key, &validation).ok()?.claims;
        if claims.client_id != self.client_id || !valid_id(&claims.sub, "user_") || claims.sid.is_empty()
            || self.permission.as_ref().is_some_and(|permission| !claims.permissions.contains(permission))
        {
            return None;
        }
        let session = Session { user_id: claims.sub, expires_at: claims.exp };
        (!session.expired()).then_some(session)
    }

    async fn key_for(&self, kid: &str) -> Option<DecodingKey> {
        let guard = self.jwks.read().await;
        let jwk = guard.as_ref()?.find(kid)?;
        DecodingKey::from_jwk(jwk).ok()
    }
}

fn valid_id(id: &str, prefix: &str) -> bool {
    id.strip_prefix(prefix).is_some_and(|suffix| {
        !suffix.is_empty() && suffix.len() < 128 && suffix.bytes().all(|c| c.is_ascii_alphanumeric())
    })
}

#[derive(Deserialize)]
struct AuthFrame {
    #[serde(rename = "type")]
    kind: String,
    token: String,
}

async fn authenticate_socket(socket: &mut WebSocket, auth: &Auth, renewal: bool) -> Option<Session> {
    let get_token = async {
        while let Some(Ok(message)) = socket.recv().await {
            if let Message::Text(text) = &message
                && let Ok(frame) = serde_json::from_str::<AuthFrame>(text)
                && frame.kind == "auth"
            {
                return Some(frame.token);
            }
            if matches!(message, Message::Close(_)) || !renewal {
                break;
            }
        }
        None
    };
    let token = tokio::time::timeout(Duration::from_secs(5), get_token).await.ok()??;
    auth.verify(&token).await
}

pub async fn begin_session(socket: &mut WebSocket, auth: Option<&Auth>) -> Result<Option<Session>, ()> {
    match auth {
        None => Ok(None),
        Some(auth) => {
            if let Some(session) = authenticate_socket(socket, auth, false).await {
                Ok(Some(session))
            } else {
                let _ = notify(socket, "unauthorized").await;
                Err(())
            }
        }
    }
}

pub async fn renew_session(socket: &mut WebSocket, auth: &Auth, previous: Option<&Session>) -> Option<Session> {
    notify(socket, SESSION_EXPIRED).await?;
    let renewed = authenticate_socket(socket, auth, true).await.filter(|session| {
        previous.is_some_and(|previous| session.user_id == previous.user_id)
    });
    if renewed.is_some() {
        notify(socket, SESSION_RENEWED).await?;
    } else {
        let _ = notify(socket, "unauthorized").await;
    }
    renewed
}

async fn notify(socket: &mut WebSocket, message: &str) -> Option<()> {
    let json = serde_json::json!({ "type": "error", "message": message }).to_string();
    tokio::time::timeout(Duration::from_secs(2), socket.send(Message::Text(json.into())))
        .await.ok()?.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rejects_garbage_and_unknown_keys() {
        let auth = Auth {
            client_id: "client_test".into(),
            issuer: "https://api.workos.com".into(),
            audience: None,
            permission: None,
            api_hostname: "api.workos.com".into(),
            jwks_url: "http://127.0.0.1:1/jwks".into(),
            cache_path: std::env::temp_dir().join("laive-test-jwks.json"),
            jwks: RwLock::new(None),
            last_refresh: Mutex::new(None),
            http: reqwest::Client::new(),
        };
        assert!(auth.verify("").await.is_none());
        assert!(auth.verify("nao.e.jwt").await.is_none());
        let header = "eyJhbGciOiJSUzI1NiIsImtpZCI6Inh4eCJ9";
        assert!(auth.verify(&format!("{header}.e30.c2ln")).await.is_none());
    }
}
