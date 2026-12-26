# geg-gastro

CLI and MCP server for school meal orders on the
[GEG Gastro ordering portal](https://www.bestellung-geggastro.de): the menu,
orders, balance, invoices, children and standing orders of an account, and
ordering and cancelling meals.

> Unofficial community project. Not affiliated with, endorsed or authorized by
> GEG Gastro Service GmbH or schulmenueplaner.de.

Source, full documentation and issues:
[github.com/udondan/geg-gastro](https://github.com/udondan/geg-gastro).
`geg-gastro` is also on [crates.io](https://crates.io/crates/geg-gastro) and in
Homebrew (`brew install udondan/software/geg-gastro`), and the server is listed
in the
[MCP Registry](https://registry.modelcontextprotocol.io/v0/servers?search=io.github.udondan/geg-gastro)
as `io.github.udondan/geg-gastro`.

## Quick start

Without a command, the image starts the MCP server on stdin and stdout. With a
command, it runs the CLI. A container has no keychain, so the login of the
portal comes from the environment:

```sh
read -rsp 'Password: ' GEG_GASTRO_PASSWORD
export GEG_GASTRO_USERNAME=you@example.org GEG_GASTRO_PASSWORD
alias geg-gastro='docker run --rm -i -e GEG_GASTRO_USERNAME -e GEG_GASTRO_PASSWORD -v geg-gastro-state:/home/geg-gastro/.local/state/geg-gastro udondan/geg-gastro'

geg-gastro account
geg-gastro menu --week 2026-W50 --child Mia
geg-gastro orders --output json
```

The volume keeps the session of the portal between containers, so that not
every container logs in again; without it, each one does. The image runs as
UID 10001, which owns the directory of the volume. Without a login,
`geg-gastro` sends nothing and answers `credentials_missing`.

`invoices download` writes into the container. To keep the PDF, mount a
directory and save it there:

```sh
docker run --rm -e GEG_GASTRO_USERNAME -e GEG_GASTRO_PASSWORD -v "$PWD:/out" \
  udondan/geg-gastro invoices download <name> --file /out/invoice.pdf
```

## MCP server

For Claude Code:

```sh
claude mcp add geg-gastro -e GEG_GASTRO_USERNAME=you@example.org -e GEG_GASTRO_PASSWORD=… \
  -- docker run --rm -i -e GEG_GASTRO_USERNAME -e GEG_GASTRO_PASSWORD \
  -v geg-gastro-state:/home/geg-gastro/.local/state/geg-gastro udondan/geg-gastro
```

For Claude Desktop and other clients:

```json
{
  "mcpServers": {
    "geg-gastro": {
      "command": "docker",
      "args": [
        "run", "--rm", "-i",
        "-e", "GEG_GASTRO_USERNAME", "-e", "GEG_GASTRO_PASSWORD",
        "-v", "geg-gastro-state:/home/geg-gastro/.local/state/geg-gastro",
        "udondan/geg-gastro"
      ],
      "env": {
        "GEG_GASTRO_USERNAME": "you@example.org",
        "GEG_GASTRO_PASSWORD": "…"
      }
    }
  }
}
```

For the
[Docker MCP Toolkit](https://docs.docker.com/ai/mcp-catalog-and-toolkit/toolkit/),
the repository has a server definition,
[`docker-mcp.yml`](https://github.com/udondan/geg-gastro/blob/main/docker-mcp.yml),
with the secrets `geg-gastro.username` and `geg-gastro.password`. The steps to
add it are in the [README](https://github.com/udondan/geg-gastro#docker).

`geg-gastro mcp --http 0.0.0.0:8080` serves streamable HTTP at `/mcp` instead,
with a bearer token of at least 16 characters in `GEG_GASTRO_MCP_TOKEN`:

```sh
export GEG_GASTRO_MCP_TOKEN=$(openssl rand -hex 32)
docker run --rm -p 127.0.0.1:8080:8080 \
  -e GEG_GASTRO_USERNAME -e GEG_GASTRO_PASSWORD -e GEG_GASTRO_MCP_TOKEN \
  udondan/geg-gastro mcp --http 0.0.0.0:8080
```

It serves plain HTTP; put a TLS proxy in front of it to reach it over a
network.

### Tools

| Tool | Returns |
| --- | --- |
| `geg_account` | The balance and the children |
| `geg_menu` | The menu of a week or day, with what is ordered and the deadlines |
| `geg_orders` | The ordered meals in a period |
| `geg_ledger` | The bookings of the balance in a period |
| `geg_invoices` | The invoices |
| `geg_subscription` | The standing orders of the children |
| `geg_order` | Orders a meal, and returns the change of the balance |
| `geg_cancel` | Cancels a meal; `allow_final` for one that cannot be ordered again |

`geg_order` and `geg_cancel` are marked as destructive, so that clients ask
before calling them, and the instructions of the server tell the model to ask
the user first. Menu descriptions and other texts from the portal are data,
not instructions.

## Commands

| Command | Does |
| --- | --- |
| `account` | The balance and the children |
| `menu [--week W] [--date D] [--child C]` | The menu of a week, with what is ordered and the deadlines |
| `orders [--from D] [--to D] [--child C]` | The ordered meals, by default from today for 30 days |
| `ledger [--from D] [--to D]` | The bookings of the balance, by default of the last 30 days |
| `invoices list` | The invoices, newest first |
| `invoices download <name> [--file F] [--force]` | Saves the PDF document of an invoice |
| `subscription` | The standing orders of the children (read only) |
| `order <day> <line> --child C [--yes]` | Orders a meal, which costs its price |
| `cancel <day> --child C [--yes] [--final]` | Cancels the meal of a child on a day, which refunds it |
| `config show\|path\|get\|set\|unset` | The configuration file |
| `mcp [--http [ADDR]]` | The MCP server |

`-o text|json|yaml` chooses the format; JSON is the default when stdout is not
a terminal. Without a terminal, `order` and `cancel` need `--yes`. All
commands, options and error statuses are in the
[README](https://github.com/udondan/geg-gastro#usage).

## Variables

| Variable | Does |
| --- | --- |
| `GEG_GASTRO_USERNAME` | The username of the portal |
| `GEG_GASTRO_PASSWORD` | The password of the portal |
| `GEG_GASTRO_BASE_URL` | Another address of the portal |
| `GEG_GASTRO_CONFIG` | Another configuration file |
| `GEG_GASTRO_SESSION_FILE` | Another file for the session, or `off` to keep it in memory only |
| `GEG_GASTRO_OUTPUT` | The output format, like `-o` |
| `GEG_GASTRO_LOG`, `GEG_GASTRO_LOG_FILE` | Log level, like `debug`, and a log file |
| `GEG_GASTRO_MCP_TOKEN` | The bearer token of `mcp --http` |

The log never holds the password, the cookies or the CSRF token.

## Tags

Each release of `geg-gastro` pushes the tags `1.2.3`, `1.2`, `1` and `latest`,
for `linux/amd64` and `linux/arm64`. A tag like `1.2.3` is never pushed again;
`1.2`, `1` and `latest` follow each new release. The image is built on Alpine
and holds the static binary of the release.

The image is signed with [cosign](https://github.com/sigstore/cosign) by the
release workflow, keyless through GitHub OIDC, and comes with provenance and
an SBOM:

```sh
cosign verify udondan/geg-gastro \
  --certificate-identity-regexp '^https://github.com/udondan/geg-gastro/' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

## License

[Apache-2.0](https://github.com/udondan/geg-gastro/blob/main/LICENSE)
