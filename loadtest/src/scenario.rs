//! Reproducible Discord activity, and the exact figures it must produce.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use crate::payload::{self, TEXT, VOICE};

pub const GUILDS: usize = 100;
pub const CHANNELS: usize = 50;
pub const VOICE_CHANNELS: usize = 10;
/// Members of each server.
pub const MEMBERS: usize = 1000;
/// These servers receive half of the activity.
const BUSY_GUILDS: usize = GUILDS / 10;

// As long as real Discord IDs.
const GUILD_ID: u64 = 1_100_000_000_000_000_000;
const CHANNEL_ID: u64 = 1_200_000_000_000_000_000;
const MEMBER_ID: u64 = 1_300_000_000_000_000_000;
const MESSAGE_ID: u64 = 1_400_000_000_000_000_000;

pub struct Scenario {
    random: Random,
    templates: Templates,
    guilds: Vec<Guild>,
    events: u64,
}

#[derive(Default)]
struct Guild {
    channels: Vec<Channel>,
    connected: HashMap<usize, usize>,
    active: HashSet<usize>,
}

#[derive(Clone, Default)]
struct Channel {
    messages: u64,
    reactions: u64,
    connected: u64,
}

struct Templates {
    message: Template,
    reaction: Template,
    join: Template,
    leave: Template,
}

impl Scenario {
    pub fn new(seed: u64) -> Self {
        let [g, c, u, m] = SLOTS;
        Self {
            random: Random(seed),
            templates: Templates {
                message: Template::new(&payload::message(g, c, m, u)),
                reaction: Template::new(&payload::reaction(g, c, m, u)),
                join: Template::new(&payload::voice(g, Some(c), u)),
                leave: Template::new(&payload::voice(g, None, u)),
            },
            guilds: (0..GUILDS)
                .map(|_| Guild {
                    channels: vec![Channel::default(); CHANNELS],
                    ..Guild::default()
                })
                .collect(),
            events: 0,
        }
    }

    /// The servers as they are before any activity.
    pub fn guilds(&self) -> Vec<Value> {
        (0..GUILDS)
            .map(|guild| {
                let channels = (0..CHANNELS)
                    .map(|channel| {
                        let kind = if channel < VOICE_CHANNELS {
                            VOICE
                        } else {
                            TEXT
                        };
                        let (guild, id) = (guild_id(guild), channel_id(guild, channel));
                        payload::channel(guild, id, kind, &format!("channel-{channel}"), None)
                    })
                    .collect();
                let mut payload =
                    payload::guild(guild_id(guild), &format!("Server {guild}"), channels);
                payload["member_count"] = json!(MEMBERS);
                payload
            })
            .collect()
    }

    /// The next event: its type and data.
    pub fn next_event(&mut self) -> (&'static str, String) {
        self.events += 1;
        let guild = if self.random.below(2) == 0 {
            self.random.below(BUSY_GUILDS)
        } else {
            BUSY_GUILDS + self.random.below(GUILDS - BUSY_GUILDS)
        };
        let member = self.random.below(MEMBERS);
        let channel = self.random.below(CHANNELS);
        let state = &mut self.guilds[guild];
        state.active.insert(member);

        let (kind, template, channel) = match self.random.below(100) {
            0..80 => {
                state.channels[channel].messages += 1;
                ("MESSAGE_CREATE", &self.templates.message, channel)
            }
            80..95 => {
                state.channels[channel].reactions += 1;
                ("MESSAGE_REACTION_ADD", &self.templates.reaction, channel)
            }
            _ => {
                let channel = channel % VOICE_CHANNELS;
                let previous = state.connected.remove(&member);
                if let Some(previous) = previous {
                    state.channels[previous].connected -= 1;
                }
                // Someone connected leaves or moves, with equal chances.
                let template = if previous.is_some() && self.random.below(2) == 0 {
                    &self.templates.leave
                } else {
                    state.connected.insert(member, channel);
                    state.channels[channel].connected += 1;
                    &self.templates.join
                };
                ("VOICE_STATE_UPDATE", template, channel)
            }
        };
        let ids = [
            guild_id(guild),
            channel_id(guild, channel),
            MEMBER_ID + (guild * MEMBERS + member) as u64,
            MESSAGE_ID + self.events,
        ];
        (kind, template.fill(ids))
    }

    /// Compares scraped metrics with the expected figures. Returns the differences.
    pub fn verify(&self, metrics: &str) -> Vec<String> {
        let actual: HashMap<&str, f64> = metrics
            .lines()
            .filter_map(|line| line.rsplit_once(' '))
            .filter_map(|(series, value)| Some((series, value.parse().ok()?)))
            .collect();
        let mut errors = Vec::new();
        let mut check = |series: String, expected: u64| {
            let found = actual.get(series.as_str()).copied();
            if found != Some(expected as f64) {
                errors.push(format!("{series}: expected {expected}, found {found:?}"));
            }
        };
        for (g, guild) in self.guilds.iter().enumerate() {
            let id = guild_id(g);
            check(
                format!("guildmeter_guild_active_members{{guild_id=\"{id}\",window=\"24h\"}}"),
                guild.active.len() as u64,
            );
            for (c, channel) in guild.channels.iter().enumerate() {
                let labels = format!("{{guild_id=\"{id}\",channel_id=\"{}\"}}", channel_id(g, c));
                check(
                    format!("guildmeter_messages_total{labels}"),
                    channel.messages,
                );
                check(
                    format!("guildmeter_reactions_total{labels}"),
                    channel.reactions,
                );
                if c < VOICE_CHANNELS {
                    let series = format!("guildmeter_voice_connected_members{labels}");
                    check(series, channel.connected);
                }
            }
        }
        errors
    }
}

fn guild_id(guild: usize) -> u64 {
    GUILD_ID + guild as u64
}

fn channel_id(guild: usize, channel: usize) -> u64 {
    CHANNEL_ID + (guild * CHANNELS + channel) as u64
}

/// Stand-ins for the guild, channel, member and message IDs in a [`Template`].
const SLOTS: [u64; 4] = [
    7_000_000_000_000_000_001,
    7_000_000_000_000_000_002,
    7_000_000_000_000_000_003,
    7_000_000_000_000_000_004,
];

/// Serialized payload with slots for IDs. Building JSON for each event would make the
/// generator slower than the bot.
struct Template(Vec<Part>);

enum Part {
    Text(String),
    Slot(usize),
}

impl Template {
    fn new(payload: &Value) -> Self {
        let json = payload.to_string();
        let slots = SLOTS.map(|slot| slot.to_string());
        let mut parts = Vec::new();
        let mut rest = json.as_str();
        while let Some((at, slot)) = (0..slots.len())
            .filter_map(|slot| Some((rest.find(&slots[slot])?, slot)))
            .min()
        {
            parts.push(Part::Text(rest[..at].to_owned()));
            parts.push(Part::Slot(slot));
            rest = &rest[at + slots[slot].len()..];
        }
        parts.push(Part::Text(rest.to_owned()));
        Self(parts)
    }

    fn fill(&self, ids: [u64; SLOTS.len()]) -> String {
        let ids = ids.map(|id| id.to_string());
        self.0
            .iter()
            .map(|part| match part {
                Part::Text(text) => text.as_str(),
                Part::Slot(slot) => &ids[*slot],
            })
            .collect()
    }
}

/// SplitMix64: small, fast, and the same everywhere for a given seed.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % limit as u64) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_gives_the_same_events() {
        let (mut a, mut b) = (Scenario::new(1), Scenario::new(1));
        for _ in 0..1000 {
            assert_eq!(a.next_event(), b.next_event());
        }
        assert_ne!(Scenario::new(1).next_event(), Scenario::new(2).next_event());
    }

    #[test]
    fn events_are_valid_and_follow_the_mix() {
        let mut scenario = Scenario::new(1);
        let mut counts: HashMap<&str, u32> = HashMap::new();
        for _ in 0..20_000 {
            let (kind, data) = scenario.next_event();
            let data: Value = serde_json::from_str(&data).unwrap();
            assert!(!data.to_string().contains("70000000000000000"), "{data}");
            *counts.entry(kind).or_default() += 1;
        }
        for (kind, percent) in [
            ("MESSAGE_CREATE", 80),
            ("MESSAGE_REACTION_ADD", 15),
            ("VOICE_STATE_UPDATE", 5),
        ] {
            assert!(counts[kind].abs_diff(percent * 200) < 200, "{counts:?}");
        }
    }

    #[test]
    fn verify_reports_missing_and_wrong_figures() {
        let scenario = Scenario::new(1);
        let series = GUILDS * (1 + 2 * CHANNELS + VOICE_CHANNELS);
        assert_eq!(scenario.verify("").len(), series);

        let line = format!(
            "guildmeter_messages_total{{guild_id=\"{GUILD_ID}\",channel_id=\"{CHANNEL_ID}\"}}"
        );
        assert_eq!(scenario.verify(&format!("{line} 0")).len(), series - 1);
        assert_eq!(scenario.verify(&format!("{line} 1")).len(), series);
    }
}
