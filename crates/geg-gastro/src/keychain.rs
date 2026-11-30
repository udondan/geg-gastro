//! The password in the keychain of the system, under the service
//! [`KEYCHAIN_SERVICE`] and the username of the portal: `geg-gastro login`
//! asks for it, checks it and stores it, `geg-gastro logout` removes it.
//!
//! Without the feature `keychain`, as in the container, the login comes from
//! `GEG_GASTRO_USERNAME` and `GEG_GASTRO_PASSWORD` only. The tests do not
//! touch the keychain of the machine, so coverage leaves this file out.

use std::io::Write;

use geg_gastro_core::{Config, Keychain};
#[cfg(feature = "keychain")]
use geg_gastro_core::{GegGastro, KEYCHAIN_SERVICE, config::Settings, no_keychain};

use crate::output::Format;
#[cfg(feature = "keychain")]
use crate::output::{self, Done};

/// The keychain of the system.
#[cfg(feature = "keychain")]
pub(crate) fn keychain() -> Keychain {
    std::sync::Arc::new(|username| match entry(username)?.get_password() {
        Ok(password) => Ok(Some(password)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(failed(&error)),
    })
}

#[cfg(not(feature = "keychain"))]
pub(crate) fn keychain() -> Keychain {
    geg_gastro_core::no_keychain()
}

#[cfg(feature = "keychain")]
fn entry(username: &str) -> Result<keyring::Entry, geg_gastro_core::Error> {
    keyring::Entry::new(KEYCHAIN_SERVICE, username).map_err(|error| failed(&error))
}

#[cfg(feature = "keychain")]
fn failed(error: &keyring::Error) -> geg_gastro_core::Error {
    geg_gastro_core::Error::Keychain(error.to_string())
}

/// Asks on stderr and reads a line of stdin.
#[cfg(feature = "keychain")]
fn ask(prompt: &str) -> anyhow::Result<String> {
    use std::io::BufRead as _;
    eprint!("{prompt}");
    std::io::stderr().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

/// Asks for the username, unless given or configured, and for the password,
/// without echo on a terminal, else as a line of stdin. Logs in with them
/// and only then stores the password in the keychain and the username in
/// the configuration file.
#[cfg(feature = "keychain")]
pub(crate) async fn login(
    config: Config,
    username: Option<String>,
    format: Format,
    out: &mut impl Write,
) -> anyhow::Result<()> {
    use std::io::IsTerminal as _;
    let username = match username.or_else(|| config.username.clone()) {
        Some(username) => username,
        None => ask("Username: ")?,
    };
    let username = username.trim().to_owned();
    anyhow::ensure!(!username.is_empty(), "the username is empty");
    let password = if std::io::stdin().is_terminal() {
        rpassword::prompt_password(format!("Password for {username}: "))?
    } else {
        ask("")?
    };
    anyhow::ensure!(!password.is_empty(), "the password is empty");
    let check = Config {
        username: Some(username.clone()),
        password: Some(password.clone()),
        ..config
    };
    GegGastro::new(check, no_keychain())?.login().await?;
    entry(&username)?
        .set_password(&password)
        .map_err(|error| failed(&error))?;
    let path = crate::settings::path()?;
    let mut settings = Settings::load(&path).map_err(geg_gastro_core::Error::from)?;
    if settings.username.as_deref() != Some(username.as_str()) {
        settings
            .set("username", Some(&username))
            .and_then(|()| settings.save(&path))
            .map_err(geg_gastro_core::Error::from)?;
    }
    let done = Done {
        message: format!("logged in as {username}; the password is in the keychain"),
        username: Some(username),
        file: None,
    };
    output::show(&done, format, out, Done::text)
}

#[cfg(not(feature = "keychain"))]
pub(crate) async fn login(
    _config: Config,
    _username: Option<String>,
    _format: Format,
    _out: &mut impl Write,
) -> anyhow::Result<()> {
    Err(without())
}

/// Removes the password of the configured username from the keychain.
#[cfg(feature = "keychain")]
pub(crate) fn logout(config: &Config, format: Format, out: &mut impl Write) -> anyhow::Result<()> {
    let username = config
        .username
        .clone()
        .ok_or(geg_gastro_core::Error::CredentialsMissing)?;
    match entry(&username)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(error) => return Err(failed(&error).into()),
    }
    let done = Done {
        message: format!("removed the password of {username} from the keychain"),
        username: Some(username),
        file: None,
    };
    output::show(&done, format, out, Done::text)
}

#[cfg(not(feature = "keychain"))]
pub(crate) fn logout(
    _config: &Config,
    _format: Format,
    _out: &mut impl Write,
) -> anyhow::Result<()> {
    Err(without())
}

#[cfg(not(feature = "keychain"))]
fn without() -> anyhow::Error {
    anyhow::anyhow!(
        "this build of geg-gastro has no keychain: set GEG_GASTRO_USERNAME and GEG_GASTRO_PASSWORD"
    )
}
