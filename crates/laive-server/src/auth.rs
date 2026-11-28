//! Validação do access token do WorkOS AuthKit no WebSocket.
//!
//! Ligada só quando `WORKOS_CLIENT_ID` está definido. As chaves públicas (JWKS) ficam em cache
//! no disco: sem internet durante a live, quem já tem token válido continua conectando.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use jsonwebtoken::{decode, decode_header, jwk::JwkSet, Algorithm, DecodingKey, Validation};
use tokio::sync::RwLock;
use tracing::{info, warn};

const REFRESH_OK: Duration = Duration::from_secs(6 * 3600);
const REFRESH_RETRY: Duration = Duration::from_secs(60);

pub struct Auth {
    jwks_url: String,
    cache_path: PathBuf,
    jwks: RwLock<Option<JwkSet>>,
    http: reqwest::Client,
}

impl Auth {
    /// `None` = autenticação desligada (variável de ambiente ausente).
    pub fn from_env() -> Option<Arc<Self>> {
        let client_id = std::env::var("WORKOS_CLIENT_ID").ok()?.trim().to_string();
        if client_id.is_empty() {
            return None;
        }
        let cache_path = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("workos-jwks.json")))
            .unwrap_or_else(|| PathBuf::from("workos-jwks.json"));
        let cached = std::fs::read_to_string(&cache_path)
            .ok()
            .and_then(|s| serde_json::from_str::<JwkSet>(&s).ok());

        let auth = Arc::new(Self {
            jwks_url: format!("https://api.workos.com/sso/jwks/{client_id}"),
            cache_path,
            jwks: RwLock::new(cached),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .build()
                .expect("cliente HTTP"),
        });

        let bg = auth.clone();
        tokio::spawn(async move {
            loop {
                let wait = if bg.refresh().await { REFRESH_OK } else { REFRESH_RETRY };
                tokio::time::sleep(wait).await;
            }
        });
        Some(auth)
    }

    async fn refresh(&self) -> bool {
        let fetched = async {
            let set = self.http.get(&self.jwks_url).send().await?.error_for_status()?.json::<JwkSet>().await?;
            Ok::<_, reqwest::Error>(set)
        }
        .await;

        match fetched {
            Ok(set) if !set.keys.is_empty() => {
                if let Ok(json) = serde_json::to_string(&set) {
                    let _ = std::fs::write(&self.cache_path, json);
                }
                *self.jwks.write().await = Some(set);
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

    pub async fn verify(&self, token: &str) -> bool {
        let Ok(header) = decode_header(token) else {
            return false;
        };
        if header.alg != Algorithm::RS256 {
            return false;
        }
        let Some(kid) = header.kid else {
            return false;
        };

        // Chave nova (rotação) que o cache ainda não conhece: busca de novo uma vez.
        if self.key_for(&kid).await.is_none() {
            self.refresh().await;
        }
        let Some(key) = self.key_for(&kid).await else {
            return false;
        };

        // Sem checagem de `aud`/`iss`: o AuthKit pode usar domínio próprio; a assinatura do JWKS
        // do seu Client ID já garante a origem. A expiração (`exp`) é validada.
        let mut validation = Validation::new(Algorithm::RS256);
        validation.validate_aud = false;
        decode::<serde_json::Value>(token, &key, &validation).is_ok()
    }

    async fn key_for(&self, kid: &str) -> Option<DecodingKey> {
        let guard = self.jwks.read().await;
        let jwk = guard.as_ref()?.find(kid)?;
        DecodingKey::from_jwk(jwk).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offline_auth() -> Auth {
        Auth {
            jwks_url: "http://127.0.0.1:1/jwks".to_string(),
            cache_path: std::env::temp_dir().join("laive-test-jwks.json"),
            jwks: RwLock::new(None),
            http: reqwest::Client::new(),
        }
    }

    #[tokio::test]
    async fn rejects_garbage_and_unknown_keys() {
        let auth = offline_auth();
        assert!(!auth.verify("").await);
        assert!(!auth.verify("nao.e.jwt").await);
        // Cabeçalho RS256 válido com kid desconhecido, sem chaves em cache.
        let header = "eyJhbGciOiJSUzI1NiIsImtpZCI6Inh4eCJ9"; // {"alg":"RS256","kid":"xxx"}
        assert!(!auth.verify(&format!("{header}.e30.c2ln")).await);
    }
}
