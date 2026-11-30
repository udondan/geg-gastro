# geg-gastro

[![Release](https://img.shields.io/github/v/release/udondan/geg-gastro?filter=geg-gastro-v*&label=release)](https://github.com/udondan/geg-gastro/releases/latest)
[![Docker](https://img.shields.io/docker/v/udondan/geg-gastro?sort=semver&label=docker)](https://hub.docker.com/r/udondan/geg-gastro)
[![udondan/geg-gastro MCP server](https://glama.ai/mcp/servers/udondan/geg-gastro/badges/score.svg)](https://glama.ai/mcp/servers/udondan/geg-gastro)
[![CI](https://github.com/udondan/geg-gastro/actions/workflows/test.yml/badge.svg?branch=main)](https://github.com/udondan/geg-gastro/actions/workflows/test.yml)
[![codecov](https://codecov.io/gh/udondan/geg-gastro/graph/badge.svg)](https://codecov.io/gh/udondan/geg-gastro)
[![Maintainability](https://qlty.sh/gh/udondan/projects/geg-gastro/maintainability.svg)](https://qlty.sh/gh/udondan/projects/geg-gastro)
[![License](https://img.shields.io/github/license/udondan/geg-gastro)](https://github.com/udondan/geg-gastro/blob/main/LICENSE)

CLI and MCP server for school meal orders on the
[GEG Gastro ordering portal](https://www.bestellung-geggastro.de): the menu,
orders, balance, invoices, participants and standing orders of an account,
and ordering and cancelling meals.

Work in progress: the first release is 1.0.0.

## Crates

| Crate | Description | crates.io | docs.rs |
| --- | --- | --- | --- |
| `geg-gastro` | The CLI and MCP server | [![crates.io][geg-gastro-crate-badge]][geg-gastro-crate] | |
| `geg-gastro-core` | Client for the ordering portal | [![crates.io][geg-gastro-core-crate-badge]][geg-gastro-core-crate] | [![docs.rs][geg-gastro-core-docs-badge]][geg-gastro-core-docs] |
| `geg-gastro-sim` | Fake ordering portal for tests | [![crates.io][geg-gastro-sim-crate-badge]][geg-gastro-sim-crate] | [![docs.rs][geg-gastro-sim-docs-badge]][geg-gastro-sim-docs] |

[geg-gastro-crate-badge]: https://img.shields.io/crates/v/geg-gastro?label=
[geg-gastro-crate]: https://crates.io/crates/geg-gastro
[geg-gastro-core-crate-badge]: https://img.shields.io/crates/v/geg-gastro-core?label=
[geg-gastro-core-crate]: https://crates.io/crates/geg-gastro-core
[geg-gastro-core-docs-badge]: https://img.shields.io/docsrs/geg-gastro-core?label=
[geg-gastro-core-docs]: https://docs.rs/geg-gastro-core
[geg-gastro-sim-crate-badge]: https://img.shields.io/crates/v/geg-gastro-sim?label=
[geg-gastro-sim-crate]: https://crates.io/crates/geg-gastro-sim
[geg-gastro-sim-docs-badge]: https://img.shields.io/docsrs/geg-gastro-sim?label=
[geg-gastro-sim-docs]: https://docs.rs/geg-gastro-sim

## Disclaimer

This project is not affiliated with GEG Gastro or the operator of the
ordering portal. It reads the portal's web pages, which can change at any
time.

## Security and contributing

See [SECURITY.md](https://github.com/udondan/geg-gastro/blob/main/SECURITY.md)
and [CONTRIBUTING.md](https://github.com/udondan/geg-gastro/blob/main/CONTRIBUTING.md).

## License

[MIT](https://github.com/udondan/geg-gastro/blob/main/LICENSE)
