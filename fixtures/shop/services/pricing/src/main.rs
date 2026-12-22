mod pricing;

use axum::{
    Json, Router,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
struct QuoteRequest {
    quantity: u32,
}

#[derive(Serialize)]
struct QuoteResponse {
    total_cents: u64,
}

async fn quote(Json(request): Json<QuoteRequest>) -> Json<QuoteResponse> {
    Json(QuoteResponse {
        total_cents: pricing::total_cents(request.quantity),
    })
}

async fn health() -> &'static str {
    "ok"
}

#[tokio::main]
async fn main() {
    let port = std::env::var("PORT").unwrap_or_else(|_| "8102".into());
    let app = Router::new()
        .route("/quote", post(quote))
        .route("/health", get(health));
    let listener = tokio::net::TcpListener::bind(format!("127.0.0.1:{port}"))
        .await
        .expect("bind pricing port");
    axum::serve(listener, app).await.expect("serve pricing");
}
