use axum::{
    extract::{Request, State},
    http::{HeaderMap, HeaderName, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};

const LOCAL_AUTHORITIES: &[&str] = &[
    "localhost:7320",
    "127.0.0.1:7320",
    "localhost:5173",
    "127.0.0.1:5173",
];

#[derive(Clone)]
pub struct PanelAccess {
    public: Option<(String, String)>,
    disabled: bool,
}

impl PanelAccess {
    pub fn new(public: Option<String>, auth_configured: bool) -> Result<Self, String> {
        let public = public
            .map(|origin| {
                if !auth_configured {
                    return Err("LAIVE_PUBLIC_ORIGIN exige autenticação WorkOS.".to_string());
                }
                let url = reqwest::Url::parse(&origin).map_err(|err| err.to_string())?;
                let canonical = url.origin().ascii_serialization();
                if url.scheme() != "https" || origin.strip_suffix('/').unwrap_or(&origin) != canonical {
                    return Err("LAIVE_PUBLIC_ORIGIN deve conter apenas uma origem HTTPS.".to_string());
                }
                Ok((canonical["https://".len()..].to_string(), canonical))
            })
            .transpose()?;
        Ok(Self { public, disabled: false })
    }

    pub fn disabled() -> Self {
        Self { public: None, disabled: true }
    }

    pub fn url(&self) -> &str {
        self.public
            .as_ref()
            .map_or("http://localhost:7320", |(_, origin)| origin)
    }

    fn permits(&self, headers: &HeaderMap, websocket: bool) -> bool {
        let Some(host) = unique_header(headers, &header::HOST) else {
            return false;
        };
        let origin = unique_header(headers, &header::ORIGIN);
        if origin.is_none() && (websocket || headers.contains_key(header::ORIGIN)) {
            return false;
        }

        let forwarded_proto = HeaderName::from_static("x-forwarded-proto");
        let forwarded = ["forwarded", "x-forwarded-for", "x-forwarded-host", "x-forwarded-proto"]
            .iter()
            .any(|&name| headers.contains_key(name));
        if LOCAL_AUTHORITIES.contains(&host) && !forwarded {
            return origin.is_none_or(|value| value.strip_prefix("http://") == Some(host));
        }

        self.public.as_ref().is_some_and(|(authority, public)| {
            host == authority
                && unique_header(headers, &forwarded_proto) == Some("https")
                && origin.is_none_or(|value| value == public)
        })
    }
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

pub async fn restrict(
    State(access): State<PanelAccess>,
    request: Request,
    next: Next,
) -> Response {
    let websocket = matches!(request.uri().path(), "/ws" | "/ws/monitor");
    if !access.permits(request.headers(), websocket) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if access.disabled && request.uri().path() != "/api/info" {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Painel desativado. Confira a configuração do WorkOS no servidor.",
        ).into_response();
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{header, HeaderMap};

    #[test]
    fn local_panel_accepts_only_same_local_origin() {
        let access = PanelAccess::new(None, false).unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "localhost:7320".parse().unwrap());
        headers.insert(header::ORIGIN, "http://localhost:7320".parse().unwrap());
        assert!(access.permits(&headers, true));
        headers.remove(header::ORIGIN);
        assert!(!access.permits(&headers, true));
        assert!(access.permits(&headers, false));
    }

    #[test]
    fn public_panel_requires_auth_and_tls_proxy() {
        let public = Some("https://laive.example.test".to_string());
        assert!(PanelAccess::new(public.clone(), false).is_err());
        assert!(PanelAccess::new(Some("http://laive.example.test".into()), true).is_err());
        let access = PanelAccess::new(public, true).unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "laive.example.test".parse().unwrap());
        headers.insert(header::ORIGIN, "https://laive.example.test".parse().unwrap());
        assert!(!access.permits(&headers, true));
        headers.insert("x-forwarded-proto", "https".parse().unwrap());
        assert!(access.permits(&headers, true));
        headers.remove(header::ORIGIN);
        assert!(!access.permits(&headers, true));
    }
}
