# Notes for coding agents

Instructions for coding agents. `CLAUDE.md` is a symlink to this file.

Read [CONTRIBUTING.md](CONTRIBUTING.md) before you change anything: its rules for setup, tests and commits apply to agents too.

## Layout

Cargo workspace:

- `crates/geg-gastro-core`: the client for the GEG Gastro ordering portal
  (<https://www.bestellung-geggastro.de>): login, the parsers of its pages,
  the model, configuration and credentials.
- `crates/geg-gastro-sim`: fake ordering portal for tests, with synthetic
  data only.
- `crates/geg-gastro`: the binary (CLI and `geg-gastro mcp`).

The release notes scripts are `.github/scripts/release-notes-*.py`.
