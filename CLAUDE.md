# Guildmeter

Self-hosted Discord bot in Rust (Serenity) that exposes per-server and per-channel
activity metrics to Prometheus, displayed in Grafana.

## Commands

```sh
DISCORD_TOKEN=... cargo run          # serves :9090/metrics
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked      # one test: cargo test <name>
docker compose up --build --detach   # full stack, Grafana on :3000, needs .env
helm lint --strict charts/guildmeter --set discord.token=x
```

## Architecture

- One container, no database. State lives in memory; Prometheus holds the history.
- `src/state.rs` holds the counting rules and takes the time as an argument.
  `src/discord.rs` feeds it Discord events, `src/metrics.rs` reads it on each scrape,
  `src/http.rs` serves `/metrics` and `/healthz`.
- The runtime is single-threaded and the event handler never awaits. Serenity spawns a
  task per event, so this is what keeps voice joins and leaves in order.
- `loadtest/` contains the fake Discord used by `tests/discord.rs` and by CI, and the load
  test. Never edit the README between the `benchmark` markers by hand: run
  `cargo run --release -p loadtest -- --update-readme`.
- Exactly one replica: a second instance would count every Discord event twice.
- Every label value multiplies the number of time series. Server and channel labels
  are fine; never use user or message IDs as labels.
- The dashboards in `charts/guildmeter/dashboards` are used by both the chart and Compose.
  `deploy/check-dashboards.sh` runs every panel query through Grafana, also in CI. When you
  change a dashboard, look at it in a browser too.

## Workflow

- Never push to `main`. Work on a branch and open a pull request.
- Conventional Commits for commits and PR titles. PRs are squash-merged and the title
  becomes the commit on `main`. Types are listed in `CONTRIBUTING.md` and enforced by
  `.github/workflows/pr-title.yml`; keep the two in sync.
- CI job names (`Rust`, `Load test`, `Compose`, `Helm`, `Conventional Commits`) are
  required checks in the ruleset on `main`. Update the ruleset when renaming one.
- Pin GitHub Actions to a commit SHA with the version in a comment.
- The version lives in `Cargo.toml` only. The release workflow sets the chart version
  from the git tag, so leave `0.0.0` in `Chart.yaml`.
- Everything in the repository is written in English.
- Comment only what the code cannot show: a constraint, a trap, a unit. Do not describe
  readable code.
