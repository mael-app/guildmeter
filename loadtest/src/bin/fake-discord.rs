use std::{env, time::Duration};

use loadtest::{Error, FakeDiscord, demo::Demo};

#[tokio::main]
async fn main() -> Result<(), Error> {
    let addr = env::args().nth(1).ok_or("usage: fake-discord <address>")?;
    let mut demo = Demo::new(1);
    let discord = FakeDiscord::start(&addr, "fake-token", vec![demo.guild()]).await?;
    println!("listening on {}", discord.url());

    while discord.sessions(1).await.is_err() {}
    loop {
        for (kind, data) in demo.tick() {
            // Fails while the bot is reconnecting.
            let _ = discord.send(kind, data).await;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}
