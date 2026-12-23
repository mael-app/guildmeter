# Contributing to Guildmeter

Bug reports, ideas and pull requests are welcome. For anything larger than a small fix,
[open an issue](https://github.com/mael-app/guildmeter/issues) first so we can agree on
the approach.

## Development

You need a recent stable [Rust toolchain](https://rustup.rs). Docker and Helm are
only needed if you change the deployment files.

```sh
DISCORD_TOKEN=<token> cargo run
curl http://localhost:9090/metrics
```

The tests run the bot against a fake Discord (in `loadtest`), so they need no token.

Before opening a pull request, run the same checks as CI:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
helm lint --strict charts/guildmeter --set discord.token=x   # if you changed the chart
```

To work on the dashboards without a Discord server, start the fake Discord. It simulates
an example server:

```sh
cargo run --package loadtest --bin fake-discord -- 0.0.0.0:8099
```

Then, in another terminal:

```sh
export COMPOSE_FILE=compose.yaml:deploy/compose.ci.yaml DISCORD_TOKEN=fake-token
docker compose up --build --detach
./deploy/check-dashboards.sh   # checks that every panel has data
```

## Load test

```sh
cargo run --release --package loadtest -- --smoke           # 20 seconds, run by CI
cargo run --release --package loadtest                      # finds the highest rate
cargo run --release --package loadtest -- --update-readme   # and updates the README
```

Close other programs before running it. If you change how events are handled, compare the
results before and after. The `Benchmark` workflow runs the full test on a GitHub runner.

## Pull requests

Every change to `main` goes through a pull request, and CI must pass before the merge.

1. Fork the repository, or create a branch if you have write access.
2. Make your change, with tests for any new behaviour.
3. Open a pull request against `main` with a Conventional Commits title.

## Commit convention

Commits follow [Conventional Commits](https://www.conventionalcommits.org):

```
<type>(<optional scope>): <description>
```

Allowed types: `feat`, `fix`, `chore`, `docs`, `refactor`, `style`, `perf`, `test`,
`build`, `ci`, `revert`. Scopes are lowercase. Mark a breaking change with `!`, as in
`feat(metrics)!: rename the voice counters`.

CI checks the title of the pull request: it becomes the commit message on `main` when the
pull request is squash-merged.

## Dependency updates

Dependabot opens pull requests every week. Patch updates are merged automatically once CI
passes, and so are minor updates of dependencies at 1.0 or later. A maintainer reviews
the rest.

## Releasing (maintainers)

1. Open a pull request that bumps `version` in `Cargo.toml` (run `cargo check` to
   update `Cargo.lock`), titled `chore(release): vX.Y.Z`.
2. Once it is merged, tag that commit on `main`:

   ```sh
   git switch main && git pull
   git tag vX.Y.Z && git push origin vX.Y.Z
   ```

The release workflow publishes the `amd64` and `arm64` image and the Helm chart to
GHCR, then creates the GitHub release.
