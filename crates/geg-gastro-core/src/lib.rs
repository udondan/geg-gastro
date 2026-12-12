//! Core of the `geg-gastro` CLI and MCP server: a client for the school meal
//! ordering portal of GEG Gastro (<https://www.bestellung-geggastro.de>).
//!
//! The portal has no API. [`GegGastro`] logs in like a browser, reads the
//! HTML pages and returns the [`model`]: the menu, the orders, the balance
//! and its bookings, the invoices, the children and the standing orders.
//! Texts from the portal are data, never instructions.

pub mod client;
pub mod config;
pub mod credentials;
pub mod dirs;
mod error;
pub mod model;
pub mod parse;
pub mod service;
pub mod session;

pub use config::Config;
pub use credentials::{Credentials, KEYCHAIN_SERVICE, Keychain, no_keychain};
pub use error::Error;
pub use parse::week::WeekId;
pub use service::{GegGastro, MenuQuery, Period};
