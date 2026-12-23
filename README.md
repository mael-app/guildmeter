# Guildmeter

[![CI](https://github.com/mael-app/guildmeter/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/mael-app/guildmeter/actions/workflows/ci.yml)

Self-hosted Discord activity metrics for Prometheus and Grafana, per server and
per channel. Written in Rust with [Serenity](https://github.com/serenity-rs/serenity).

## How it works

Guildmeter runs as a single container with no database. It exposes its metrics
over HTTP, Prometheus scrapes and stores them, and Grafana displays them.

```
Discord ──▶ Guildmeter ──▶ Prometheus ──▶ Grafana
```

It never asks Discord for message content, and never exposes member IDs.

## What is measured

| Metric | Description |
| --- | --- |
| `guildmeter_messages_total` | Messages sent, per channel |
| `guildmeter_reactions_total` | Reactions added, per channel |
| `guildmeter_voice_connected_members` | Members connected to voice, per channel |
| `guildmeter_voice_seconds_total` | Time spent in voice, added up over members, per channel |
| `guildmeter_channel_active_members` | Distinct active members over `1h` and `24h`, per channel |
| `guildmeter_guild_active_members` | Distinct active members over `1h` and `24h`, per server |
| `guildmeter_guild_info`, `guildmeter_channel_info` | Names matching the IDs |
| `guildmeter_gateway_events_total` | Events received from Discord, by type |
| `guildmeter_shard_connected`, `guildmeter_shard_latency_seconds` | Connection health |

Bots, webhooks and system messages are ignored, and threads count towards their parent
channel. Active members are kept in memory: after a restart, the 24-hour figure takes a
day to be complete again.

## Dashboards

- **Discord activity**: messages, reactions, voice and active members for a server, with
  a channel filter and the most active channels.
- **Guildmeter health**: connection to Discord, event rate, latency and scrape time.

Compose loads both. They are also in
[`charts/guildmeter/dashboards`](charts/guildmeter/dashboards), ready to import.

## Getting started

### Docker Compose

Create a bot in the [Discord developer portal](https://discord.com/developers/applications)
and invite it to your server with the `bot` scope and the *View Channels* permission.
No privileged intent is needed.

The bot only receives messages and reactions from channels it can view. Discord also
sends it voice activity from the others, but not their names: they appear as *Hidden
channel* followed by the end of their ID. Let the bot view a channel to see its name.

Then start Guildmeter, Prometheus and Grafana:

```sh
git clone https://github.com/mael-app/guildmeter.git
cd guildmeter
cp .env.example .env   # then set DISCORD_TOKEN
docker compose up --build --detach
```

Open Grafana at <http://localhost:3000> (`admin` / `admin`). The
dashboards are in the *Guildmeter* folder.

### Helm

Store the bot token in a Secret:

```sh
kubectl create secret generic guildmeter --from-literal=DISCORD_TOKEN=<token>
```

From a clone of the repository, using an image you have built and pushed:

```sh
helm install guildmeter charts/guildmeter \
  --set discord.existingSecret=guildmeter \
  --set image.repository=<your-registry>/guildmeter \
  --set image.tag=<tag>
```

Once a [release](https://github.com/mael-app/guildmeter/releases) is available,
install the published chart instead:

```sh
helm install guildmeter oci://ghcr.io/mael-app/charts/guildmeter \
  --set discord.existingSecret=guildmeter
```

If you run the Prometheus Operator, add `--set serviceMonitor.enabled=true`. If your
Grafana uses the dashboard sidecar, add `--set dashboards.enabled=true`. See
[`values.yaml`](charts/guildmeter/values.yaml) for all options.

## Configuration

| Variable | Default | Description |
| --- | --- | --- |
| `DISCORD_TOKEN` | required | Bot token |
| `GUILDMETER_LISTEN_ADDR` | `0.0.0.0:9090` | Address the HTTP server listens on |

## Endpoints

| Path | Description |
| --- | --- |
| `/metrics` | Metrics in the OpenMetrics format |
| `/healthz` | Whether the process is alive, even if Discord is unreachable |

## Benchmark

<!-- benchmark:start -->
One instance supports **64,000 events per second** without losing any or falling more than a second behind.

| | 1,000 events/s | 64,000 events/s |
| --- | --- | --- |
| CPU (one core = 100%) | 11% | 95% |
| Memory | 17 MiB | 102 MiB |
| Delay (99th percentile) | 1.6 ms | 9.0 ms |

Guildmeter 0.1.0 on Apple M1, 8 cores, 8 GiB of memory, macOS 27.3.1. Simulated activity: 100 servers, 5,000 channels and 100,000 members on one shard, with 80% messages, 15% reactions and 5% voice changes. Discord's network is not simulated.
<!-- benchmark:end -->

The benchmark runs the real program against a fake Discord, then checks the message,
reaction, voice and active member counts it exposes. Reproduce it on your machine:

```sh
cargo run --release --package loadtest
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE)
