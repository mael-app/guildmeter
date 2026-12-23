//! Runs the real binary against a fake Discord.

use std::time::Duration;

use loadtest::{
    Error, FakeDiscord, Guildmeter,
    payload::{self, CATEGORY, TEXT, THREAD, VOICE},
};
use serde_json::{Value, json};

const BIN: &str = env!("CARGO_BIN_EXE_guildmeter");
const TOKEN: &str = "test-token";
const G: u64 = 1000;
const GENERAL: u64 = 1001;
const LOUNGE: u64 = 1002;
const TOPIC: u64 = 1003;
const ALICE: u64 = 2001;
const BOB: u64 = 2002;

type Test = Result<(), Error>;

fn guild() -> Value {
    let mut guild = payload::guild(
        G,
        "Guild",
        vec![
            payload::channel(G, 1009, CATEGORY, "category", None),
            payload::channel(G, GENERAL, TEXT, "general", Some(1009)),
            payload::channel(G, LOUNGE, VOICE, "Lounge", None),
        ],
    );
    let thread = payload::channel(G, TOPIC, THREAD, "topic", Some(GENERAL));
    guild["threads"] = json!([thread]);
    guild
}

async fn start(guilds: Vec<Value>) -> Result<(FakeDiscord, Guildmeter), Error> {
    let discord = FakeDiscord::start("127.0.0.1:0", TOKEN, guilds).await?;
    let bot = Guildmeter::start(BIN, &discord, TOKEN).await?;
    discord.sessions(1).await?;
    Ok((discord, bot))
}

/// Scrapes once the bot has handled everything sent before this call.
async fn metrics(discord: &FakeDiscord, bot: &Guildmeter) -> Result<String, Error> {
    discord.ping().await?.await?;
    tokio::time::sleep(Duration::from_millis(50)).await;
    bot.metrics().await
}

#[track_caller]
fn assert_line(metrics: &str, line: &str) {
    assert!(
        metrics.lines().any(|l| l == line),
        "missing {line}\n{metrics}"
    );
}

fn channel(metric: &str, channel: u64) -> String {
    format!("guildmeter_{metric}{{guild_id=\"{G}\",channel_id=\"{channel}\"}}")
}

fn active(channel: u64, count: u64) -> String {
    format!(
        "guildmeter_channel_active_members{{guild_id=\"{G}\",channel_id=\"{channel}\",window=\"1h\"}} {count}.0"
    )
}

#[tokio::test]
async fn exposes_every_metric() -> Test {
    let (discord, bot) = start(vec![guild()]).await?;
    discord
        .send("MESSAGE_CREATE", payload::message(G, GENERAL, 1, ALICE))
        .await?;
    discord
        .send("MESSAGE_CREATE", payload::message(G, TOPIC, 2, BOB))
        .await?;
    discord
        .send(
            "MESSAGE_REACTION_ADD",
            payload::reaction(G, GENERAL, 1, BOB),
        )
        .await?;
    discord
        .send("VOICE_STATE_UPDATE", payload::voice(G, Some(LOUNGE), ALICE))
        .await?;
    tokio::time::sleep(Duration::from_millis(1100)).await;

    let m = metrics(&discord, &bot).await?;
    assert_line(&m, &format!("{} 2", channel("messages_total", GENERAL)));
    assert_line(&m, &format!("{} 1", channel("reactions_total", GENERAL)));
    assert_line(
        &m,
        &format!("{} 1.0", channel("voice_connected_members", LOUNGE)),
    );
    assert_line(&m, &active(GENERAL, 2));
    assert_line(&m, &active(LOUNGE, 1));
    assert_line(
        &m,
        "guildmeter_guild_active_members{guild_id=\"1000\",window=\"24h\"} 2.0",
    );
    assert_line(
        &m,
        "guildmeter_guild_info{guild_id=\"1000\",name=\"Guild\"} 1",
    );
    assert_line(
        &m,
        "guildmeter_channel_info{guild_id=\"1000\",channel_id=\"1001\",name=\"general\"} 1",
    );
    assert_line(&m, "guildmeter_gateway_events_total{type=\"message\"} 2");
    assert_line(&m, "guildmeter_shard_connected{shard=\"0\"} 1.0");
    assert_line(
        &m,
        concat!(
            "guildmeter_build_info{version=\"",
            env!("CARGO_PKG_VERSION"),
            "\"} 1"
        ),
    );
    assert!(
        m.contains("guildmeter_shard_latency_seconds{shard=\"0\"} "),
        "{m}"
    );
    assert!(m.ends_with("# EOF\n"));

    let time = channel("voice_seconds_total", LOUNGE);
    let time = m.lines().find_map(|l| l.strip_prefix(&time)).unwrap();
    let time: f64 = time.trim().parse()?;
    assert!((1.0..10.0).contains(&time), "{time}");
    assert!(!m.contains("category"), "{m}");
    assert!(!m.contains(&ALICE.to_string()), "member ID exposed\n{m}");
    Ok(())
}

#[tokio::test]
async fn ignores_bots_webhooks_and_system_messages() -> Test {
    let mut g = guild();
    g["members"] = json!([payload::member(3001, true)]);
    let mut state = payload::voice(G, Some(LOUNGE), 3001);
    state.as_object_mut().unwrap().remove("member");
    g["voice_states"] = json!([state]);
    let (discord, bot) = start(vec![g]).await?;

    let mut from_bot = payload::message(G, GENERAL, 1, 3001);
    from_bot["author"]["bot"] = json!(true);
    let mut from_webhook = payload::message(G, GENERAL, 2, 3002);
    from_webhook["webhook_id"] = json!("3002");
    let mut join = payload::message(G, GENERAL, 3, ALICE);
    join["type"] = json!(7);
    for message in [from_bot, from_webhook, join] {
        discord.send("MESSAGE_CREATE", message).await?;
    }
    let mut reaction = payload::reaction(G, GENERAL, 1, 3001);
    reaction["member"]["user"]["bot"] = json!(true);
    discord.send("MESSAGE_REACTION_ADD", reaction).await?;
    let mut voice = payload::voice(G, Some(LOUNGE), 3003);
    voice["member"]["user"]["bot"] = json!(true);
    discord.send("VOICE_STATE_UPDATE", voice).await?;

    let m = metrics(&discord, &bot).await?;
    assert_line(&m, "guildmeter_gateway_events_total{type=\"message\"} 3");
    assert_line(&m, &format!("{} 0", channel("messages_total", GENERAL)));
    assert_line(&m, &format!("{} 0", channel("reactions_total", GENERAL)));
    assert_line(
        &m,
        &format!("{} 0.0", channel("voice_connected_members", LOUNGE)),
    );
    assert_line(
        &m,
        "guildmeter_guild_active_members{guild_id=\"1000\",window=\"24h\"} 0.0",
    );
    Ok(())
}

/// A leave handled before its join would leave a ghost member connected.
#[tokio::test]
async fn handles_voice_updates_in_order() -> Test {
    let (discord, bot) = start(vec![guild()]).await?;
    // Serialized up front so that events arrive back to back.
    let events: Vec<String> = (0..2000)
        .flat_map(|i| [Some(LOUNGE), None].map(|c| payload::voice(G, c, 5000 + i).to_string()))
        .collect();
    for event in &events {
        discord.send("VOICE_STATE_UPDATE", event).await?;
    }

    let m = metrics(&discord, &bot).await?;
    assert_line(&m, "guildmeter_gateway_events_total{type=\"voice\"} 4000");
    assert_line(
        &m,
        &format!("{} 0.0", channel("voice_connected_members", LOUNGE)),
    );
    Ok(())
}

#[tokio::test]
async fn keeps_counting_after_a_reconnection() -> Test {
    let mut before = guild();
    before["voice_states"] = json!([payload::voice(G, Some(LOUNGE), ALICE)]);
    let (discord, bot) = start(vec![before]).await?;
    discord
        .send("MESSAGE_CREATE", payload::message(G, GENERAL, 1, ALICE))
        .await?;
    let m = metrics(&discord, &bot).await?;
    assert_line(
        &m,
        &format!("{} 1.0", channel("voice_connected_members", LOUNGE)),
    );

    discord.disconnect(true).await?;
    discord.sessions(2).await?;
    discord
        .send("MESSAGE_CREATE", payload::message(G, GENERAL, 2, ALICE))
        .await?;
    let m = metrics(&discord, &bot).await?;
    assert_line(&m, &format!("{} 2", channel("messages_total", GENERAL)));

    // Alice left voice while the bot was away.
    discord.set_guilds(vec![guild()]);
    discord.disconnect(false).await?;
    discord.sessions(3).await?;
    discord
        .send("MESSAGE_CREATE", payload::message(G, GENERAL, 3, ALICE))
        .await?;
    let m = metrics(&discord, &bot).await?;
    assert_line(&m, &format!("{} 3", channel("messages_total", GENERAL)));
    assert_line(
        &m,
        &format!("{} 0.0", channel("voice_connected_members", LOUNGE)),
    );
    assert_line(&m, "guildmeter_shard_connected{shard=\"0\"} 1.0");
    Ok(())
}

#[tokio::test]
async fn forgets_a_removed_guild_but_not_an_unavailable_one() -> Test {
    let (discord, bot) = start(vec![guild()]).await?;
    let id = G.to_string();
    discord
        .send("GUILD_DELETE", json!({"id": id, "unavailable": true}))
        .await?;
    let m = metrics(&discord, &bot).await?;
    assert!(m.contains("guild_id=\"1000\""), "{m}");

    discord.send("GUILD_DELETE", json!({"id": id})).await?;
    let m = metrics(&discord, &bot).await?;
    assert!(!m.contains("guild_id=\"1000\""), "{m}");
    Ok(())
}

#[tokio::test]
async fn follows_channel_and_guild_changes() -> Test {
    let (discord, bot) = start(vec![guild()]).await?;
    let new = |id, name| payload::channel(G, id, TEXT, name, None);
    discord.send("CHANNEL_CREATE", new(1010, "old")).await?;
    discord.send("CHANNEL_UPDATE", new(1010, "new")).await?;
    discord
        .send("CHANNEL_DELETE", new(GENERAL, "general"))
        .await?;
    let thread = payload::channel(G, 1011, THREAD, "help", Some(1010));
    discord.send("THREAD_CREATE", thread).await?;
    discord
        .send("MESSAGE_CREATE", payload::message(G, 1011, 1, ALICE))
        .await?;

    let m = metrics(&discord, &bot).await?;
    assert_line(&m, &format!("{} 1", channel("messages_total", 1010)));
    assert!(m.contains("channel_id=\"1010\",name=\"new\""), "{m}");
    assert!(!m.contains("channel_id=\"1001\""), "{m}");
    Ok(())
}

/// Discord sends voice activity of channels the bot cannot view, without their names.
#[tokio::test]
async fn tells_hidden_channels_apart() -> Test {
    let hidden = |id| payload::channel(G, id, VOICE, "___hidden___", None);
    let channels = vec![hidden(987_651_111), hidden(987_652_222)];
    let (discord, bot) = start(vec![payload::guild(G, "Guild", channels)]).await?;
    let m = metrics(&discord, &bot).await?;
    assert!(
        m.contains("channel_id=\"987651111\",name=\"Hidden channel 1111\""),
        "{m}"
    );
    assert!(
        m.contains("channel_id=\"987652222\",name=\"Hidden channel 2222\""),
        "{m}"
    );
    Ok(())
}

#[tokio::test]
async fn escapes_names() -> Test {
    let name = "a \"quoted\" \\ name\n🎉";
    let (discord, bot) = start(vec![payload::guild(G, name, vec![])]).await?;
    let m = metrics(&discord, &bot).await?;
    assert_line(
        &m,
        r#"guildmeter_guild_info{guild_id="1000",name="a \"quoted\" \\ name\n🎉"} 1"#,
    );
    Ok(())
}

#[tokio::test]
async fn accepts_a_token_with_surrounding_whitespace() -> Test {
    let discord = FakeDiscord::start("127.0.0.1:0", TOKEN, vec![]).await?;
    let _bot = Guildmeter::start(BIN, &discord, " test-token\n").await?;
    discord.sessions(1).await?;
    Ok(())
}

#[tokio::test]
async fn stops_when_the_token_is_missing_or_rejected() -> Test {
    let discord = FakeDiscord::start("127.0.0.1:0", TOKEN, vec![]).await?;
    for (token, expected) in [
        ("", "DISCORD_TOKEN is not set"),
        ("wrong", "rejected DISCORD_TOKEN"),
    ] {
        let exit = Guildmeter::run_to_exit(BIN, &discord, token);
        let output = tokio::time::timeout(Duration::from_secs(10), exit).await??;
        let stderr = String::from_utf8(output.stderr)?;
        assert!(!output.status.success());
        assert!(stderr.contains(expected), "{stderr}");
        assert!(!stderr.contains("wrong"), "token leaked: {stderr}");
    }
    Ok(())
}
