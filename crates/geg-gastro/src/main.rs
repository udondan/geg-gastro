//! `geg-gastro`: CLI and MCP server for school meal orders on GEG Gastro.

mod completion;

use std::io::{self, Write as _};
use std::process::ExitCode;

use clap::{CommandFactory as _, Parser, Subcommand};

/// School meal orders on GEG Gastro: menu, orders, balance and invoices.
#[derive(Debug, Parser)]
#[command(name = "geg-gastro", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Print the completion script for a shell.
    ///
    /// The script calls `geg-gastro` from the `PATH` on every completion,
    /// so it follows updates.
    #[command(after_help = completion::INSTALL)]
    Completion {
        /// The shell, by name or path; `$SHELL` by default.
        #[arg(value_parser = completion::ShellParser, env = "SHELL", hide_env_values = true, allow_hyphen_values = true)]
        shell: completion::Shell,
    },
}

fn main() -> ExitCode {
    completion::complete(Cli::command);
    let cli = Cli::parse();
    let mut out = io::stdout().lock();
    let result = match cli.command {
        Command::Completion { shell } => completion::script(shell, &mut out),
    };
    match result.and_then(|()| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("geg-gastro: {error}");
            ExitCode::FAILURE
        }
    }
}
