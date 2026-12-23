//! Connects to Discord and feeds its events to the [`State`].

use std::{
    collections::HashSet,
    error::Error,
    sync::{Arc, Mutex},
    time::Instant,
};

use serenity::{
    Client, Error as SerenityError,
    all::{
        ChannelType, ClientBuilder, ConnectionStage, Context, Event, GatewayError, GatewayIntents,
        GuildChannel, HttpBuilder, Member, Message, MessageType, RawEventHandler, ShardManager,
        VoiceState,
    },
    async_trait,
    http::{HttpError, StatusCode},
    model::guild::Guild,
};

use crate::state::{ChannelMeta, GuildSnapshot, State};

/// Name Discord gives to channels the bot cannot view.
const HIDDEN: &str = "___hidden___";

const REJECTED: &str = "Discord rejected DISCORD_TOKEN: check the bot token";

/// Number of gateway events received, by type.
#[derive(Clone, Debug, Default)]
pub struct EventCounts {
    pub message: u64,
    pub reaction: u64,
    pub voice: u64,
    pub guild: u64,
    pub other: u64,
}

#[derive(Debug, Default)]
pub struct Activity {
    pub state: State,
    pub events: EventCounts,
}

pub type SharedActivity = Arc<Mutex<Activity>>;

struct Handler(SharedActivity);

// Serenity spawns one task per event. They run in order because the runtime has a
// single thread and `raw_event` never awaits: keep both true.
#[async_trait]
impl RawEventHandler for Handler {
    async fn raw_event(&self, _: Context, event: Event) {
        self.0.lock().unwrap().apply(event, Instant::now());
    }
}

pub async fn connect(
    token: &str,
    proxy: Option<String>,
    activity: SharedActivity,
) -> Result<Client, Box<dyn Error>> {
    let mut http = HttpBuilder::new(token);
    if let Some(proxy) = proxy {
        // Serenity ignores the proxy while its rate limiter is enabled.
        http = http.proxy(proxy).ratelimiter_disabled(true);
    }
    let intents = GatewayIntents::GUILDS
        | GatewayIntents::GUILD_MESSAGES
        | GatewayIntents::GUILD_MESSAGE_REACTIONS
        | GatewayIntents::GUILD_VOICE_STATES;
    Ok(ClientBuilder::new_with_http(http.build(), intents)
        .raw_event_handler(Handler(activity))
        .await?)
}

/// Runs until the connection fails for good.
pub async fn run(client: &mut Client) -> Box<dyn Error> {
    match client.start_autosharded().await {
        Ok(()) => "the Discord connection stopped".into(),
        Err(SerenityError::Gateway(GatewayError::InvalidAuthentication)) => REJECTED.into(),
        Err(SerenityError::Http(HttpError::UnsuccessfulRequest(response)))
            if response.status_code == StatusCode::UNAUTHORIZED =>
        {
            REJECTED.into()
        }
        Err(error) => format!("cannot connect to Discord: {error}").into(),
    }
}

/// State of a gateway connection.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shard {
    pub connected: bool,
    pub latency: Option<f64>,
}

pub async fn shards(manager: &ShardManager) -> Vec<(u32, Shard)> {
    let runners = manager.runners.lock().await;
    runners
        .iter()
        .map(|(id, runner)| {
            let shard = Shard {
                connected: runner.stage == ConnectionStage::Connected,
                latency: runner.latency.map(|latency| latency.as_secs_f64()),
            };
            (id.0, shard)
        })
        .collect()
}

impl Activity {
    fn apply(&mut self, event: Event, now: Instant) {
        let Self { state, events } = self;
        match event {
            Event::MessageCreate(event) => {
                events.message += 1;
                let message = event.message;
                if let Some(guild) = message.guild_id
                    && is_human_message(&message)
                {
                    let (channel, author) = (message.channel_id, message.author.id);
                    state.message(guild.get(), channel.get(), author.get(), now);
                }
            }
            Event::ReactionAdd(event) => {
                events.reaction += 1;
                let reaction = event.reaction;
                if let (Some(guild), Some(user)) = (reaction.guild_id, reaction.user_id)
                    && !is_bot(reaction.member.as_ref())
                {
                    state.reaction(guild.get(), reaction.channel_id.get(), user.get(), now);
                }
            }
            Event::VoiceStateUpdate(event) => {
                events.voice += 1;
                let voice = event.voice_state;
                if let Some(guild) = voice.guild_id
                    && !is_bot(voice.member.as_ref())
                {
                    let channel = voice.channel_id.map(|channel| channel.get());
                    state.voice(guild.get(), voice.user_id.get(), channel, now);
                }
            }
            Event::GuildCreate(event) => {
                events.guild += 1;
                state.sync_guild(event.guild.id.get(), snapshot(event.guild), now);
            }
            Event::GuildUpdate(event) => {
                events.guild += 1;
                state.rename_guild(event.guild.id.get(), event.guild.name);
            }
            Event::GuildDelete(event) => {
                events.guild += 1;
                // An unavailable server is a Discord outage, not a removal.
                if !event.guild.unavailable {
                    state.remove_guild(event.guild.id.get());
                }
            }
            Event::ChannelCreate(event) => {
                events.guild += 1;
                upsert_channel(state, event.channel);
            }
            Event::ChannelUpdate(event) => {
                events.guild += 1;
                upsert_channel(state, event.channel);
            }
            Event::ChannelDelete(event) => {
                events.guild += 1;
                state.remove_channel(event.channel.guild_id.get(), event.channel.id.get());
            }
            Event::ThreadCreate(event) => {
                events.guild += 1;
                upsert_thread(state, &event.thread);
            }
            Event::ThreadUpdate(event) => {
                events.guild += 1;
                upsert_thread(state, &event.thread);
            }
            Event::ThreadListSync(event) => {
                events.guild += 1;
                for thread in &event.threads {
                    if let Some(parent) = thread.parent_id {
                        state.upsert_thread(event.guild_id.get(), thread.id.get(), parent.get());
                    }
                }
            }
            Event::ThreadDelete(event) => {
                events.guild += 1;
                state.remove_thread(event.thread.guild_id.get(), event.thread.id.get());
            }
            _ => events.other += 1,
        }
    }
}

/// Excludes bots, webhooks, and messages Discord writes itself (joins, boosts, pins).
fn is_human_message(message: &Message) -> bool {
    !message.author.bot
        && message.webhook_id.is_none()
        && matches!(
            message.kind,
            MessageType::Regular | MessageType::InlineReply
        )
}

fn is_bot(member: Option<&Member>) -> bool {
    member.is_some_and(|member| member.user.bot)
}

fn upsert_channel(state: &mut State, channel: GuildChannel) {
    let guild = channel.guild_id.get();
    if let Some((id, meta)) = channel_meta(channel) {
        state.upsert_channel(guild, id, meta);
    }
}

fn upsert_thread(state: &mut State, thread: &GuildChannel) {
    if let Some(parent) = thread.parent_id {
        state.upsert_thread(thread.guild_id.get(), thread.id.get(), parent.get());
    }
}

/// Returns `None` for categories, which hold no activity.
fn channel_meta(channel: GuildChannel) -> Option<(u64, ChannelMeta)> {
    if channel.kind == ChannelType::Category {
        return None;
    }
    let voice = matches!(channel.kind, ChannelType::Voice | ChannelType::Stage);
    let id = channel.id.get();
    let name = if channel.name == HIDDEN {
        format!("Hidden channel {:04}", id % 10_000)
    } else {
        channel.name
    };
    Some((id, ChannelMeta { name, voice }))
}

fn snapshot(guild: Guild) -> GuildSnapshot {
    // Without the members intent, Discord still sends the members connected to voice.
    let bots: HashSet<_> = guild
        .members
        .values()
        .filter(|member| member.user.bot)
        .map(|member| member.user.id)
        .collect();
    let voice = |state: VoiceState| {
        let human = !bots.contains(&state.user_id) && !is_bot(state.member.as_ref());
        let channel = state.channel_id.filter(|_| human)?;
        Some((state.user_id.get(), channel.get()))
    };
    GuildSnapshot {
        voice: guild.voice_states.into_values().filter_map(voice).collect(),
        threads: guild
            .threads
            .iter()
            .filter_map(|thread| Some((thread.id.get(), thread.parent_id?.get())))
            .collect(),
        channels: guild
            .channels
            .into_values()
            .filter_map(channel_meta)
            .collect(),
        name: guild.name,
    }
}
