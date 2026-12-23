//! Stands in for Discord: servers with steady activity, for CI and to try the dashboards.

use std::{env, time::Duration};

use loadtest::{Error, FakeDiscord, scenario::Scenario};

#[tokio::main]
async fn main() -> Result<(), Error> {
    let addr = env::args().nth(1).ok_or("usage: fake-discord <address>")?;
    let mut scenario = Scenario::new(1);
    let discord = FakeDiscord::start(&addr, "fake-token", scenario.guilds()).await?;
    println!("listening on {}", discord.url());

    loop {
        let (kind, data) = scenario.next_event();
        // Fails while no bot is connected, which is expected.
        let _ = discord.send(kind, data).await;
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
