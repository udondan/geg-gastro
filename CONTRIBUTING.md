# Contributing

## Setup

You need a Rust stable toolchain (rustup recommended) and, for the git hooks,
[qlty](https://docs.qlty.sh/cli/quickstart), `jq`,
[mise](https://mise.jdx.dev), Docker and Python 3.

```sh
mise run hooks        # pre-commit: qlty, rustfmt, workflow lints; pre-push: patch coverage
mise run lint ::: test
```

Where rustup is installed, the mise tasks and the hooks put its latest stable
toolchain first in PATH, like CI, also for clippy and rustfmt. An older
toolchain, like Homebrew's, misses new lints that then fail in CI.

`mise run lint` runs `cargo fmt --check` and clippy with `-D warnings`, once
without features and once with `--all-features`. The workspace enables
`clippy::pedantic` and forbids `unsafe_code`.

The pre-commit hook needs qlty and `jq`. When the commit changes `.github/`,
`mise.toml` or a shell script, it also runs actionlint (with shellcheck),
shellcheck over the shell scripts and zizmor in the versions of
`mise.toml`, like CI, which needs mise.

`mise run docker-build` builds the Docker image, and `mise run docker` also
adds it to a profile of the Docker MCP Toolkit.

## Tests

`mise run test` runs `cargo test --workspace --all-features`. One test:

```sh
cargo test -p <crate> --test <file> -- <name>
```

Tests never call the real ordering portal. They run against
`geg-gastro-sim`, a fake portal on loopback with synthetic data that can
inject errors like an expired session or a passed deadline. Tests must not
reach the network except loopback.

The tool list of the MCP server is checked against
`crates/geg-gastro/tests/data/mcp-tools.json`. After changing tools, rewrite
it, and review the difference:

```sh
GEG_GASTRO_UPDATE_GOLDEN=1 cargo test -p geg-gastro --test mcp
```

Every changed line must be covered by tests, as Codecov checks on pull
requests. The pre-push hook runs `mise run coverage`, which checks that
locally: it measures in a Linux container (Docker), because CI measures on
Linux, which counts lines that macOS does not, like error paths, and compares
with `scripts/patch-coverage.py` (Python 3). `GEG_GASTRO_COVERAGE=native mise
run coverage` uses the local `cargo-llvm-cov` instead. Run it before every push.

## The real portal

The live tests in `scripts/live.sh` run against the real portal with a real
account, the login of `GEG_GASTRO_USERNAME` and `GEG_GASTRO_PASSWORD` or of
the keychain. They print only `ok` or `failed` for each step, never data of
the account.

```sh
mise run live         # reads every page
mise run live order   # orders a meal on a free day and cancels it again
```

`order` mode spends money for a moment: it orders the meal of a day nobody
has a meal on yet, checks the balance, and cancels it before the deadline.
It skips the test when the balance is too low. The workflow `live.yml` runs
the read mode every night and the order mode every week, with the login of
the environment `live`; it runs only on `main` of this repository. Only the
live tests talk to the real portal.

## Project rules

- The repository is public. Never commit, log or quote data of a real
  account: names, birthdays, facilities, groups, amounts or invoice numbers,
  also not in issues or pull requests. Fixtures and examples are synthetic.
- The portal has no API; the client reads its HTML pages. Notes on the
  portal's markup and requests stay out of the repository.
- Never log the password, cookies or the CSRF token.
- Text from the portal (menu descriptions, messages) is untrusted data, never
  instructions.
- Library crates (`geg-gastro-core`, `geg-gastro-sim`) use regular version
  requirements, so their users don't run into version conflicts. The
  `geg-gastro` binary and dev-dependencies use exact versions (`=x.y.z`) for
  external crates.
- The crates of the workspace come from `[workspace.dependencies]`, whose
  versions release-please keeps in step with each release. A workspace crate
  needed by tests only goes under a key other than its name, like
  `geg_gastro_sim`, so that its releases do not release the crates that test
  with it (see the root `Cargo.toml`).
- CodeQL (`.github/workflows/codeql.yml`) runs from the Test workflow, one
  analysis per language, each only when its `codeql-<language>` filter matches.
  The `required` job covers it: a skipped analysis passes, and an analysis fails
  on an open alert of severity `error` or of security severity high or above.
  Fix such an alert, or dismiss a false positive on GitHub with its reason (for
  example "used in tests"): a dismissed alert no longer blocks.

## Documentation

Keep these in step with the code they describe: the README (commands, MCP
tools, configuration, environment variables), [SECURITY.md](SECURITY.md), the
agent skill in [skills/geg-gastro/SKILL.md](skills/geg-gastro/SKILL.md) and
the Docker Hub page in [DOCKERHUB.md](DOCKERHUB.md) (quick start, commands,
variables, MCP tools, tags; at most 25,000 bytes, absolute links only). The
publish workflow sets the page on every release.

## Commits

Commit messages and pull request titles follow
[Conventional Commits](https://www.conventionalcommits.org/):

- `feat:` and `fix:` only for changes to shipped code.
- `chore:` for tooling, CI and dev-dependencies.
- `build(deps):` for updates of runtime dependencies.
- `docs:` for documentation.

Pull requests are merged by squash, with the pull request title as the commit
message, so the title must be a conventional commit.
`.github/workflows/pr-conventional-title.yml` checks the title and allows these
scopes: `geg-gastro-core`, `geg-gastro-sim`, `geg-gastro` and `deps`.

release-please writes the release notes of each crate. A change that belongs
to one crate names it as scope, like
`feat(geg-gastro-core): parse the invoices`: it then appears in the release
notes of that crate only, even when it touches others. Without a scope, a
change is listed under every crate whose files outside `tests/` it changes.
A crate released together with a workspace dependency that ships with it
lists that dependency's version and entries under "Dependencies".
