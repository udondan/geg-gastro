//! `geg-gastro`: CLI and MCP server for school meal orders on GEG Gastro.

mod completion;
mod confirm;
mod keychain;
mod logging;
mod mcp;
mod output;
mod settings;
mod text;

use std::io::{self, IsTerminal as _, Write as _};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Context as _;
use clap::{ArgAction, Args, CommandFactory as _, Parser, Subcommand};
use geg_gastro_core::config::Settings;
use geg_gastro_core::{Config, GegGastro, MenuQuery, Period, WeekId};
use jiff::civil::Date;

use crate::output::{Done, Format};

/// School meal orders on GEG Gastro: menu, orders, balance and invoices.
///
/// Reads the ordering portal <https://www.bestellung-geggastro.de> with the
/// login of a family. The login comes from `GEG_GASTRO_USERNAME` and
/// `GEG_GASTRO_PASSWORD`, or from `geg-gastro login`, which stores the
/// password in the keychain of the system. A child is given by its number
/// or a part of its name.
#[derive(Debug, Parser)]
#[command(name = "geg-gastro", version, about)]
struct Cli {
    #[command(flatten)]
    global: Global,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Args)]
struct Global {
    /// How to print results: text, JSON or YAML.
    ///
    /// JSON is the default when the output is not a terminal. Errors are
    /// printed in the same format on stderr.
    #[arg(short, long, global = true, value_enum, env = "GEG_GASTRO_OUTPUT")]
    output: Option<Format>,
    /// Log the requests to stderr: -v, -vv.
    ///
    /// `GEG_GASTRO_LOG` sets the level instead, like `debug`, and
    /// `GEG_GASTRO_LOG_FILE` writes the log to a file too. The log never
    /// holds the password or the cookies.
    #[arg(short, long, global = true, action = ArgAction::Count)]
    verbose: u8,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Store the login in the keychain of the system, after checking it.
    ///
    /// Asks for the username, unless given or configured, and for the
    /// password. Without a terminal, the password is read as a line of
    /// stdin.
    Login {
        /// The username of the portal, an email address.
        #[arg(long)]
        username: Option<String>,
        /// Only check the login in effect, and store nothing.
        #[arg(long, conflicts_with = "username")]
        check: bool,
    },
    /// Remove the stored session, and the password from the keychain.
    ///
    /// Without a keychain, as in the container, only removes the session.
    Logout,
    /// The balance and the children.
    Account,
    /// The menu of a week, with what is ordered and the deadlines.
    Menu {
        /// The ISO week, like 2026-W50. Default: the first week the portal
        /// offers.
        #[arg(long, value_parser = week)]
        week: Option<WeekId>,
        /// Only this day, like 2026-12-01.
        #[arg(long, value_parser = date)]
        date: Option<Date>,
        /// Only this child: its number or a part of its name.
        #[arg(long)]
        child: Option<String>,
    },
    /// The ordered meals in a period, by default from today for 30 days.
    Orders {
        /// The first day, like 2026-12-01.
        #[arg(long, value_parser = date)]
        from: Option<Date>,
        /// The last day.
        #[arg(long, value_parser = date)]
        to: Option<Date>,
        /// Only this child: its number or a part of its name.
        #[arg(long)]
        child: Option<String>,
    },
    /// The bookings of the balance, by default of the last 30 days.
    Ledger {
        /// The first day, like 2026-11-01.
        #[arg(long, value_parser = date)]
        from: Option<Date>,
        /// The last day.
        #[arg(long, value_parser = date)]
        to: Option<Date>,
    },
    /// List and download the invoices.
    #[command(subcommand)]
    Invoices(InvoicesCommand),
    /// The standing orders of the children (read only).
    Subscription,
    /// Order a meal, which costs money.
    ///
    /// Reads the menu first and sends nothing unless the portal offers the
    /// order: one meal a child a day, before the deadline. Asks before
    /// ordering; without a terminal, `--yes` is needed.
    Order {
        /// The day, like 2026-12-01.
        #[arg(value_parser = date)]
        date: Date,
        /// The menu line, like Veggie: its name or a part of it.
        line: String,
        /// The child: its number or a part of its name.
        #[arg(long)]
        child: String,
        /// Order without asking.
        #[arg(short, long)]
        yes: bool,
    },
    /// Cancel the meal of a child on a day, which refunds it.
    ///
    /// Asks before cancelling; without a terminal, `--yes` is needed. A meal
    /// that cannot be ordered again once cancelled, because the deadline to
    /// order has passed, is only cancelled with `--final`.
    Cancel {
        /// The day, like 2026-12-01.
        #[arg(value_parser = date)]
        date: Date,
        /// The child: its number or a part of its name.
        #[arg(long)]
        child: String,
        /// Cancel without asking.
        #[arg(short, long)]
        yes: bool,
        /// Cancel even if the meal cannot be ordered again.
        #[arg(long = "final")]
        allow_final: bool,
    },
    /// Show and change the configuration file.
    #[command(subcommand)]
    Config(ConfigCommand),
    /// Serve the tools as an MCP server, on stdin and stdout.
    ///
    /// The tools `geg_account`, `geg_menu`, `geg_orders`, `geg_ledger`,
    /// `geg_invoices` and `geg_subscription` read; `geg_order` and
    /// `geg_cancel` order and cancel meals. Without a login, the server
    /// starts and every tool returns `credentials_missing`.
    Mcp {
        /// Serve streamable HTTP at `/mcp` on this address instead, by
        /// default 127.0.0.1:8080. Needs a bearer token of at least 16
        /// characters in `GEG_GASTRO_MCP_TOKEN`.
        #[arg(long, value_name = "ADDR", num_args = 0..=1, default_missing_value = "127.0.0.1:8080")]
        http: Option<SocketAddr>,
    },
    /// Print the completion script for a shell.
    ///
    /// The script calls `geg-gastro` from the `PATH` on every completion,
    /// which never contacts the portal. Load the script from geg-gastro
    /// when the shell starts, as shown below, so that it follows updates.
    #[command(after_help = completion::INSTALL)]
    Completion {
        /// The shell, by name or by path like `$SHELL`.
        #[arg(value_parser = completion::ShellParser, env = "SHELL", hide_env_values = true, allow_hyphen_values = true)]
        shell: completion::Shell,
    },
}

#[derive(Debug, Subcommand)]
enum InvoicesCommand {
    /// The invoices, newest first.
    List,
    /// Save the PDF document of an invoice.
    Download {
        /// The name of the invoice, like `Rechnung_2026_10_1234.pdf`.
        name: String,
        /// Where to save it. Default: the name in the current directory.
        #[arg(long)]
        file: Option<PathBuf>,
        /// Replace the file if it exists.
        #[arg(long)]
        force: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ConfigCommand {
    /// The settings in effect, with the environment variables applied.
    Show,
    /// The path of the configuration file.
    Path,
    /// One value of the configuration file. Prints nothing if it is unset.
    Get {
        #[arg(value_parser = clap::builder::PossibleValuesParser::new(Settings::KEYS))]
        key: String,
    },
    /// Set a value in the configuration file.
    Set {
        #[arg(value_parser = clap::builder::PossibleValuesParser::new(Settings::KEYS))]
        key: String,
        value: String,
    },
    /// Remove a value from the configuration file, so that its default
    /// applies.
    Unset {
        #[arg(value_parser = clap::builder::PossibleValuesParser::new(Settings::KEYS))]
        key: String,
    },
}

/// Parses an ISO week, like `2026-W50`.
pub(crate) fn week(input: &str) -> Result<WeekId, String> {
    WeekId::parse(input.trim()).ok_or_else(|| format!("{input:?} is not a week like 2026-W50"))
}

/// Parses a day, like `2026-12-01`.
pub(crate) fn date(input: &str) -> Result<Date, String> {
    input
        .trim()
        .parse()
        .map_err(|_| format!("{input:?} is not a day like 2026-12-01"))
}

/// The environment variables.
pub(crate) fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    completion::complete(Cli::command);
    let cli = Cli::parse();
    let format = cli
        .global
        .output
        .unwrap_or_else(|| Format::for_terminal(io::stdout().is_terminal()));
    let result = match logging::init(cli.global.verbose) {
        Ok(()) => run(cli.command, format).await,
        Err(error) => Err(error),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = io::stdout().flush();
            let body = output::failure(&error);
            let stderr = &mut io::stderr().lock();
            let _ = match format {
                Format::Text => text::error(&body, stderr),
                Format::Json => output::json(&body, stderr),
                Format::Yaml => output::yaml(&body, stderr),
            };
            ExitCode::FAILURE
        }
    }
}

fn config() -> anyhow::Result<Config> {
    Ok(Config::load(&env).map_err(geg_gastro_core::Error::from)?)
}

/// The file of the session, `None` if it is off.
pub(crate) fn session_file() -> Option<PathBuf> {
    geg_gastro_core::session::path(&env)
}

/// The client, with the login from the environment or the keychain, and the
/// stored session.
fn service() -> anyhow::Result<GegGastro> {
    Ok(GegGastro::new(config()?, keychain::keychain())?.with_session_file(session_file()))
}

/// Removes the stored session and the password of the configured username.
fn logout(format: Format, out: &mut impl io::Write) -> anyhow::Result<()> {
    let config = config()?;
    let session = match session_file() {
        Some(path) => geg_gastro_core::session::remove(&path)
            .with_context(|| format!("cannot remove the session {}", path.display()))?,
        None => false,
    };
    let username = keychain::logout(&config)?;
    let done = Done {
        message: logged_out(username.as_deref(), session),
        username,
        file: None,
    };
    output::show(&done, format, out, Done::text)
}

/// What `logout` removed: the password of `username`, the stored `session`.
fn logged_out(username: Option<&str>, session: bool) -> String {
    match (username, session) {
        (Some(username), true) => {
            format!("removed the password of {username} from the keychain and the stored session")
        }
        (Some(username), false) => format!("removed the password of {username} from the keychain"),
        (None, true) => "removed the stored session".to_owned(),
        (None, false) => "no stored session to remove".to_owned(),
    }
}

async fn run(command: Command, format: Format) -> anyhow::Result<()> {
    // Not locked: the MCP server writes to stdout itself.
    let out = &mut io::stdout();
    match command {
        Command::Login {
            username: None,
            check: true,
        } => {
            let config = config()?;
            let username = config.username.clone().unwrap_or_default();
            GegGastro::new(config, keychain::keychain())?
                .with_session_file(session_file())
                .login()
                .await?;
            let result = Done {
                message: format!("the login of {username} works"),
                username: Some(username),
                file: None,
            };
            output::show(&result, format, out, Done::text)
        }
        Command::Login { username, .. } => keychain::login(config()?, username, format, out).await,
        Command::Logout => logout(format, out),
        Command::Account => {
            let result = service()?.account().await?;
            output::show(&result, format, out, text::account)
        }
        Command::Menu { week, date, child } => {
            let query = MenuQuery { week, date, child };
            let result = service()?.menu(&query).await?;
            output::show(&result, format, out, text::menu)
        }
        Command::Orders { from, to, child } => {
            let period = Period { from, to };
            let result = service()?.orders(&period, child.as_deref()).await?;
            output::show(&result, format, out, text::orders)
        }
        Command::Ledger { from, to } => {
            let result = service()?.ledger(&Period { from, to }).await?;
            output::show(&result, format, out, text::ledger)
        }
        Command::Invoices(InvoicesCommand::List) => {
            let result = service()?.invoices().await?;
            output::show(&result, format, out, text::invoices)
        }
        Command::Invoices(InvoicesCommand::Download { name, file, force }) => {
            let file = file.unwrap_or_else(|| PathBuf::from(&name));
            let pdf = service()?.invoice_pdf(&name).await?;
            save(&file, &pdf, force)
                .with_context(|| format!("cannot save the invoice to {}", file.display()))?;
            let result = Done {
                message: format!("saved {name} to {}", file.display()),
                username: None,
                file: Some(file.display().to_string()),
            };
            output::show(&result, format, out, Done::text)
        }
        Command::Subscription => {
            let result = service()?.subscription().await?;
            output::show(&result, format, out, text::subscription)
        }
        Command::Order {
            date,
            line,
            child,
            yes,
        } => {
            if !yes {
                confirm::ask(&format!(
                    "Order {line} for {child} on {date}, which costs money?"
                ))?;
            }
            let result = service()?.order(&child, date, &line).await?;
            output::show(&result, format, out, text::change)
        }
        Command::Cancel {
            date,
            child,
            yes,
            allow_final,
        } => {
            if !yes {
                confirm::ask(&format!("Cancel the meal of {child} on {date}?"))?;
            }
            let result = service()?.cancel(&child, date, allow_final).await?;
            output::show(&result, format, out, text::change)
        }
        Command::Config(command) => settings::run(command, &config()?, format, out),
        Command::Completion { shell } => Ok(completion::script(shell, out)?),
        Command::Mcp { http } => {
            let service = service().map_err(|error| output::failure(&error));
            match http {
                Some(address) => mcp::http(service, address, env(mcp::ENV_TOKEN)).await,
                None => mcp::stdio(service).await,
            }
        }
    }
}

/// Writes `data` to a new file, or over an existing one with `force`.
fn save(path: &std::path::Path, data: &[u8], force: bool) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true);
    if force {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    options.open(path)?.write_all(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_the_commands() {
        Cli::command().debug_assert();
    }

    #[test]
    fn parses_weeks_and_days() {
        assert_eq!(
            week(" 2026-W50").unwrap().path(),
            WeekId::parse("2026-W50").unwrap().path()
        );
        assert!(week("2026-W54").unwrap_err().contains("2026-W50"));
        assert_eq!(date("2026-12-01").unwrap().to_string(), "2026-12-01");
        assert!(date("01.12.2026").is_err());
    }

    #[test]
    fn tells_what_logout_removed() {
        assert_eq!(
            logged_out(Some("a@example.org"), true),
            "removed the password of a@example.org from the keychain and the stored session"
        );
        assert_eq!(
            logged_out(Some("a@example.org"), false),
            "removed the password of a@example.org from the keychain"
        );
        assert_eq!(logged_out(None, true), "removed the stored session");
        assert_eq!(logged_out(None, false), "no stored session to remove");
    }
}
