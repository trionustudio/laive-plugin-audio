use super::*;

#[test]
fn health_rejects_an_unrelated_http_service() {
    assert!(!is_laive_host(&serde_json::json!({
        "name": "Another service",
        "version": "0.1.0",
        "ws_path": "/ws",
    })));
    assert!(!is_laive_host(&serde_json::json!({"name": "Laive Áudio Driver"})));
    assert!(is_laive_host(&serde_json::json!({
        "app_id": "com.laive.audio",
        "panel_api": 2,
        "ws_path": "/ws",
    })));
}

#[test]
fn window_ipc_is_limited_to_the_local_panel() {
    assert!(is_panel_url("http://localhost:7320/"));
    assert!(!is_panel_url("http://localhost:7321/"));
    assert!(!is_panel_url("https://localhost:7320/"));
    assert!(!is_panel_url("http://localhost.example.com:7320/"));
}

#[test]
fn launcher_accepts_only_loopback_or_an_https_origin() {
    let info = |url| serde_json::json!({
        "app_id": "com.laive.audio",
        "panel_api": 2,
        "ws_path": "/ws",
        "lan_url": url,
    });
    assert!(panel_address(&info("http://localhost:7320")).is_some());
    assert!(panel_address(&info("https://mixer.example.com")).is_some());
    assert!(panel_address(&info("http://mixer.example.com")).is_none());
    assert!(panel_address(&info("https://mixer.example.com/login")).is_none());
}
