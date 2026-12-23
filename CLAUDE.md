# Guildmeter

Self-hosted Discord bot in Rust (Serenity) that exposes per-server and per-channel
activity metrics to Prometheus, displayed in Grafana. Discord collection is not
implemented yet.

## Commands

```sh
cargo run                                              # serves :9090/metrics
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked                                    # one test: cargo test <name>
docker compose up --build --detach                     # full stack, Grafana on :3000
helm lint --strict charts/guildmeter
```

## Architecture

- One container, no database. State lives in memory; Prometheus holds the history.
- `src/metrics.rs` builds the registry (prefix `guildmeter_`), `src/http.rs` serves
  `/metrics` and `/healthz`, `src/main.rs` wires them together.
- Exactly one replica: a second instance would count every Discord event twice.
- Every label value multiplies the number of time series. Server and channel labels
  are fine; never use user or message IDs as labels.

## Workflow

- Never push to `main`. Work on a branch and open a pull request.
- Conventional Commits for commits and PR titles. PRs are squash-merged and the title
  becomes the commit on `main`. Types are listed in `CONTRIBUTING.md` and enforced by
  `.github/workflows/pr-title.yml`; keep the two in sync.
- CI job names (`Rust`, `Compose`, `Helm`, `Conventional Commits`) are required checks
  in the ruleset on `main`. Update the ruleset when renaming one.
- Pin GitHub Actions to a commit SHA with the version in a comment.
- The version lives in `Cargo.toml` only. The release workflow sets the chart version
  from the git tag, so leave `0.0.0` in `Chart.yaml`.
- Everything in the repository is written in English.
