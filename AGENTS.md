# Notes for coding agents

Read [CONTRIBUTING.md](CONTRIBUTING.md) first: its rules for setup, tests and commits apply to agents too.

@CONTRIBUTING.md

## Layout

Cargo workspace:

- `crates/geg-gastro-core`: the client for the GEG Gastro ordering portal
  (<https://www.bestellung-geggastro.de>): login, the parsers of its pages,
  the model, configuration and credentials.
- `crates/geg-gastro-sim`: fake ordering portal for tests, with synthetic
  data only.
- `crates/geg-gastro`: the binary (CLI and `geg-gastro mcp`).

The release notes scripts are `.github/scripts/release-notes-*.py`.
