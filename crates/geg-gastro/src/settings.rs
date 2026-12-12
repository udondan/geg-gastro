//! `geg-gastro config`: the configuration file and the settings in effect.

use std::io::Write;
use std::path::PathBuf;

use anyhow::Context as _;
use geg_gastro_core::Config;
use geg_gastro_core::config::Settings;
use serde::Serialize;

use crate::ConfigCommand;
use crate::output::{self, Format};

/// The settings in effect. Never the password, only where it comes from.
#[derive(Debug, Serialize)]
struct Shown {
    /// The configuration file.
    file: Option<String>,
    username: Option<String>,
    /// `environment` or `keychain`, `None` if there is none.
    password: Option<&'static str>,
    base_url: String,
    timeout_seconds: u64,
    /// The file of the session, `None` if it is off.
    session_file: Option<String>,
}

pub(crate) fn path() -> anyhow::Result<PathBuf> {
    Settings::path(&crate::env)
        .context("the home directory is unknown: set GEG_GASTRO_CONFIG to the configuration file")
}

pub(crate) fn run(
    command: ConfigCommand,
    config: &Config,
    format: Format,
    out: &mut impl Write,
) -> anyhow::Result<()> {
    match command {
        ConfigCommand::Show => {
            let password = if config.password.is_some() {
                Some("environment")
            } else if cfg!(feature = "keychain") && config.username.is_some() {
                Some("keychain")
            } else {
                None
            };
            let shown = Shown {
                file: Settings::path(&crate::env).map(|path| path.display().to_string()),
                username: config.username.clone(),
                password,
                base_url: config.base_url.clone(),
                timeout_seconds: config.timeout.as_secs(),
                session_file: crate::session_file().map(|path| path.display().to_string()),
            };
            output::show(&shown, format, out, show)
        }
        ConfigCommand::Path => Ok(writeln!(out, "{}", path()?.display())?),
        ConfigCommand::Get { key } => {
            let value = Settings::load(&path()?)
                .and_then(|settings| settings.get(&key))
                .map_err(geg_gastro_core::Error::from)?;
            if let Some(value) = value {
                writeln!(out, "{value}")?;
            }
            Ok(())
        }
        ConfigCommand::Set { key, value } => change(&key, Some(&value), out),
        ConfigCommand::Unset { key } => change(&key, None, out),
    }
}

/// Sets or unsets a value in the file.
pub(crate) fn change(key: &str, value: Option<&str>, out: &mut impl Write) -> anyhow::Result<()> {
    let path = path()?;
    let mut settings = Settings::load(&path).map_err(geg_gastro_core::Error::from)?;
    settings
        .set(key, value)
        .and_then(|()| settings.save(&path))
        .map_err(geg_gastro_core::Error::from)?;
    let verb = if value.is_some() { "set" } else { "unset" };
    writeln!(out, "{verb} {key} in {}", path.display())?;
    Ok(())
}

fn show(shown: &Shown, out: &mut impl Write) -> anyhow::Result<()> {
    let unset = || "(unset)".to_owned();
    let rows = [
        ("file", shown.file.clone().unwrap_or_else(unset)),
        ("username", shown.username.clone().unwrap_or_else(unset)),
        (
            "password",
            shown
                .password
                .map_or_else(|| "(none)".to_owned(), |from| format!("from the {from}")),
        ),
        ("base_url", shown.base_url.clone()),
        ("timeout_seconds", shown.timeout_seconds.to_string()),
        (
            "session_file",
            shown
                .session_file
                .clone()
                .unwrap_or_else(|| "(off)".to_owned()),
        ),
    ];
    for (key, value) in rows {
        writeln!(out, "{key:<16} {value}")?;
    }
    Ok(())
}
