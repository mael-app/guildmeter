//! Stands in for Discord in CI: one server where a member keeps writing.

use std::{env, time::Duration};

use loadtest::{
    Error, FakeDiscord,
    payload::{self, TEXT},
};

const GUILD: u64 = 1000;
const CHANNEL: u64 = 1001;
const MEMBER: u64 = 2001;

#[tokio::main]
async fn main() -> Result<(), Error> {
    let addr = env::args().nth(1).ok_or("usage: fake-discord <address>")?;
    let channel = payload::channel(GUILD, CHANNEL, TEXT, "general", None);
    let guild = payload::guild(GUILD, "Guild", vec![channel]);
    let discord = FakeDiscord::start(&addr, "fake-token", vec![guild]).await?;
    println!("listening on {}", discord.url());

    for id in 1..=u64::MAX {
        // Fails while no bot is connected, which is expected.
        let message = payload::message(GUILD, CHANNEL, id, MEMBER);
        let _ = discord.send("MESSAGE_CREATE", message).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Ok(())
}
