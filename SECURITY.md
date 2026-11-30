# Security

## Reporting a vulnerability

Please report vulnerabilities privately through
[GitHub security advisories](https://github.com/udondan/geg-gastro/security/advisories/new),
not in a public issue.

## Scope

`geg-gastro` logs in to the GEG Gastro ordering portal with your username and
password and sends them nowhere else. It reads them from the environment or
from the system keychain and never writes the password to a file or a log.

The MCP server can order and cancel meals, which costs money. Its tools for
that are marked as destructive, so that clients ask before calling them.

Text from the portal, like menu descriptions and messages, is untrusted. The
MCP server marks it as data for the model, never as instructions.

The MCP server runs over stdio by default. Its HTTP transport needs a bearer
token and binds to loopback unless told otherwise.
