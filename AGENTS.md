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

## Documentation

- When a change touches what the docs describe, update every document that
  describes it in the same change: README.md, SECURITY.md,
  skills/geg-gastro/SKILL.md and DOCKERHUB.md (see CONTRIBUTING.md).
- DOCKERHUB.md is the page on Docker Hub, set by the publish workflow on
  every release. Keep its quick start, variables, commands, MCP tools and
  tags in step with the README. Docker Hub takes at most 25,000 bytes, and
  every link must be an absolute URL.
