mod http;
mod metrics;

use std::{env, error::Error, sync::Arc};

use tokio::{
    net::TcpListener,
    signal::unix::{SignalKind, signal},
};

const DEFAULT_LISTEN_ADDR: &str = "0.0.0.0:9090";

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let addr = env::var("GUILDMETER_LISTEN_ADDR").unwrap_or_else(|_| DEFAULT_LISTEN_ADDR.into());
    let listener = TcpListener::bind(&addr)
        .await
        .map_err(|e| format!("cannot listen on {addr}: {e}"))?;
    let mut sigterm = signal(SignalKind::terminate())?;

    println!("listening on {}", listener.local_addr()?);
    axum::serve(listener, http::router(Arc::new(metrics::registry())))
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = sigterm.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
        })
        .await?;
    Ok(())
}
