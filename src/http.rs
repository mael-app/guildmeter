use std::sync::Arc;

use axum::{
    Router,
    extract::State,
    http::{StatusCode, header::CONTENT_TYPE},
    response::{IntoResponse, Response},
    routing::get,
};
use prometheus_client::{encoding::text::encode, registry::Registry};
use serenity::all::ShardManager;

use crate::{
    discord::{self, Shard},
    metrics::SharedShards,
};

const OPENMETRICS: &str = "application/openmetrics-text; version=1.0.0; charset=utf-8";

pub struct App {
    pub registry: Registry,
    pub shards: SharedShards,
    pub manager: Arc<ShardManager>,
}

pub fn router(app: App) -> Router {
    Router::new()
        // Stays healthy during a Discord outage: a restart would lose the active members.
        .route("/healthz", get(|| async { "ok" }))
        .route("/metrics", get(metrics))
        .with_state(Arc::new(app))
}

async fn metrics(State(app): State<Arc<App>>) -> Response {
    let current = discord::shards(&app.manager).await;
    {
        let mut shards = app.shards.lock().unwrap();
        shards
            .values_mut()
            .for_each(|shard| *shard = Shard::default());
        shards.extend(current);
    }

    let mut body = String::new();
    match encode(&mut body, &app.registry) {
        Ok(()) => ([(CONTENT_TYPE, OPENMETRICS)], body).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
