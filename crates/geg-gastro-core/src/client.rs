//! The HTTP client of the portal: a session with cookies, the login before
//! the first request, and one new login when the portal ends the session.
//! With a [session file](crate::session), it starts with the session another
//! process stored, and stores its own.
//!
//! The requests look like those of a desktop browser. Nothing is retried,
//! and neither the password nor cookies nor the CSRF token are logged.

use std::path::PathBuf;
use std::sync::Arc;

use reqwest::header::{self, HeaderMap, HeaderValue};
use reqwest::{StatusCode, Url};
use rustls::{ClientConfig, RootCertStore};
use scraper::Html;
use tokio::sync::Mutex;

use crate::credentials::{Credentials, Keychain};
use crate::session::{Account, Jar, SessionFile};
use crate::{Config, Error, parse};

/// The `User-Agent` of a current desktop browser.
pub const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36";
const ACCEPT: &str =
    "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8";
const ACCEPT_LANGUAGE: &str = "de-DE,de;q=0.9,en;q=0.8";
/// The `Accept` of a script that asks for JSON.
const ACCEPT_JSON: &str = "application/json, text/javascript, */*; q=0.01";

const LOGIN: &str = "/login/";
/// Where the login leads.
const START: &str = "/kunden/essen/";

/// A response of the portal.
#[derive(Debug)]
pub struct Response {
    pub body: Vec<u8>,
    pub html: bool,
}

impl Response {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

pub struct Client {
    http: reqwest::Client,
    base: Url,
    config: Config,
    keychain: Keychain,
    /// The number of logins so far, `None` before the first, `Some(0)` with a
    /// stored session.
    session: Mutex<Option<u64>>,
    jar: Arc<Jar>,
    file: Option<SessionFile>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("base", &self.base.as_str())
            .finish_non_exhaustive()
    }
}

impl Client {
    /// # Panics
    ///
    /// Never: the TLS provider supports the protocol versions it asks for.
    pub fn new(config: Config, keychain: Keychain) -> Result<Self, Error> {
        let base = Url::parse(&config.base_url).map_err(|e| Error::InvalidInput(e.to_string()))?;
        let roots = RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        let tls =
            ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .expect("ring supports the default protocol versions")
                .with_root_certificates(roots)
                .with_no_client_auth();
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT, HeaderValue::from_static(ACCEPT));
        headers.insert(
            header::ACCEPT_LANGUAGE,
            HeaderValue::from_static(ACCEPT_LANGUAGE),
        );
        let jar = Arc::new(Jar::default());
        let http = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .user_agent(USER_AGENT)
            .default_headers(headers)
            .cookie_provider(Arc::clone(&jar))
            .timeout(config.timeout)
            // Not even the protocol-level retries reqwest makes by default.
            .retry(reqwest::retry::never())
            .build();
        let http = http.map_err(|e| Error::from_reqwest(&e))?;
        Ok(Self {
            http,
            base,
            config,
            keychain,
            session: Mutex::new(None),
            jar,
            file: None,
        })
    }

    /// Starts with the session stored in `file`, if it is of the same
    /// account, and stores the session there. `None` keeps it in memory.
    #[must_use]
    pub fn with_session_file(mut self, file: Option<PathBuf>) -> Self {
        self.file = file.map(SessionFile::new);
        self
    }

    /// Fetches a page after logging in. If the portal asks for a login
    /// again, logs in once more.
    pub async fn get(&self, path: &str) -> Result<Response, Error> {
        self.request(path, false).await
    }

    /// Sends `path` the way the script of the page at its path does, after
    /// logging in: the portal answers such requests, like an order, with
    /// JSON, and others with the page.
    pub async fn script(&self, path: &str) -> Result<Response, Error> {
        self.request(path, true).await
    }

    async fn request(&self, path: &str, script: bool) -> Result<Response, Error> {
        let session = self.ensure_login().await?;
        let response = self.fetch(path, script).await?;
        if !response.login {
            self.store_if_changed();
            return Ok(response.response);
        }
        tracing::debug!(path = shown(path), "the session ended");
        self.login_again(session).await?;
        let response = self.fetch(path, script).await?;
        if response.login {
            return Err(Error::SessionExpired);
        }
        self.store_if_changed();
        Ok(response.response)
    }

    /// Fetches an HTML page after logging in.
    pub async fn page(&self, path: &str) -> Result<String, Error> {
        let response = self.get(path).await?;
        if !response.html {
            return Err(Error::unexpected(path, "not an HTML page"));
        }
        Ok(response.text())
    }

    /// Logs in now, whether or not a session exists.
    pub async fn login(&self) -> Result<(), Error> {
        let mut session = self.session.lock().await;
        self.log_in().await?;
        *session = Some(session.map_or(1, |n| n + 1));
        Ok(())
    }

    async fn ensure_login(&self) -> Result<u64, Error> {
        let mut session = self.session.lock().await;
        if let Some(number) = *session {
            return Ok(number);
        }
        if self.restore() {
            *session = Some(0);
            return Ok(0);
        }
        self.log_in().await?;
        *session = Some(1);
        Ok(1)
    }

    /// Logs in again, unless another request did since session `ended`.
    async fn login_again(&self, ended: u64) -> Result<(), Error> {
        let mut session = self.session.lock().await;
        if *session == Some(ended) {
            self.log_in().await?;
            *session = Some(ended + 1);
        }
        Ok(())
    }

    async fn log_in(&self) -> Result<(), Error> {
        let credentials = Credentials::resolve(&self.config, &self.keychain)?;
        let login = self.url(LOGIN)?;
        let page = self.send(self.http.get(login.clone()), LOGIN).await?;
        let token = {
            let document = Html::parse_document(&page.response.text());
            parse::login::csrf_token(&document)
        }
        .ok_or_else(|| Error::unexpected(LOGIN, "no CSRF token"))?;
        let form = [
            ("csrfmiddlewaretoken", token.as_str()),
            ("username", credentials.username.as_str()),
            ("password", credentials.password.as_str()),
            ("next", START),
        ];
        let request = self
            .http
            .post(login.clone())
            .header(header::REFERER, login.as_str())
            .header(header::ORIGIN, self.origin())
            .form(&form);
        let response = self.send(request, LOGIN).await?;
        let document = Html::parse_document(&response.response.text());
        if parse::balance(&document).is_some() {
            tracing::debug!("logged in");
            self.jar.take_changed();
            self.store();
            Ok(())
        } else if response.login || parse::login::is_login_page(&document) {
            Err(Error::LoginFailed)
        } else {
            Err(Error::unexpected(LOGIN, "neither logged in nor rejected"))
        }
    }

    async fn fetch(&self, path: &str, script: bool) -> Result<Fetched, Error> {
        let url = self.url(path)?;
        let mut request = self.http.get(url.clone());
        if script {
            // The headers jQuery and the browser add.
            let mut page = url;
            page.set_query(None);
            request = request
                .header("X-Requested-With", "XMLHttpRequest")
                .header(header::ACCEPT, ACCEPT_JSON)
                .header(header::REFERER, page.as_str());
        }
        self.send(request, path).await
    }

    async fn send(&self, request: reqwest::RequestBuilder, path: &str) -> Result<Fetched, Error> {
        let response = request.send().await.map_err(|e| Error::from_reqwest(&e))?;
        let status = response.status();
        let landed = response.url().path().to_owned();
        tracing::debug!(path = shown(path), %status, landed, "response");
        if status == StatusCode::NOT_FOUND {
            return Err(Error::NotFound(path.to_owned()));
        }
        if !status.is_success() {
            return Err(Error::Unavailable(format!("{status} for {path}")));
        }
        let html = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("text/html"));
        let body = response.bytes().await;
        let body = body.map_err(|e| Error::from_reqwest(&e))?.to_vec();
        let response = Response { body, html };
        let login = response.html
            && (landed.starts_with(LOGIN)
                || parse::login::is_login_page(&Html::parse_document(&response.text())));
        Ok(Fetched { response, login })
    }

    /// The account of the session: the username in effect and the portal.
    fn account(&self) -> Option<Account<'_>> {
        Some(Account {
            username: self.config.username.as_deref()?,
            base_url: &self.config.base_url,
        })
    }

    /// Takes the session of the file, if it has one of this account.
    fn restore(&self) -> bool {
        let (Some(file), Some(account)) = (&self.file, self.account()) else {
            return false;
        };
        let Some(store) = file.load(account) else {
            return false;
        };
        self.jar.replace(store);
        true
    }

    /// Stores the session if the portal changed a cookie.
    fn store_if_changed(&self) {
        if self.jar.take_changed() {
            self.store();
        }
    }

    /// Stores the session in the file. A failure only costs a login later.
    fn store(&self) {
        let (Some(file), Some(account)) = (&self.file, self.account()) else {
            return;
        };
        let store = self.jar.store().clone();
        if let Err(error) = file.save(account, jiff::Timestamp::now(), &store) {
            tracing::warn!(kind = %error.kind(), "cannot store the session");
        }
    }

    fn url(&self, path: &str) -> Result<Url, Error> {
        let url = self.base.join(path);
        url.map_err(|e| Error::InvalidInput(format!("{path}: {e}")))
    }

    fn origin(&self) -> String {
        self.base.origin().ascii_serialization()
    }
}

/// `path` without its query, for the log: the query of an order holds the
/// numbers of the child and the meal.
fn shown(path: &str) -> &str {
    path.split_once('?').map_or(path, |(path, _)| path)
}

/// A response, and whether it asks for a login.
struct Fetched {
    response: Response,
    login: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;
    use crate::credentials::no_keychain;

    fn client() -> Client {
        let config = Config::new(Settings::default(), &|_| None).unwrap();
        Client::new(config, no_keychain()).unwrap()
    }

    #[test]
    fn logs_paths_without_queries() {
        assert_eq!(
            shown("/kunden/essen/2026/49/?order=1-2-1"),
            "/kunden/essen/2026/49/"
        );
        assert_eq!(shown("/kunden/abo/"), "/kunden/abo/");
    }

    #[test]
    fn shows_only_the_address() {
        let client = client();
        assert_eq!(
            format!("{client:?}"),
            format!("Client {{ base: {:?}, .. }}", client.base.as_str())
        );
    }

    #[tokio::test]
    async fn logs_in_again_only_for_the_ended_session() {
        let client = client();
        *client.session.lock().await = Some(2);
        // Another request logged in again meanwhile: nothing to do, and no
        // request.
        client.login_again(1).await.unwrap();
        assert_eq!(*client.session.lock().await, Some(2));
    }
}
