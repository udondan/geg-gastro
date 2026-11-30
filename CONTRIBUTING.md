# Contributing

## Setup

You need a Rust stable toolchain (rustup recommended) and, for the git hooks,
[qlty](https://docs.qlty.sh/cli/quickstart), `jq`, [mise](https://mise.jdx.dev)
and Docker.

```sh
make hooks   # pre-commit: qlty, rustfmt, workflow lints; pre-push: patch coverage
make lint test
```

## Tests

Tests never call the real ordering portal. They run against
`geg-gastro-sim`, a fake portal on loopback with synthetic data that can
inject errors like an expired session or a passed deadline.

Every changed line must be covered by tests, as Codecov checks on pull
requests. `make coverage` checks that locally in a Linux container;
`GEG_GASTRO_COVERAGE=native make coverage` uses the local `cargo-llvm-cov`.

### Live tests

The live tests in `scripts/live.sh` run against the real portal with a real
account, the login of `GEG_GASTRO_USERNAME` and `GEG_GASTRO_PASSWORD` or of
the keychain. They print only `ok` or `failed` for each step, never data of
the account.

```sh
make live             # reads every page
make live MODE=order  # orders a meal on a free day and cancels it again
```

`MODE=order` spends money for a moment: it orders the meal of a day nobody has
a meal on yet, checks the balance, and cancels it before the deadline. It skips
the test when the balance is too low. The workflow `live.yml` runs the read
mode every night and the order mode every week, with the login of the
environment `live`; it runs only on `main` of this repository.

## Personal data

The repository is public. Never put data of a real account into fixtures,
tests, logs, issues or pull requests: no names, birthdays, facilities,
amounts or invoice numbers. Use synthetic data.

## Commits

Conventional commits, see
[AGENTS.md](https://github.com/udondan/geg-gastro/blob/main/AGENTS.md). Pull
requests are squash merged with their title, which therefore must be a
conventional commit too.
