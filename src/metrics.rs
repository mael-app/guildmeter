//! Turns the current [`Activity`] into Prometheus metrics on each scrape.

use std::{
    collections::BTreeMap,
    fmt,
    sync::{Arc, Mutex},
    time::Instant,
};

use prometheus_client::{
    collector::Collector,
    encoding::{DescriptorEncoder, EncodeLabelSet, EncodeMetric, MetricEncoder},
    metrics::{MetricType, counter::ConstCounter, gauge::ConstGauge, info::Info},
    registry::Registry,
};

use crate::{
    discord::{Shard, SharedActivity},
    state::Active,
};

/// Last known state of each shard. A shard that is restarting stays listed.
pub type SharedShards = Arc<Mutex<BTreeMap<u32, Shard>>>;

/// Builds the registry holding every metric exposed on `/metrics`.
pub fn registry(activity: SharedActivity, shards: SharedShards) -> Registry {
    let mut registry = Registry::with_prefix("guildmeter");
    registry.register(
        "build",
        "Build information",
        Info::new([("version", env!("CARGO_PKG_VERSION"))]),
    );
    registry.register_collector(Box::new(ActivityCollector(activity)));
    registry.register_collector(Box::new(ShardCollector(shards)));
    registry
}

#[derive(Debug)]
struct ActivityCollector(SharedActivity);

impl Collector for ActivityCollector {
    fn encode(&self, mut out: DescriptorEncoder) -> fmt::Result {
        let now = Instant::now();
        let mut activity = self.0.lock().unwrap();
        activity.state.touch_connected(now);

        let guilds: Vec<_> = activity.state.guilds().collect();
        let channels: Vec<_> = guilds
            .iter()
            .flat_map(|(guild, state)| {
                state.channels(now).map(|channel| {
                    let labels = [("guild_id", *guild), ("channel_id", channel.id)];
                    (labels, channel)
                })
            })
            .collect();

        let mut m = out.encode_descriptor(
            "guild",
            "Name of each Discord server",
            None,
            MetricType::Info,
        )?;
        for (id, guild) in &guilds {
            if let Some(name) = guild.name() {
                m.encode_info(&([("guild_id", *id)], [("name", name)]))?;
            }
        }

        let mut m = out.encode_descriptor(
            "channel",
            "Name of each Discord channel",
            None,
            MetricType::Info,
        )?;
        for (labels, channel) in &channels {
            if let Some(name) = channel.name {
                m.encode_info(&(*labels, [("name", name)]))?;
            }
        }

        let mut m = out.encode_descriptor(
            "messages",
            "Messages sent by members",
            None,
            MetricType::Counter,
        )?;
        for (labels, channel) in &channels {
            counter(&mut m, labels, channel.messages)?;
        }

        let mut m = out.encode_descriptor(
            "reactions",
            "Reactions added by members",
            None,
            MetricType::Counter,
        )?;
        for (labels, channel) in &channels {
            counter(&mut m, labels, channel.reactions)?;
        }

        let mut m = out.encode_descriptor(
            "voice_connected_members",
            "Members currently connected to voice",
            None,
            MetricType::Gauge,
        )?;
        for (labels, channel) in &channels {
            if let Some(voice) = channel.voice {
                gauge(&mut m, labels, voice.connected as f64)?;
            }
        }

        let mut m = out.encode_descriptor(
            "voice_seconds",
            "Time spent in voice, added up over members",
            None,
            MetricType::Counter,
        )?;
        for (labels, channel) in &channels {
            if let Some(voice) = channel.voice {
                m.encode_family(labels)
                    .and_then(|m| ConstCounter::new(voice.time.as_secs_f64()).encode(m))?;
            }
        }

        let mut m = out.encode_descriptor(
            "channel_active_members",
            "Distinct members active in a channel within the window",
            None,
            MetricType::Gauge,
        )?;
        for (labels, channel) in &channels {
            windows(&mut m, labels, channel.active)?;
        }

        let mut m = out.encode_descriptor(
            "guild_active_members",
            "Distinct members active in a server within the window",
            None,
            MetricType::Gauge,
        )?;
        for (id, guild) in &guilds {
            windows(&mut m, &[("guild_id", *id)], guild.active(now))?;
        }

        let mut m = out.encode_descriptor(
            "gateway_events",
            "Events received from Discord",
            None,
            MetricType::Counter,
        )?;
        let events = &activity.events;
        for (kind, count) in [
            ("message", events.message),
            ("reaction", events.reaction),
            ("voice", events.voice),
            ("guild", events.guild),
            ("other", events.other),
        ] {
            counter(&mut m, &[("type", kind)], count)?;
        }
        Ok(())
    }
}

#[derive(Debug)]
struct ShardCollector(SharedShards);

impl Collector for ShardCollector {
    fn encode(&self, mut out: DescriptorEncoder) -> fmt::Result {
        let shards = self.0.lock().unwrap();
        let mut m = out.encode_descriptor(
            "shard_connected",
            "Whether the shard is connected to Discord",
            None,
            MetricType::Gauge,
        )?;
        for (id, shard) in shards.iter() {
            gauge(&mut m, &[("shard", *id)], f64::from(shard.connected))?;
        }
        let mut m = out.encode_descriptor(
            "shard_latency_seconds",
            "Time Discord took to acknowledge the last heartbeat",
            None,
            MetricType::Gauge,
        )?;
        for (id, shard) in shards.iter() {
            if let Some(latency) = shard.latency {
                gauge(&mut m, &[("shard", *id)], latency)?;
            }
        }
        Ok(())
    }
}

fn counter(m: &mut MetricEncoder, labels: &impl EncodeLabelSet, value: u64) -> fmt::Result {
    ConstCounter::new(value).encode(m.encode_family(labels)?)
}

fn gauge(m: &mut MetricEncoder, labels: &impl EncodeLabelSet, value: f64) -> fmt::Result {
    ConstGauge::new(value).encode(m.encode_family(labels)?)
}

fn windows<const N: usize>(
    m: &mut MetricEncoder,
    labels: &[(&'static str, u64); N],
    active: Active,
) -> fmt::Result {
    gauge(m, &(*labels, [("window", "1h")]), active.hour as f64)?;
    gauge(m, &(*labels, [("window", "24h")]), active.day as f64)
}
