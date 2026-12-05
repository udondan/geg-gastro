//! The login for the portal: from `GEG_GASTRO_USERNAME` and
//! `GEG_GASTRO_PASSWORD`, else the username of the configuration with the
//! password from the keychain.

use std::sync::Arc;

use crate::{Config, Error};

/// The keychain entries of this service.
pub const KEYCHAIN_SERVICE: &str = "geg-gastro";

/// Looks up the password of a username in the keychain: `Ok(None)` if there
/// is none. The binary provides it; the core has no keychain.
pub type Keychain = Arc<dyn Fn(&str) -> Result<Option<String>, Error> + Send + Sync>;

/// A keychain without entries.
pub fn no_keychain() -> Keychain {
    Arc::new(|_| Ok(None))
}

/// A username and its password. Its `Debug` hides the password.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("username", &self.username)
            .field("password", &"***")
            .finish()
    }
}

impl Credentials {
    /// The login in effect. Asks the keychain only if the password is not in
    /// the environment and a username is known.
    pub fn resolve(config: &Config, keychain: &Keychain) -> Result<Self, Error> {
        let username = config.username.clone().ok_or(Error::CredentialsMissing)?;
        let password = match &config.password {
            Some(password) => password.clone(),
            None => keychain(&username)?
                .filter(|p| !p.is_empty())
                .ok_or(Error::CredentialsMissing)?,
        };
        Ok(Self { username, password })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;

    fn config(env: &[(&str, &str)], username: Option<&str>) -> Config {
        let settings = Settings {
            username: username.map(str::to_owned),
            ..Settings::default()
        };
        Config::new(settings, &|name| {
            env.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        })
        .unwrap()
    }

    fn keychain(password: Option<&'static str>) -> Keychain {
        Arc::new(move |username| {
            assert_eq!(username, "file@example.org");
            Ok(password.map(str::to_owned))
        })
    }

    #[test]
    fn prefers_the_environment() {
        let config = config(
            &[
                ("GEG_GASTRO_USERNAME", "env@example.org"),
                ("GEG_GASTRO_PASSWORD", "secret"),
            ],
            Some("file@example.org"),
        );
        let never: Keychain = Arc::new(|_| panic!("asked the keychain"));
        let credentials = Credentials::resolve(&config, &never).unwrap();
        assert_eq!(credentials.username, "env@example.org");
        assert_eq!(credentials.password, "secret");
        assert!(!format!("{credentials:?}").contains("secret"));
    }

    #[test]
    fn asks_the_keychain_for_the_configured_user() {
        let config = config(&[], Some("file@example.org"));
        let credentials = Credentials::resolve(&config, &keychain(Some("stored"))).unwrap();
        assert_eq!(credentials.password, "stored");
        for password in [None, Some("")] {
            assert!(matches!(
                Credentials::resolve(&config, &keychain(password)),
                Err(Error::CredentialsMissing)
            ));
        }
        let failing: Keychain = Arc::new(|_| Err(Error::Keychain("locked".into())));
        assert!(matches!(
            Credentials::resolve(&config, &failing),
            Err(Error::Keychain(_))
        ));
    }

    #[test]
    fn needs_a_username() {
        let config = config(&[("GEG_GASTRO_PASSWORD", "secret")], None);
        assert!(matches!(
            Credentials::resolve(&config, &no_keychain()),
            Err(Error::CredentialsMissing)
        ));
        assert_eq!(no_keychain()("x").unwrap(), None);
    }
}
