mod discord;
mod http;
mod metrics;
mod state;

use std::{env, error::Error, process::ExitCode, sync::Arc, time::Duration};

use tokio::{
    net::TcpListener,
    signal::unix::{SignalKind, signal},
    time::{Instant, MissedTickBehavior, interval},
};

use crate::{discord::SharedActivity, metrics::SharedShards};

const DEFAULT_LISTEN_ADDR: &str = "0.0.0.0:9090";
const PURGE_INTERVAL: Duration = Duration::from_secs(60);

// Discord events must be handled in order, see `discord::Handler`.
#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn Error>> {
    let token = env::var("DISCORD_TOKEN").unwrap_or_default();
    let token = token.trim();
    if token.is_empty() {
        return Err("DISCORD_TOKEN is not set".into());
    }
    let proxy = env::var("GUILDMETER_DISCORD_PROXY").ok();
    let addr = env::var("GUILDMETER_LISTEN_ADDR").unwrap_or_else(|_| DEFAULT_LISTEN_ADDR.into());

    let listener = TcpListener::bind(&addr)
        .await
        .map_err(|e| format!("cannot listen on {addr}: {e}"))?;
    let mut sigterm = signal(SignalKind::terminate())?;

    let activity = SharedActivity::default();
    let shards = SharedShards::default();
    let mut client = discord::connect(token, proxy, activity.clone()).await?;
    let app = http::router(http::App {
        registry: metrics::registry(activity.clone(), shards.clone()),
        shards,
        manager: Arc::clone(&client.shard_manager),
    });

    println!("listening on {}", listener.local_addr()?);
    tokio::select! {
        result = async { axum::serve(listener, app).await } => Ok(result?),
        error = discord::run(&mut client) => Err(error),
        () = purge(activity) => Ok(()),
        _ = sigterm.recv() => Ok(()),
        _ = tokio::signal::ctrl_c() => Ok(()),
    }
}

async fn purge(activity: SharedActivity) {
    let mut timer = interval(PURGE_INTERVAL);
    timer.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        timer.tick().await;
        let now = Instant::now().into_std();
        activity.lock().unwrap().state.purge(now);
    }
}
