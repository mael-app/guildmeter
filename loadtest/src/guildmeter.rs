use std::{
    ffi::OsStr,
    process::{Output, Stdio},
};

use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    process::{Child, Command},
};

use crate::{Error, FakeDiscord};

/// A running Guildmeter process, stopped when dropped.
pub struct Guildmeter {
    child: Child,
    addr: String,
}

impl Guildmeter {
    pub async fn start(
        binary: impl AsRef<OsStr>,
        discord: &FakeDiscord,
        token: &str,
    ) -> Result<Self, Error> {
        let mut child = command(binary, discord, token)
            .stdout(Stdio::piped())
            .spawn()?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let mut lines = BufReader::new(stdout).lines();
        let line = lines.next_line().await?.ok_or("Guildmeter did not start")?;
        let addr = line
            .strip_prefix("listening on ")
            .ok_or("unexpected output")?;
        let addr = addr.to_owned();
        Ok(Self { child, addr })
    }

    /// Runs Guildmeter until it exits by itself.
    pub async fn run_to_exit(
        binary: impl AsRef<OsStr>,
        discord: &FakeDiscord,
        token: &str,
    ) -> Result<Output, Error> {
        Ok(command(binary, discord, token).output().await?)
    }

    pub fn pid(&self) -> Option<u32> {
        self.child.id()
    }

    pub async fn metrics(&self) -> Result<String, Error> {
        scrape(&self.addr).await
    }
}

fn command(binary: impl AsRef<OsStr>, discord: &FakeDiscord, token: &str) -> Command {
    let mut command = Command::new(binary);
    command
        .env("DISCORD_TOKEN", token)
        .env("GUILDMETER_DISCORD_PROXY", discord.url())
        .env("GUILDMETER_LISTEN_ADDR", "127.0.0.1:0")
        .kill_on_drop(true);
    command
}

/// Fetches `/metrics` from `addr`.
pub async fn scrape(addr: &str) -> Result<String, Error> {
    let mut stream = TcpStream::connect(addr).await?;
    let request = format!("GET /metrics HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await?;
    let mut response = String::new();
    stream.read_to_string(&mut response).await?;
    let (head, body) = response.split_once("\r\n\r\n").ok_or("invalid response")?;
    if !head.starts_with("HTTP/1.1 200") {
        return Err(format!("scrape failed: {head}").into());
    }
    Ok(body.to_owned())
}
