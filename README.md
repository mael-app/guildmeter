# Guildmeter

[![CI](https://github.com/mael-app/guildmeter/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/mael-app/guildmeter/actions/workflows/ci.yml)

Self-hosted Discord activity metrics for Prometheus and Grafana, per server and
per channel. Written in Rust with [Serenity](https://github.com/serenity-rs/serenity).

> [!NOTE]
> Guildmeter is in early development. The service, its deployment and its release
> pipeline are in place; Discord data collection is not implemented yet.

## How it works

Guildmeter runs as a single container with no database. It exposes its metrics
over HTTP, Prometheus scrapes and stores them, and Grafana displays them.

```
Discord ──▶ Guildmeter ──▶ Prometheus ──▶ Grafana
```

The first version will cover messages, reactions, voice activity and active
members, with Grafana dashboards for server activity and bot health.

## Getting started

### Docker Compose

Starts Guildmeter, Prometheus and Grafana:

```sh
git clone https://github.com/mael-app/guildmeter.git
cd guildmeter
docker compose up --build --detach
```

Open Grafana at <http://localhost:3000> (`admin` / `admin`). Prometheus is already
set up as a data source; query `guildmeter_build_info` to check that metrics are
coming through.

### Helm

From a clone of the repository, using an image you have built and pushed:

```sh
helm install guildmeter charts/guildmeter \
  --set image.repository=<your-registry>/guildmeter \
  --set image.tag=<tag>
```

Once a [release](https://github.com/mael-app/guildmeter/releases) is available,
install the published chart instead:

```sh
helm install guildmeter oci://ghcr.io/mael-app/charts/guildmeter
```

If you run the Prometheus Operator, add `--set serviceMonitor.enabled=true`. See
[`values.yaml`](charts/guildmeter/values.yaml) for all options.

## Configuration

| Variable | Default | Description |
| --- | --- | --- |
| `GUILDMETER_LISTEN_ADDR` | `0.0.0.0:9090` | Address the HTTP server listens on |

## Endpoints

| Path | Description |
| --- | --- |
| `/metrics` | Metrics in the OpenMetrics format |
| `/healthz` | Liveness and readiness probe |

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE)
