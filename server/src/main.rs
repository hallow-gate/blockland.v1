#![allow(dead_code)]
//! Blockland game server (Rust).
//!   /            WebSocket: Blockland survival (?mode=surv) and Magic Arena (?mode=magic)
//!   /rift        WebSocket: Rift Arena 5v5 (also the default when no ?mode is given)
//!   ?sid=...     reconnect-safe session id        ?world=NAME  private / named world (optional)
//!   /stats       JSON status        /healthz  health check
//!   WEB_DIR=...  optionally also serves the website (index.html, rift-arena.html, ...) from the same port
mod blockland;
mod conn;
mod hub;
mod rift;
mod rift_data;
mod util;
mod world;
#[cfg(test)]
mod tests;

use axum::{
    extract::{ws::WebSocketUpgrade, ConnectInfo, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use hub::{Config, Hub, Mode};
use std::{collections::HashMap, net::SocketAddr, sync::Arc};

fn valid(s: &str, min: usize, max: usize) -> bool {
    s.len() >= min && s.len() <= max && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

async fn root(
    State(hub): State<Arc<Hub>>,
    uri: axum::http::Uri,
    Query(q): Query<HashMap<String, String>>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    ws: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Response {
    let Ok(ws) = ws else {
        if let Some(dir) = &hub.cfg.web_dir {
            if let Ok(b) = tokio::fs::read(std::path::Path::new(dir).join("index.html")).await {
                return ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], b).into_response();
            }
        }
        let (rooms, surv, magic, rift, players) = hub.summary();
        return format!("Blockland server running. Worlds: {rooms} (survival {surv}, magic {magic}, rift {rift}) players: {players}").into_response();
    };
    let rift = uri.path().starts_with("/rift") || !q.contains_key("mode");
    let mode = if q.get("mode").map(|m| m == "magic").unwrap_or(false) { Mode::Magic } else { Mode::Surv };
    let sid = q.get("sid").filter(|s| valid(s, 8, 40)).cloned();
    let world = q.get("world").filter(|s| valid(s, 1, 24)).cloned();
    // behind Render's proxy the peer address is the proxy: use the forwarded client address when present
    let ip = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()).and_then(|v| v.split(',').next()).map(|s| s.trim().to_string()).unwrap_or_else(|| addr.ip().to_string());
    if !hub.conn_open(&ip) { return (StatusCode::SERVICE_UNAVAILABLE, "server busy").into_response(); }
    let req = conn::ConnReq { rift, sid, mode, world, ip: ip.clone() };
    let h = hub.clone();
    ws.max_message_size(if rift { 1024 } else { 2048 }).on_upgrade(move |socket| async move {
        conn::serve(socket, h.clone(), req).await;
        h.conn_close(&ip);
    })
}

async fn stats(State(hub): State<Arc<Hub>>) -> Response {
    use std::sync::atomic::Ordering::Relaxed;
    let (rooms, surv, magic, rift, players) = hub.summary();
    let s = &hub.stats;
    let avg = |i: usize| { let t = s.ticks[i].load(Relaxed).max(1); s.tick_ns[i].load(Relaxed) as f64 / t as f64 / 1000.0 };
    let body = serde_json::json!({
        "uptime_s": hub.started.elapsed().as_secs(), "worlds": rooms, "survival": surv, "magic": magic, "rift": rift, "players": players,
        "connections": s.conns.load(Relaxed), "peak_connections": s.peak_conns.load(Relaxed),
        "avg_step_us": { "blockland": avg(0), "rift": avg(1) },
        "max_step_us": { "blockland": s.max_tick_ns[0].load(Relaxed) / 1000, "rift": s.max_tick_ns[1].load(Relaxed) / 1000 },
        "limits": { "max_rooms": hub.cfg.max_rooms, "max_conns": hub.cfg.max_conns },
    });
    ([(header::CONTENT_TYPE, "application/json"), (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")], body.to_string()).into_response()
}

#[tokio::main]
async fn main() {
    let cfg = Config::from_env();
    let port = cfg.port;
    let web = cfg.web_dir.clone();
    let hub = Hub::new(cfg);
    let mut app = Router::new()
        .route("/", get(root))
        .route("/rift", get(root))
        .route("/rift/", get(root))
        .route("/stats", get(stats))
        .route("/healthz", get(|| async { "ok" }))
        .with_state(hub.clone());
    if let Some(dir) = web {
        println!("Serving website from {dir}");
        app = app.fallback_service(tower_http::services::ServeDir::new(dir)).layer(tower_http::compression::CompressionLayer::new());
    }
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await.expect("cannot bind port");
    println!("Blockland server (Rust) on port {port}");
    let serve = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>());
    tokio::select! {
        r = serve => { if let Err(e) = r { eprintln!("server error: {e}"); } }
        _ = shutdown_signal() => { println!("shutting down"); }
    }
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal");
        tokio::select! { _ = term.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
    }
    #[cfg(not(unix))]
    { let _ = tokio::signal::ctrl_c().await; }
}
