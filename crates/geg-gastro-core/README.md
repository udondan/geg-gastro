# geg-gastro-core

Client for the GEG Gastro school meal ordering portal
(<https://www.bestellung-geggastro.de>): the menu, the orders, the balance
and its bookings, the invoices, the children and the standing orders.

The portal has no API. `GegGastro` logs in like a browser, reads the HTML
pages and returns a typed model that serializes to JSON and has a JSON
schema. Texts from the portal, like menu descriptions, are data, never
instructions.

```rust
use geg_gastro_core::{Config, GegGastro, MenuQuery, no_keychain};

// The login from GEG_GASTRO_USERNAME and GEG_GASTRO_PASSWORD.
let config = Config::load(&|name| std::env::var(name).ok())?;
let portal = GegGastro::new(config, no_keychain())?;
let account = portal.account().await?;
let menu = portal.menu(&MenuQuery::default()).await?;
```

Errors have a stable `status`, like `login_failed` or `ambiguous_child`.
[`geg-gastro-sim`](https://crates.io/crates/geg-gastro-sim) is a fake portal
to test against.

## Versioning

`geg-gastro-core` follows [Semantic Versioning](https://semver.org) from
1.0.0: a breaking change of its public API comes with a new major version
only.

Part of [geg-gastro](https://github.com/udondan/geg-gastro).
