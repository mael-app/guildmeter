//! Everything Guildmeter knows about Discord, and the rules for counting it.
//!
//! Nothing here reads the clock or the network: callers pass the current time.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

type Id = u64;

#[derive(Debug, Default)]
pub struct State {
    guilds: HashMap<Id, Guild>,
}

/// A server as Discord describes it when the bot connects.
#[derive(Debug, Default)]
pub struct GuildSnapshot {
    pub name: String,
    pub channels: Vec<(Id, ChannelMeta)>,
    /// Thread and parent channel.
    pub threads: Vec<(Id, Id)>,
    /// Member and voice channel, without bots.
    pub voice: Vec<(Id, Id)>,
}

#[derive(Clone, Debug)]
pub struct ChannelMeta {
    pub name: String,
    pub voice: bool,
}

#[derive(Debug, Default)]
pub struct Guild {
    name: Option<String>,
    channels: HashMap<Id, Channel>,
    threads: HashMap<Id, Id>,
    voice: HashMap<Id, Session>,
    activity: Activity,
}

#[derive(Debug, Default)]
struct Channel {
    /// Unknown until Discord announces the channel.
    meta: Option<ChannelMeta>,
    messages: u64,
    reactions: u64,
    /// Time spent by members who have since left.
    voice_time: Duration,
    activity: Activity,
}

#[derive(Debug)]
struct Session {
    channel: Id,
    since: Instant,
}

/// Figures for one channel at a given time.
#[derive(Debug, PartialEq)]
pub struct ChannelStats<'a> {
    pub id: Id,
    pub name: Option<&'a str>,
    pub messages: u64,
    pub reactions: u64,
    pub active: Active,
    /// `None` for a channel nobody can connect to.
    pub voice: Option<VoiceStats>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VoiceStats {
    pub connected: u64,
    pub time: Duration,
}

/// Distinct members seen within each window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Active {
    pub hour: u64,
    pub day: u64,
}

/// When each member was last active.
#[derive(Debug, Default)]
struct Activity(HashMap<Id, Instant>);

impl Activity {
    fn touch(&mut self, member: Id, now: Instant) {
        self.0.insert(member, now);
    }

    fn count(&self, now: Instant) -> Active {
        let mut active = Active::default();
        for seen in self.0.values() {
            let age = now.duration_since(*seen);
            active.hour += u64::from(age < HOUR);
            active.day += u64::from(age < DAY);
        }
        active
    }

    fn purge(&mut self, now: Instant) {
        self.0.retain(|_, seen| now.duration_since(*seen) < DAY);
        if self.0.capacity() > 4 * self.0.len() {
            self.0.shrink_to_fit();
        }
    }
}

impl State {
    pub fn guilds(&self) -> impl Iterator<Item = (Id, &Guild)> {
        self.guilds.iter().map(|(id, guild)| (*id, guild))
    }

    /// Applies a full description of a server. Counters of channels that still exist
    /// are kept, because Discord sends this again after a reconnection.
    pub fn sync_guild(&mut self, id: Id, snapshot: GuildSnapshot, now: Instant) {
        let guild = self.guilds.entry(id).or_default();
        guild.name = Some(snapshot.name);
        guild.threads = snapshot.threads.into_iter().collect();

        let voice: HashMap<Id, Id> = snapshot.voice.into_iter().collect();
        let gone: Vec<Id> = guild
            .voice
            .keys()
            .filter(|member| !voice.contains_key(member))
            .copied()
            .collect();
        for member in gone {
            guild.set_voice(member, None, now);
        }

        let mut channels: HashMap<Id, ChannelMeta> = snapshot.channels.into_iter().collect();
        guild.channels.retain(|id, _| channels.contains_key(id));
        for (id, meta) in channels.drain() {
            guild.channels.entry(id).or_default().meta = Some(meta);
        }

        for (member, channel) in voice {
            guild.set_voice(member, Some(channel), now);
        }
    }

    pub fn rename_guild(&mut self, id: Id, name: String) {
        if let Some(guild) = self.guilds.get_mut(&id) {
            guild.name = Some(name);
        }
    }

    pub fn remove_guild(&mut self, id: Id) {
        self.guilds.remove(&id);
    }

    pub fn upsert_channel(&mut self, guild: Id, id: Id, meta: ChannelMeta) {
        let guild = self.guilds.entry(guild).or_default();
        guild.channels.entry(id).or_default().meta = Some(meta);
    }

    pub fn remove_channel(&mut self, guild: Id, id: Id) {
        if let Some(guild) = self.guilds.get_mut(&guild) {
            guild.channels.remove(&id);
            guild.threads.retain(|_, parent| *parent != id);
            guild.voice.retain(|_, session| session.channel != id);
        }
    }

    pub fn upsert_thread(&mut self, guild: Id, id: Id, parent: Id) {
        let guild = self.guilds.entry(guild).or_default();
        guild.threads.insert(id, parent);
    }

    pub fn remove_thread(&mut self, guild: Id, id: Id) {
        if let Some(guild) = self.guilds.get_mut(&guild) {
            guild.threads.remove(&id);
        }
    }

    pub fn message(&mut self, guild: Id, channel: Id, member: Id, now: Instant) {
        self.active_channel(guild, channel, member, now).messages += 1;
    }

    pub fn reaction(&mut self, guild: Id, channel: Id, member: Id, now: Instant) {
        self.active_channel(guild, channel, member, now).reactions += 1;
    }

    /// Records where a member is connected, `None` meaning they left voice.
    pub fn voice(&mut self, guild: Id, member: Id, channel: Option<Id>, now: Instant) {
        let guild = self.guilds.entry(guild).or_default();
        guild.set_voice(member, channel, now);
    }

    /// Forgets members whose last activity is outside every window.
    pub fn purge(&mut self, now: Instant) {
        for guild in self.guilds.values_mut() {
            guild.touch_connected(now);
            guild.activity.purge(now);
            for channel in guild.channels.values_mut() {
                channel.activity.purge(now);
            }
        }
    }

    /// Counts connected members as active now. Call before reading activity.
    pub fn touch_connected(&mut self, now: Instant) {
        for guild in self.guilds.values_mut() {
            guild.touch_connected(now);
        }
    }

    fn active_channel(&mut self, guild: Id, channel: Id, member: Id, now: Instant) -> &mut Channel {
        let guild = self.guilds.entry(guild).or_default();
        let channel = guild.threads.get(&channel).copied().unwrap_or(channel);
        guild.activity.touch(member, now);
        let channel = guild.channels.entry(channel).or_default();
        channel.activity.touch(member, now);
        channel
    }
}

impl Guild {
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    pub fn active(&self, now: Instant) -> Active {
        self.activity.count(now)
    }

    pub fn channels(&self, now: Instant) -> impl Iterator<Item = ChannelStats<'_>> {
        let mut live: HashMap<Id, VoiceStats> = HashMap::new();
        for session in self.voice.values() {
            let stats = live.entry(session.channel).or_default();
            stats.connected += 1;
            stats.time += now.duration_since(session.since);
        }
        self.channels.iter().map(move |(id, channel)| {
            let live = live.get(id).copied();
            let is_voice = channel.meta.as_ref().is_some_and(|meta| meta.voice)
                || live.is_some()
                || !channel.voice_time.is_zero();
            let live = live.unwrap_or_default();
            ChannelStats {
                id: *id,
                name: channel.meta.as_ref().map(|meta| meta.name.as_str()),
                messages: channel.messages,
                reactions: channel.reactions,
                active: channel.activity.count(now),
                voice: is_voice.then_some(VoiceStats {
                    connected: live.connected,
                    time: channel.voice_time + live.time,
                }),
            }
        })
    }

    fn set_voice(&mut self, member: Id, channel: Option<Id>, now: Instant) {
        // Muting, deafening or streaming sends an update for the same channel.
        if self.voice.get(&member).map(|session| session.channel) == channel {
            return;
        }
        if let Some(session) = self.voice.remove(&member) {
            let left = self.channels.entry(session.channel).or_default();
            left.voice_time += now.duration_since(session.since);
            left.activity.touch(member, now);
            self.activity.touch(member, now);
        }
        if let Some(channel) = channel {
            self.voice.insert(
                member,
                Session {
                    channel,
                    since: now,
                },
            );
            let joined = self.channels.entry(channel).or_default();
            joined.activity.touch(member, now);
            self.activity.touch(member, now);
        }
    }

    fn touch_connected(&mut self, now: Instant) {
        for (member, session) in &self.voice {
            self.activity.touch(*member, now);
            let channel = self.channels.entry(session.channel).or_default();
            channel.activity.touch(*member, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const G: Id = 1;
    const TEXT: Id = 10;
    const VOICE: Id = 11;
    const OTHER_VOICE: Id = 12;
    const THREAD: Id = 20;
    const ALICE: Id = 100;
    const BOB: Id = 101;

    fn meta(name: &str, voice: bool) -> ChannelMeta {
        ChannelMeta {
            name: name.into(),
            voice,
        }
    }

    fn snapshot() -> GuildSnapshot {
        GuildSnapshot {
            name: "Guild".into(),
            channels: vec![
                (TEXT, meta("general", false)),
                (VOICE, meta("Lounge", true)),
                (OTHER_VOICE, meta("Gaming", true)),
            ],
            threads: vec![(THREAD, TEXT)],
            voice: vec![],
        }
    }

    fn state(now: Instant) -> State {
        let mut state = State::default();
        state.sync_guild(G, snapshot(), now);
        state
    }

    fn channel(state: &State, id: Id, now: Instant) -> ChannelStats<'_> {
        let guild = &state.guilds[&G];
        guild.channels(now).find(|c| c.id == id).unwrap()
    }

    fn voice(state: &State, id: Id, now: Instant) -> (u64, u64) {
        let voice = channel(state, id, now).voice.unwrap();
        (voice.connected, voice.time.as_secs())
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn counts_messages_and_reactions_per_channel() {
        let t = Instant::now();
        let mut s = state(t);
        s.message(G, TEXT, ALICE, t);
        s.message(G, TEXT, ALICE, t);
        s.reaction(G, TEXT, BOB, t);
        s.message(G, VOICE, BOB, t);

        let text = channel(&s, TEXT, t);
        assert_eq!((text.messages, text.reactions), (2, 1));
        assert_eq!(text.name, Some("general"));
        assert_eq!(text.voice, None);
        assert_eq!(channel(&s, VOICE, t).messages, 1);
    }

    #[test]
    fn threads_count_towards_their_parent() {
        let t = Instant::now();
        let mut s = state(t);
        s.message(G, THREAD, ALICE, t);
        s.upsert_thread(G, 21, TEXT);
        s.reaction(G, 21, ALICE, t);

        let text = channel(&s, TEXT, t);
        assert_eq!((text.messages, text.reactions), (1, 1));
        assert_eq!(s.guilds[&G].channels(t).count(), 3);
    }

    #[test]
    fn a_channel_never_announced_still_counts() {
        let t = Instant::now();
        let mut s = State::default();
        s.message(G, 99, ALICE, t);

        assert_eq!(channel(&s, 99, t).messages, 1);
        assert_eq!(channel(&s, 99, t).name, None);
    }

    #[test]
    fn active_members_are_distinct_per_channel_and_per_guild() {
        let t = Instant::now();
        let mut s = state(t);
        s.message(G, TEXT, ALICE, t);
        s.reaction(G, TEXT, ALICE, t);
        s.message(G, VOICE, ALICE, t);
        s.message(G, VOICE, BOB, t);

        assert_eq!(channel(&s, TEXT, t).active, Active { hour: 1, day: 1 });
        assert_eq!(channel(&s, VOICE, t).active, Active { hour: 2, day: 2 });
        assert_eq!(s.guilds[&G].active(t), Active { hour: 2, day: 2 });
    }

    #[test]
    fn activity_leaves_each_window_in_turn() {
        let t = Instant::now();
        let mut s = state(t);
        s.message(G, TEXT, ALICE, t);

        let guild = &s.guilds[&G];
        assert_eq!(guild.active(t + HOUR - secs(1)).hour, 1);
        assert_eq!(guild.active(t + HOUR), Active { hour: 0, day: 1 });
        assert_eq!(guild.active(t + DAY), Active { hour: 0, day: 0 });
    }

    #[test]
    fn voice_time_includes_the_session_in_progress() {
        let t = Instant::now();
        let mut s = state(t);
        s.voice(G, ALICE, Some(VOICE), t);
        s.voice(G, BOB, Some(VOICE), t + secs(10));
        assert_eq!(voice(&s, VOICE, t + secs(30)), (2, 50));

        s.voice(G, ALICE, None, t + secs(30));
        assert_eq!(voice(&s, VOICE, t + secs(40)), (1, 60));
    }

    #[test]
    fn muting_does_not_restart_the_session() {
        let t = Instant::now();
        let mut s = state(t);
        s.voice(G, ALICE, Some(VOICE), t);
        s.voice(G, ALICE, Some(VOICE), t + secs(10));

        assert_eq!(voice(&s, VOICE, t + secs(20)), (1, 20));
    }

    #[test]
    fn moving_splits_time_between_channels() {
        let t = Instant::now();
        let mut s = state(t);
        s.voice(G, ALICE, Some(VOICE), t);
        s.voice(G, ALICE, Some(OTHER_VOICE), t + secs(10));

        assert_eq!(voice(&s, VOICE, t + secs(15)), (0, 10));
        assert_eq!(voice(&s, OTHER_VOICE, t + secs(15)), (1, 5));
    }

    #[test]
    fn a_connected_member_stays_active() {
        let t = Instant::now();
        let mut s = state(t);
        s.voice(G, ALICE, Some(VOICE), t);
        let later = t + DAY + HOUR;
        s.touch_connected(later);

        assert_eq!(channel(&s, VOICE, later).active, Active { hour: 1, day: 1 });
        assert_eq!(s.guilds[&G].active(later), Active { hour: 1, day: 1 });
    }

    #[test]
    fn resync_keeps_counters_and_replaces_the_rest() {
        let t = Instant::now();
        let mut s = state(t);
        s.message(G, TEXT, ALICE, t);
        s.message(G, OTHER_VOICE, ALICE, t);
        s.voice(G, ALICE, Some(VOICE), t);
        s.voice(G, BOB, Some(VOICE), t);

        let mut next = snapshot();
        next.name = "Renamed".into();
        next.channels.retain(|(id, _)| *id != OTHER_VOICE);
        next.voice = vec![(ALICE, VOICE)];
        s.sync_guild(G, next, t + secs(10));

        assert_eq!(s.guilds[&G].name(), Some("Renamed"));
        assert_eq!(channel(&s, TEXT, t).messages, 1);
        assert_eq!(voice(&s, VOICE, t + secs(20)), (1, 30));
        assert_eq!(s.guilds[&G].channels(t + secs(20)).count(), 2);
    }

    #[test]
    fn removing_a_channel_or_guild_drops_its_figures() {
        let t = Instant::now();
        let mut s = state(t);
        s.voice(G, ALICE, Some(VOICE), t);
        s.remove_channel(G, VOICE);
        s.voice(G, ALICE, None, t);
        assert!(s.guilds[&G].channels(t).all(|c| c.id != VOICE));

        s.remove_guild(G);
        assert_eq!(s.guilds().count(), 0);
    }

    #[test]
    fn purge_forgets_inactive_members() {
        let t = Instant::now();
        let mut s = state(t);
        s.message(G, TEXT, ALICE, t);
        s.message(G, TEXT, BOB, t + HOUR);
        s.purge(t + DAY);

        assert_eq!(s.guilds[&G].activity.0.len(), 1);
        assert_eq!(s.guilds[&G].channels[&TEXT].activity.0.len(), 1);
        assert_eq!(channel(&s, TEXT, t + DAY).messages, 2);
    }
}
