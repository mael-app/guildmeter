# Guildmeter

[![CI](https://github.com/mael-app/guildmeter/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/mael-app/guildmeter/actions/workflows/ci.yml)

Self-hosted Discord activity metrics for Prometheus and Grafana, per server and
per channel. Written in Rust with [Serenity](https://github.com/serenity-rs/serenity).

![Discord activity dashboard with counts of messages, reactions, voice time and active members, charts over time and the busiest channels](docs/images/activity.png)

![Guildmeter health dashboard with shards, events received from Discord, latency and scrape duration](docs/images/health.png)

*Both dashboards with test data from an example server.*

## How it works

Guildmeter is a single container with no database. Prometheus scrapes its metrics
and Grafana displays them.

```
Discord ──▶ Guildmeter ──▶ Prometheus ──▶ Grafana
```

It does not request message content from Discord or expose member IDs.

## What is measured

| Metric | Description |
| --- | --- |
| `guildmeter_messages_total` | Messages sent, per channel |
| `guildmeter_reactions_total` | Reactions added, per channel |
| `guildmeter_voice_connected_members` | Members connected to voice, per channel |
| `guildmeter_voice_seconds_total` | Time spent in voice, added up over members, per channel |
| `guildmeter_channel_active_members` | Distinct active members over `1h` and `24h`, per channel |
| `guildmeter_guild_active_members` | Distinct active members over `1h` and `24h`, per server |
| `guildmeter_guild_info`, `guildmeter_channel_info` | Server and channel names, by ID |
| `guildmeter_gateway_events_total` | Events received from Discord, by type |
| `guildmeter_shard_connected`, `guildmeter_shard_latency_seconds` | Connection health |

Bots, webhooks and system messages are ignored. Threads count towards their parent
channel. Active members are kept in memory, so the 24-hour figure takes a day to recover
after a restart.

## Dashboards

*Discord activity* shows the messages, reactions, voice and active members of a server.
You can filter it by channel, and it ranks the busiest ones. *Guildmeter health* shows the
connection to Discord, event rate, latency and scrape time.

Compose loads both. To use them elsewhere, import the files in
[`charts/guildmeter/dashboards`](charts/guildmeter/dashboards).

## Getting started

### Docker Compose

Create a bot in the [Discord developer portal](https://discord.com/developers/applications)
and invite it to your server with the `bot` scope and the *View Channels* permission.
No privileged intent is needed.

The bot receives messages and reactions only from channels it can view. It receives voice
activity from every channel, but Discord hides the names of those it cannot view. They
appear as *Hidden channel* followed by the end of their ID.

Then start Guildmeter, Prometheus and Grafana:

```sh
git clone https://github.com/mael-app/guildmeter.git
cd guildmeter
cp .env.example .env   # then set DISCORD_TOKEN
docker compose up --detach
```

Open Grafana at <http://localhost:3000> and log in with `admin` / `admin`. The dashboards
are in the *Guildmeter* folder.

### Helm

Store the bot token in a Secret, then install the chart:

```sh
kubectl create secret generic guildmeter --from-literal=DISCORD_TOKEN=<token>
helm install guildmeter oci://ghcr.io/mael-app/charts/guildmeter \
  --set discord.existingSecret=guildmeter
```

Add `--set serviceMonitor.enabled=true` if you run the Prometheus Operator, and
`--set dashboards.enabled=true` if your Grafana uses the dashboard sidecar. The other
options are in [`values.yaml`](charts/guildmeter/values.yaml).

## Configuration

| Variable | Default | Description |
| --- | --- | --- |
| `DISCORD_TOKEN` | required | Bot token |
| `GUILDMETER_LISTEN_ADDR` | `0.0.0.0:9090` | Address the HTTP server listens on |

## Endpoints

| Path | Description |
| --- | --- |
| `/metrics` | Metrics in the OpenMetrics format |
| `/healthz` | Answers `ok` while the process runs, even if Discord is unreachable |

## Benchmark

<!-- benchmark:start -->
One instance supports 64,000 events per second without losing any or falling more than a second behind.

| | 1,000 events/s | 64,000 events/s |
| --- | --- | --- |
| CPU (one core = 100%) | 11% | 95% |
| Memory | 17 MiB | 102 MiB |
| Delay (99th percentile) | 1.6 ms | 9.0 ms |

Guildmeter 0.1.0 on Apple M1, 8 cores, 8 GiB of memory, macOS 27.3.1. Simulated activity: 100 servers, 5,000 channels and 100,000 members on one shard, with 80% messages, 15% reactions and 5% voice changes. Discord's network is not simulated.
<!-- benchmark:end -->

The benchmark runs Guildmeter against a fake Discord and checks the message, reaction,
voice and active member counts. To run it on your machine:

```sh
cargo run --release --package loadtest
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE)
