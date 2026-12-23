use std::collections::HashMap;

use serde_json::Value;

use crate::{
    payload::{self, CATEGORY, TEXT, VOICE},
    random::Random,
};

const GUILD: u64 = 1_000_000_000_000_000_000;
const MEMBERS: usize = 400;
/// (name, relative activity)
const TEXT_CHANNELS: [(&str, usize); 10] = [
    ("general", 30),
    ("help", 20),
    ("off-topic", 16),
    ("memes", 13),
    ("dev-talk", 11),
    ("gaming", 9),
    ("showcase", 6),
    ("music", 5),
    ("introductions", 3),
    ("announcements", 1),
];
const VOICE_CHANNELS: [(&str, usize); 4] = [
    ("Lounge", 5),
    ("Gaming", 4),
    ("Study room", 2),
    ("Music", 1),
];

/// An example server, used to try the dashboards.
pub struct Demo {
    random: Random,
    connected: HashMap<u64, u64>,
    messages: u64,
    /// Percentage of the usual activity.
    pace: usize,
}

impl Demo {
    pub fn new(seed: u64) -> Self {
        Self {
            random: Random(seed),
            connected: HashMap::new(),
            messages: 0,
            pace: 100,
        }
    }

    pub fn guild(&self) -> Value {
        let category = GUILD + 1;
        let mut channels = vec![payload::channel(
            GUILD,
            category,
            CATEGORY,
            "Community",
            None,
        )];
        for (i, (name, _)) in TEXT_CHANNELS.iter().enumerate() {
            channels.push(payload::channel(
                GUILD,
                text_id(i),
                TEXT,
                name,
                Some(category),
            ));
        }
        for (i, (name, _)) in VOICE_CHANNELS.iter().enumerate() {
            channels.push(payload::channel(
                GUILD,
                voice_id(i),
                VOICE,
                name,
                Some(category),
            ));
        }
        payload::guild(GUILD, "Example Community", channels)
    }

    /// Events of the next second.
    pub fn tick(&mut self) -> Vec<(&'static str, Value)> {
        let drift = self.random.below(21);
        self.pace = (self.pace + drift).saturating_sub(10).clamp(40, 180);

        let mut events = Vec::new();
        for _ in 0..3 {
            if self.random.below(300) < self.pace {
                self.messages += 1;
                let (channel, member) = (text_id(self.pick(&TEXT_CHANNELS)), self.member());
                let message = payload::message(GUILD, channel, self.messages, member);
                events.push(("MESSAGE_CREATE", message));
            }
        }
        if self.random.below(250) < self.pace {
            let (channel, member) = (text_id(self.pick(&TEXT_CHANNELS)), self.member());
            let reaction = payload::reaction(GUILD, channel, self.messages, member);
            events.push(("MESSAGE_REACTION_ADD", reaction));
        }
        if self.random.below(8) == 0 {
            events.push(("VOICE_STATE_UPDATE", self.voice()));
        }
        events
    }

    fn voice(&mut self) -> Value {
        let target = self.pace / 7;
        if self.random.below(2 * target) < self.connected.len() {
            let mut members: Vec<u64> = self.connected.keys().copied().collect();
            members.sort_unstable();
            let member = members[self.random.below(members.len())];
            self.connected.remove(&member);
            return payload::voice(GUILD, None, member);
        }
        let (channel, member) = (voice_id(self.pick(&VOICE_CHANNELS)), self.member());
        self.connected.insert(member, channel);
        payload::voice(GUILD, Some(channel), member)
    }

    /// Favours low IDs: a few members write most of the messages.
    fn member(&mut self) -> u64 {
        let rank = self.random.below(MEMBERS) * self.random.below(MEMBERS) / MEMBERS;
        GUILD + 1000 + rank as u64
    }

    fn pick(&mut self, channels: &[(&str, usize)]) -> usize {
        let total = channels.iter().map(|(_, weight)| weight).sum();
        let mut left = self.random.below(total);
        for (i, (_, weight)) in channels.iter().enumerate() {
            if left < *weight {
                return i;
            }
            left -= weight;
        }
        unreachable!()
    }
}

fn text_id(index: usize) -> u64 {
    GUILD + 100 + index as u64
}

fn voice_id(index: usize) -> u64 {
    GUILD + 200 + index as u64
}
