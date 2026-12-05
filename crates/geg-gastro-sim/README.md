# geg-gastro-sim

A fake GEG Gastro ordering portal for tests. It serves synthetic data on the
loopback interface, so a client can be tested end to end without an account
and without sending anything to the real portal.

```rust
let sim = geg_gastro_sim::Sim::start().await?;
// Point the client at sim.url() and log in with
// geg_gastro_sim::USERNAME and geg_gastro_sim::PASSWORD.
sim.inject(geg_gastro_sim::Injection::RejectLogin);
assert!(sim.requests().is_empty());
```

- **The account** has two children, "Muster, Max" (11111) and
  "Muster, Mia" (22222), menus for the weeks 2026-W49 to 2026-W52, a
  holiday week 2026-W53, orders, 45 bookings, three invoices with their
  PDF documents, and standing orders.
- **The login** works like that of the portal: a CSRF token from the login
  page and its cookie, a `Referer`, then a session cookie.
- **The time** of the portal is Monday 2026-11-30, 7 o'clock, unless
  `set_now` changes it. It decides the deadlines.
- **`inject`** makes the portal fail once: an expired session, a rejected
  login, an HTTP status, a page without its content, or a slow answer.
- **`requests`** tells what a client sent, like the path, the form and the
  User-Agent.

## Versioning

`geg-gastro-sim` follows [Semantic Versioning](https://semver.org) from
1.0.0: a breaking change of its public API comes with a new major version
only.

Part of [geg-gastro](https://github.com/udondan/geg-gastro).
