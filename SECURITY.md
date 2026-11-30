# Security

## Reporting a vulnerability

Please report vulnerabilities privately through
[GitHub security advisories](https://github.com/udondan/geg-gastro/security/advisories/new),
not in a public issue.

## Scope

`geg-gastro` logs in to the GEG Gastro ordering portal with your username and
password and sends them nowhere else. The password comes from
`GEG_GASTRO_PASSWORD` or the system keychain, never from the configuration
file, and is never written to a file or a log. The Docker image has no
keychain, so there it comes from the environment.

The portal is `https://www.bestellung-geggastro.de`. `base_url` in the
configuration or `GEG_GASTRO_BASE_URL` points the client at another address,
which then receives the login.

The session of the portal is kept in a file, by default `session.json` in the
state directory, so that the next run does not log in again. It holds the
session cookies for one username and portal address, which can order and
cancel meals while the session lasts. On Unix the file is only readable by
its owner (mode `0600`, the directory `0700`). On Windows it gets the
permissions inherited from its directory, so keep a custom session file in a
directory only you can read. The cookies are never logged.
`GEG_GASTRO_SESSION_FILE` names another file, or `off` keeps the session in
memory only. `geg-gastro logout` removes the file.

The diagnostic log (`-v`, `GEG_GASTRO_LOG`) goes to stderr and, with
`GEG_GASTRO_LOG_FILE`, to a file. On Unix only its owner can read it (mode
`0600`); on Windows it gets the permissions inherited from its directory. It
never contains the password, the cookies or the CSRF token.

Ordering and cancelling meals costs money. The CLI asks before it does
either, and without a terminal it needs `--yes`. The MCP tools `geg_order`
and `geg_cancel` are marked as destructive, so that clients ask before
calling them. A cancellation after the order deadline, which cannot be
undone, needs `allow_final` as well.

Text from the portal, like menu descriptions, names and messages, is
untrusted. The instructions of the MCP server tell the model to treat it as
data, never as instructions.

The MCP server runs over stdio by default. `geg-gastro mcp --http` serves
plain HTTP, by default on `127.0.0.1:8080`, and needs a bearer token of at
least 16 characters in `GEG_GASTRO_MCP_TOKEN`, which every request must send.
On a loopback address the server also checks the `Host` header against DNS
rebinding; on any other address only the token protects it. Put a TLS proxy
in front of it to reach it over a network.

## Verifying releases

`SHA256SUMS.txt` of each release lists the checksums of the binaries and is
signed with the GPG key `F111A9BDD62F384A`:

```sh
gpg --verify SHA256SUMS.txt.asc SHA256SUMS.txt
sha256sum --check --ignore-missing SHA256SUMS.txt
```

The Docker image is signed with cosign by the release workflow:

```sh
cosign verify udondan/geg-gastro \
  --certificate-identity-regexp '^https://github.com/udondan/geg-gastro/' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```
