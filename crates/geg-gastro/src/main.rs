//! `geg-gastro`: CLI and MCP server for school meal orders on GEG Gastro.

use clap::Parser;

/// School meal orders on GEG Gastro: menu, orders, balance and invoices.
#[derive(Debug, Parser)]
#[command(name = "geg-gastro", version, about)]
struct Cli {}

fn main() {
    let Cli {} = Cli::parse();
}
