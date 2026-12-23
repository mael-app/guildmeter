use std::{
    collections::HashMap,
    fmt::Display,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{
        State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use futures_util::{FutureExt, SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::{
    net::TcpListener,
    sync::{mpsc, oneshot, watch},
    time::timeout,
};

use crate::Error;

/// Events waiting to be written. Small, so that a slow bot slows the sender down.
const QUEUE: usize = 256;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const SESSION: &str = "fake-session";

/// A Discord API and gateway serving a single shard.
pub struct FakeDiscord {
    addr: SocketAddr,
    shared: Arc<Shared>,
}

struct Shared {
    token: String,
    guilds: Mutex<Vec<Value>>,
    link: Mutex<Link>,
    /// Number of sessions opened or resumed so far.
    sessions: watch::Sender<u64>,
    pings: Mutex<HashMap<u64, (Instant, oneshot::Sender<Duration>)>>,
}

#[derive(Default)]
struct Link {
    out: Option<mpsc::Sender<Out>>,
    seq: u64,
    next_ping: u64,
    resumable: bool,
}

enum Out {
    Text(String),
    Ping(u64),
    Drop,
}

impl FakeDiscord {
    /// Accepts bots using `token`, and describes `guilds` to them.
    pub async fn start(addr: &str, token: &str, guilds: Vec<Value>) -> Result<Self, Error> {
        let listener = TcpListener::bind(addr).await?;
        let addr = listener.local_addr()?;
        let shared = Arc::new(Shared {
            token: format!("Bot {token}"),
            guilds: Mutex::new(guilds),
            link: Mutex::default(),
            sessions: watch::Sender::new(0),
            pings: Mutex::default(),
        });
        let app = Router::new()
            .route("/api/v10/gateway", get(gateway))
            .route("/api/v10/gateway/bot", get(gateway))
            .route("/", get(upgrade))
            .with_state(shared.clone());
        tokio::spawn(async move { axum::serve(listener, app).await });
        Ok(Self { addr, shared })
    }

    /// Base URL to use in place of `https://discord.com`.
    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// Waits until the bot has opened or resumed `count` sessions in total.
    pub async fn sessions(&self, count: u64) -> Result<(), Error> {
        let mut sessions = self.shared.sessions.subscribe();
        timeout(CONNECT_TIMEOUT, sessions.wait_for(|n| *n >= count))
            .await
            .map_err(|_| "the bot did not connect")??;
        Ok(())
    }

    /// Changes the servers described to the bot when it next identifies.
    pub fn set_guilds(&self, guilds: Vec<Value>) {
        *self.shared.guilds.lock().unwrap() = guilds;
    }

    /// Sends an event. `data` must display as JSON. Waits when the bot falls behind.
    pub async fn send(&self, kind: &str, data: impl Display) -> Result<(), Error> {
        let (out, seq) = {
            let mut link = self.shared.link.lock().unwrap();
            link.seq += 1;
            (link.out.clone(), link.seq)
        };
        let text = event(kind, seq, data);
        out.ok_or("no bot connected")?.send(Out::Text(text)).await?;
        Ok(())
    }

    /// Resolves to the time the bot took to read everything sent so far.
    pub async fn ping(&self) -> Result<oneshot::Receiver<Duration>, Error> {
        let (tx, rx) = oneshot::channel();
        let (out, id) = {
            let mut link = self.shared.link.lock().unwrap();
            link.next_ping += 1;
            (link.out.clone(), link.next_ping)
        };
        let sent = (Instant::now(), tx);
        self.shared.pings.lock().unwrap().insert(id, sent);
        out.ok_or("no bot connected")?.send(Out::Ping(id)).await?;
        Ok(rx)
    }

    /// Cuts the connection. The bot may resume its session only if `resumable`.
    pub async fn disconnect(&self, resumable: bool) -> Result<(), Error> {
        let out = {
            let mut link = self.shared.link.lock().unwrap();
            link.resumable = resumable;
            link.out.take()
        };
        out.ok_or("no bot connected")?.send(Out::Drop).await?;
        Ok(())
    }
}

fn event(kind: &str, seq: u64, data: impl Display) -> String {
    format!(r#"{{"op":0,"t":"{kind}","s":{seq},"d":{data}}}"#)
}

async fn gateway(State(shared): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    let header = |name| headers.get(name).and_then(|value| value.to_str().ok());
    if header(header::AUTHORIZATION) != Some(&shared.token) {
        let body = json!({"message": "401: Unauthorized", "code": 0});
        return (StatusCode::UNAUTHORIZED, Json(body)).into_response();
    }
    let host = header(header::HOST).unwrap_or_default();
    Json(json!({
        "url": format!("ws://{host}"), "shards": 1,
        "session_start_limit": {
            "total": 1000, "remaining": 1000, "reset_after": 0, "max_concurrency": 1,
        },
    }))
    .into_response()
}

async fn upgrade(State(shared): State<Arc<Shared>>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(|socket| async move {
        // An error only means that the bot hung up.
        let _ = serve(socket, shared).await;
    })
}

async fn serve(socket: WebSocket, shared: Arc<Shared>) -> Result<(), Error> {
    let (mut sink, mut stream) = socket.split();
    let hello = json!({"op": 10, "d": {"heartbeat_interval": 1000}});
    sink.send(Message::text(hello.to_string())).await?;

    let (tx, mut rx) = mpsc::channel(QUEUE);
    let read = async {
        while let Some(message) = stream.next().await {
            match message? {
                Message::Text(text) => {
                    let message: Value = serde_json::from_str(&text)?;
                    match message["op"].as_u64() {
                        Some(1) => tx.send(Out::Text(json!({"op": 11}).to_string())).await?,
                        Some(2) => identify(&shared, &tx).await?,
                        Some(6) => resume(&shared, &tx).await?,
                        _ => {}
                    }
                }
                Message::Pong(id) => {
                    let id = u64::from_be_bytes(id.as_ref().try_into()?);
                    let ping = shared.pings.lock().unwrap().remove(&id);
                    if let Some((sent, reply)) = ping {
                        let _ = reply.send(sent.elapsed());
                    }
                }
                _ => {}
            }
        }
        Ok::<_, Error>(())
    };
    let write = async {
        while let Some(out) = rx.recv().await {
            let mut next = Some(out);
            while let Some(out) = next {
                match out {
                    Out::Text(text) => sink.feed(Message::text(text)).await?,
                    Out::Ping(id) => {
                        let id = Bytes::copy_from_slice(&id.to_be_bytes());
                        sink.feed(Message::Ping(id)).await?;
                    }
                    Out::Drop => return Ok(()),
                }
                next = rx.recv().now_or_never().flatten();
            }
            sink.flush().await?;
        }
        Ok::<_, Error>(())
    };
    tokio::select! { result = read => result, result = write => result }
}

async fn identify(shared: &Shared, tx: &mpsc::Sender<Out>) -> Result<(), Error> {
    let guilds = shared.guilds.lock().unwrap().clone();
    let unavailable: Vec<_> = guilds
        .iter()
        .map(|guild| json!({"id": guild["id"], "unavailable": true}))
        .collect();
    let ready = json!({
        "v": 10, "session_id": SESSION, "resume_gateway_url": "ws://unused.invalid",
        "guilds": unavailable, "shard": [0, 1], "application": {"id": "1", "flags": 0},
        "user": {
            "id": "1", "username": "guildmeter", "discriminator": "0", "avatar": null,
            "bot": true, "verified": true, "mfa_enabled": false, "email": null, "flags": 0,
        },
    });
    let mut seq = 1;
    tx.send(Out::Text(event("READY", seq, ready))).await?;
    for guild in guilds {
        seq += 1;
        tx.send(Out::Text(event("GUILD_CREATE", seq, guild)))
            .await?;
    }
    open(shared, tx, seq);
    Ok(())
}

async fn resume(shared: &Shared, tx: &mpsc::Sender<Out>) -> Result<(), Error> {
    let seq = {
        let mut link = shared.link.lock().unwrap();
        link.seq += 1;
        link.resumable.then_some(link.seq)
    };
    let Some(seq) = seq else {
        let invalid = json!({"op": 9, "d": false}).to_string();
        tx.send(Out::Text(invalid)).await?;
        return Ok(());
    };
    tx.send(Out::Text(event("RESUMED", seq, json!({"_trace": []}))))
        .await?;
    open(shared, tx, seq);
    Ok(())
}

fn open(shared: &Shared, tx: &mpsc::Sender<Out>, seq: u64) {
    let mut link = shared.link.lock().unwrap();
    link.seq = seq;
    link.out = Some(tx.clone());
    drop(link);
    shared.sessions.send_modify(|n| *n += 1);
}
