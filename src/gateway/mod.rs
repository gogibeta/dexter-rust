use crate::agent::run_agent_query;
use crate::config::DexterConfig;
use anyhow::Result;
use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Clone)]
struct GatewayState {
    model: String,
    allow_list: Vec<String>,
}

#[derive(Deserialize)]
struct InboundMessage {
    sender: String,
    text: String,
    #[serde(default)]
    is_group: bool,
}

#[derive(Serialize)]
struct OutboundMessage {
    ok: bool,
    reply: String,
    iterations: usize,
}

pub fn is_sender_allowed(sender: &str, allow_list: &[String]) -> bool {
    if allow_list.is_empty() {
        return true;
    }
    allow_list.iter().any(|a| a == "*" || a.eq_ignore_ascii_case(sender))
}

pub fn mentions_dexter(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("@dexter") || lower.starts_with("dexter ") || lower.starts_with("dexter,")
}

async fn health() -> Json<Value> {
    Json(json!({ "status": "ok", "service": "dexter-gateway", "version": env!("CARGO_PKG_VERSION") }))
}

async fn inbound(
    State(st): State<Arc<GatewayState>>,
    Json(msg): Json<InboundMessage>,
) -> (StatusCode, Json<OutboundMessage>) {
    if !is_sender_allowed(&msg.sender, &st.allow_list) {
        return (
            StatusCode::FORBIDDEN,
            Json(OutboundMessage { ok: false, reply: "Sender not allowed".into(), iterations: 0 }),
        );
    }
    if msg.is_group && !mentions_dexter(&msg.text) {
        return (
            StatusCode::OK,
            Json(OutboundMessage { ok: true, reply: String::new(), iterations: 0 }),
        );
    }
    match run_agent_query(&msg.text, &st.model, 10, false).await {
        Ok(res) => (
            StatusCode::OK,
            Json(OutboundMessage { ok: true, reply: res.answer, iterations: res.iterations }),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(OutboundMessage { ok: false, reply: e.to_string(), iterations: 0 }),
        ),
    }
}

pub async fn start_gateway(port: u16, allow_list: Vec<String>) -> Result<()> {
    let cfg = DexterConfig::load();
    let state = Arc::new(GatewayState {
        model: cfg.model,
        allow_list,
    });
    let app = Router::new()
        .route("/health", get(health))
        .route("/webhook", post(inbound))
        .with_state(state);
    let addr = format!("127.0.0.1:{}", port);
    eprintln!("Dexter Gateway listening on http://{}", addr);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
