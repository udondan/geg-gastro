//! The configuration: the file, overridden by environment variables.
//!
//! ```toml
//! username = "me@example.org"
//! base_url = "https://www.bestellung-geggastro.de"
//! timeout_seconds = 20
//! ```
//!
//! The file is `config.toml` in the directory of [`dirs::config`], or the
//! one `GEG_GASTRO_CONFIG` names. `GEG_GASTRO_USERNAME` and
//! `GEG_GASTRO_BASE_URL` override the file. The password is never in the
//! file: it comes from `GEG_GASTRO_PASSWORD` or the keychain.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::dirs;

/// The portal.
pub const DEFAULT_BASE_URL: &str = "https://www.bestellung-geggastro.de";
pub const DEFAULT_TIMEOUT_SECONDS: u64 = 20;

/// The configuration file could not be read or written, or a value is
/// invalid.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot read {}", path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("{} is not a valid configuration", path.display())]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("cannot write {}", path.display())]
    Write { path: PathBuf, source: io::Error },
    #[error("unknown setting {0}, known are: {keys}", keys = Settings::KEYS.join(", "))]
    UnknownKey(String),
    #[error("invalid value for {key}: {reason}")]
    InvalidValue { key: String, reason: String },
}

/// The contents of the configuration file. Unset values take their default.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// The username of the portal, whose password is in the keychain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_seconds: Option<u64>,
}

impl Settings {
    /// The names of the settings, as in the file.
    pub const KEYS: &[&str] = &["username", "base_url", "timeout_seconds"];

    /// The file `GEG_GASTRO_CONFIG` names, else `config.toml` in
    /// [`dirs::config`]. `None` if the home directory is unknown.
    pub fn path(env: &impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
        variable(env, "GEG_GASTRO_CONFIG")
            .map(PathBuf::from)
            .or_else(|| dirs::config().map(|dir| dir.join("config.toml")))
    }

    /// Reads the file, or returns empty settings if it does not exist.
    pub fn load(path: &Path) -> Result<Self, Error> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => {
                return Err(Error::Read {
                    path: path.to_owned(),
                    source,
                });
            }
        };
        toml::from_str(&text).map_err(|source| Error::Parse {
            path: path.to_owned(),
            source,
        })
    }

    /// Writes the file, creating its directory if needed. Replaces the file
    /// at once, so a failed write leaves the old one intact.
    pub fn save(&self, path: &Path) -> Result<(), Error> {
        let write = |source| Error::Write {
            path: path.to_owned(),
            source,
        };
        let text = toml::to_string(self)
            .map_err(io::Error::other)
            .map_err(write)?;
        // A relative file name has an empty parent, which needs no creation.
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new(""))).map_err(write)?;
        let temporary = path.with_extension("toml.tmp");
        std::fs::write(&temporary, text).map_err(write)?;
        std::fs::rename(&temporary, path).map_err(write)
    }

    /// The value of a setting, as text. `None` if unset.
    pub fn get(&self, key: &str) -> Result<Option<String>, Error> {
        Ok(match key {
            "username" => self.username.clone(),
            "base_url" => self.base_url.clone(),
            "timeout_seconds" => self.timeout_seconds.map(|v| v.to_string()),
            _ => return Err(Error::UnknownKey(key.to_owned())),
        })
    }

    /// Sets a setting from text, or unsets it with `None`. Checks the value.
    pub fn set(&mut self, key: &str, value: Option<&str>) -> Result<(), Error> {
        let invalid = |reason: String| Error::InvalidValue {
            key: key.to_owned(),
            reason,
        };
        match key {
            "username" => {
                if value.is_some_and(|name| name.trim().is_empty()) {
                    return Err(invalid("must not be empty".to_owned()));
                }
                self.username = value.map(|name| name.trim().to_owned());
            }
            "base_url" => {
                if let Some(url) = value {
                    check_url(url).map_err(invalid)?;
                }
                self.base_url = value.map(str::to_owned);
            }
            "timeout_seconds" => {
                let seconds: Option<u64> = value
                    .map(|v| v.parse().map_err(|e| format!("{e}")))
                    .transpose()
                    .map_err(invalid)?;
                if seconds == Some(0) {
                    return Err(invalid("must be at least 1".to_owned()));
                }
                self.timeout_seconds = seconds;
            }
            _ => return Err(Error::UnknownKey(key.to_owned())),
        }
        Ok(())
    }
}

/// An `http` or `https` URL.
fn check_url(url: &str) -> Result<(), String> {
    let parsed = reqwest::Url::parse(url).map_err(|e| e.to_string())?;
    if matches!(parsed.scheme(), "http" | "https") {
        Ok(())
    } else {
        Err(format!("{url} is not an http or https URL"))
    }
}

/// A non-empty environment variable.
pub(crate) fn variable(env: &impl Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    env(name).filter(|value| !value.is_empty())
}

/// The configuration in effect.
#[derive(Clone, PartialEq, Eq)]
pub struct Config {
    /// From `GEG_GASTRO_USERNAME`, else from the file.
    pub username: Option<String>,
    /// From `GEG_GASTRO_PASSWORD` only; else the keychain has it.
    pub password: Option<String>,
    pub base_url: String,
    pub timeout: Duration,
    /// A fixed time from `GEG_GASTRO_NOW` (RFC 3339), for tests.
    pub now: Option<jiff::Timestamp>,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "***"))
            .field("base_url", &self.base_url)
            .field("timeout", &self.timeout)
            .field("now", &self.now)
            .finish()
    }
}

impl Config {
    /// Reads the file and applies the environment variables `env` returns.
    pub fn load(env: &impl Fn(&str) -> Option<String>) -> Result<Self, Error> {
        let settings = Settings::path(env)
            .map(|path| Settings::load(&path))
            .transpose()?
            .unwrap_or_default();
        Self::new(settings, env)
    }

    /// The settings with the environment variables `env` returns applied.
    pub fn new(settings: Settings, env: &impl Fn(&str) -> Option<String>) -> Result<Self, Error> {
        let base_url = variable(env, "GEG_GASTRO_BASE_URL")
            .or(settings.base_url)
            .unwrap_or_else(|| DEFAULT_BASE_URL.to_owned());
        check_url(&base_url).map_err(|reason| Error::InvalidValue {
            key: "base_url".to_owned(),
            reason,
        })?;
        let now = variable(env, "GEG_GASTRO_NOW")
            .map(|now| {
                now.parse().map_err(|e: jiff::Error| Error::InvalidValue {
                    key: "GEG_GASTRO_NOW".to_owned(),
                    reason: e.to_string(),
                })
            })
            .transpose()?;
        Ok(Self {
            username: variable(env, "GEG_GASTRO_USERNAME").or(settings.username),
            password: variable(env, "GEG_GASTRO_PASSWORD"),
            base_url: base_url.trim_end_matches('/').to_owned(),
            timeout: Duration::from_secs(
                settings.timeout_seconds.unwrap_or(DEFAULT_TIMEOUT_SECONDS),
            ),
            now,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    #[test]
    fn takes_defaults() {
        let config = Config::new(Settings::default(), &env(&[])).unwrap();
        assert_eq!(config.username, None);
        assert_eq!(config.password, None);
        assert_eq!(config.base_url, DEFAULT_BASE_URL);
        assert_eq!(config.timeout, Duration::from_secs(20));
        assert_eq!(config.now, None);
    }

    #[test]
    fn the_environment_wins() {
        let settings = Settings {
            username: Some("file@example.org".into()),
            base_url: Some("https://file.example.org/".into()),
            timeout_seconds: Some(5),
        };
        let config = Config::new(settings.clone(), &env(&[])).unwrap();
        assert_eq!(config.username.as_deref(), Some("file@example.org"));
        assert_eq!(config.base_url, "https://file.example.org");
        assert_eq!(config.timeout, Duration::from_secs(5));
        let config = Config::new(
            settings,
            &env(&[
                ("GEG_GASTRO_USERNAME", "env@example.org"),
                ("GEG_GASTRO_PASSWORD", "secret"),
                ("GEG_GASTRO_BASE_URL", "http://127.0.0.1:8080/"),
                ("GEG_GASTRO_NOW", "2026-11-30T06:00:00Z"),
            ]),
        )
        .unwrap();
        assert_eq!(config.username.as_deref(), Some("env@example.org"));
        assert_eq!(config.password.as_deref(), Some("secret"));
        assert_eq!(config.base_url, "http://127.0.0.1:8080");
        assert_eq!(config.now, Some("2026-11-30T06:00:00Z".parse().unwrap()));
        assert!(!format!("{config:?}").contains("secret"));
    }

    #[test]
    fn empty_variables_are_unset() {
        let config = Config::new(
            Settings::default(),
            &env(&[("GEG_GASTRO_USERNAME", ""), ("GEG_GASTRO_PASSWORD", "")]),
        )
        .unwrap();
        assert_eq!((config.username, config.password), (None, None));
    }

    #[test]
    fn checks_the_environment() {
        for (key, value, name) in [
            ("GEG_GASTRO_BASE_URL", "ftp://example.org", "base_url"),
            ("GEG_GASTRO_BASE_URL", "nonsense", "base_url"),
            ("GEG_GASTRO_NOW", "yesterday", "GEG_GASTRO_NOW"),
        ] {
            let error = Config::new(Settings::default(), &env(&[(key, value)])).unwrap_err();
            assert!(
                matches!(&error, Error::InvalidValue { key, .. } if key == name),
                "{error}"
            );
        }
    }

    #[test]
    fn saves_and_loads_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("config.toml");
        let variables = [("GEG_GASTRO_CONFIG", path.to_str().unwrap())];
        assert_eq!(Settings::path(&env(&variables)), Some(path.clone()));
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());
        let mut settings = Settings::default();
        settings.set("username", Some(" me@example.org ")).unwrap();
        settings
            .set("base_url", Some("http://127.0.0.1:1/"))
            .unwrap();
        settings.set("timeout_seconds", Some("7")).unwrap();
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);
        let config = Config::load(&env(&variables)).unwrap();
        assert_eq!(config.username.as_deref(), Some("me@example.org"));
        assert_eq!(config.timeout, Duration::from_secs(7));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "username = \"me@example.org\"\nbase_url = \"http://127.0.0.1:1/\"\ntimeout_seconds = 7\n"
        );
    }

    #[test]
    fn reports_files_it_cannot_use() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(
            Settings::load(dir.path()),
            Err(Error::Read { .. })
        ));
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "password = \"no\"\n").unwrap();
        let error = Settings::load(&path).unwrap_err();
        assert!(matches!(error, Error::Parse { .. }));
        assert!(error.to_string().ends_with("is not a valid configuration"));
        let blocked = path.join("config.toml");
        assert!(matches!(
            Settings::default().save(&blocked),
            Err(Error::Write { .. })
        ));
    }

    #[test]
    fn gets_and_sets_values() {
        let mut settings = Settings::default();
        for key in Settings::KEYS {
            assert_eq!(settings.get(key).unwrap(), None);
        }
        settings.set("timeout_seconds", Some("30")).unwrap();
        assert_eq!(
            settings.get("timeout_seconds").unwrap().as_deref(),
            Some("30")
        );
        settings.set("timeout_seconds", None).unwrap();
        assert_eq!(settings.timeout_seconds, None);
        settings
            .set("base_url", Some("http://127.0.0.1:1"))
            .unwrap();
        settings.set("base_url", None).unwrap();
        assert_eq!(settings.base_url, None);
        for (key, value) in [
            ("username", " "),
            ("base_url", "mailto:me@example.org"),
            ("timeout_seconds", "0"),
            ("timeout_seconds", "soon"),
        ] {
            assert!(
                matches!(
                    settings.set(key, Some(value)),
                    Err(Error::InvalidValue { .. })
                ),
                "{key}={value}"
            );
        }
        let error = settings.get("password").unwrap_err();
        assert_eq!(
            error.to_string(),
            "unknown setting password, known are: username, base_url, timeout_seconds"
        );
        assert!(matches!(
            settings.set("password", Some("x")),
            Err(Error::UnknownKey(_))
        ));
    }
}
