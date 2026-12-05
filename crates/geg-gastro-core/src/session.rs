//! The session of the portal in a file, so that the next process uses it
//! instead of logging in again.
//!
//! The file is `session.json` in the directory of [`dirs::state`], or the one
//! `GEG_GASTRO_SESSION_FILE` names; `GEG_GASTRO_SESSION_FILE=off` keeps the
//! session in memory only. It holds the cookies with the username and the
//! address of the portal they belong to, and a process uses it only for the
//! same username and address.
//!
//! The cookies can order and cancel meals while the session lasts, so they
//! are treated like the password: the file is only readable by its owner,
//! and neither the cookies nor the contents of the file are logged. Several
//! processes may use the file at once: a writer holds a lock on
//! `<file>.lock`, replaces the file at once and never replaces a session
//! saved later than its own.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use jiff::Timestamp;
use reqwest::Url;
use reqwest::header::HeaderValue;
use serde::{Deserialize, Serialize};

use crate::config::variable;
use crate::dirs;

/// The variable that names the file, or turns the file off with [`OFF`].
pub const ENV: &str = "GEG_GASTRO_SESSION_FILE";
/// The value of [`ENV`] that keeps the session in memory only.
pub const OFF: &str = "off";
/// The name of the file in [`dirs::state`].
const NAME: &str = "session.json";
/// The format of the file.
const VERSION: u32 = 1;

/// The file `GEG_GASTRO_SESSION_FILE` names, else `session.json` in
/// [`dirs::state`]. `None` if it is `off` or the home directory is unknown.
pub fn path(env: &impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    match variable(env, ENV) {
        Some(value) if value.eq_ignore_ascii_case(OFF) => None,
        Some(value) => Some(PathBuf::from(value)),
        None => default_path(),
    }
}

fn default_path() -> Option<PathBuf> {
    dirs::state().map(|dir| dir.join(NAME))
}

/// Saves so far, which make the names of temporary files unique.
static SAVES: AtomicU64 = AtomicU64::new(0);

/// Removes the file, under the lock of the writers. `false` if there was no
/// file. The lock file stays, so that all writers keep locking the same one.
pub fn remove(path: &Path) -> io::Result<bool> {
    // Without a file, it creates no lock either.
    if let Err(error) = fs::symlink_metadata(path) {
        return absent(error);
    }
    let lock = private_file(&lock_path(path), false)?;
    lock.lock()?;
    fs::remove_file(path).map(|()| true).or_else(absent)
}

/// `false` if `error` says the file does not exist, else `error`.
fn absent(error: io::Error) -> io::Result<bool> {
    if error.kind() == io::ErrorKind::NotFound {
        Ok(false)
    } else {
        Err(error)
    }
}

fn lock_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    PathBuf::from(name)
}

/// The account a session belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Account<'a> {
    pub username: &'a str,
    pub base_url: &'a str,
}

/// The contents of the file.
#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    username: String,
    base_url: String,
    saved_at: Timestamp,
    cookies: Vec<cookie_store::Cookie<'static>>,
}

impl Stored {
    fn read(path: &Path) -> Option<Self> {
        let text = match fs::read(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                tracing::debug!("no stored session");
                return None;
            }
            Err(error) => {
                tracing::debug!(kind = %error.kind(), "cannot read the stored session");
                return None;
            }
        };
        // The error of serde_json can quote the file, so it is not logged.
        let Ok(stored) = serde_json::from_slice::<Self>(&text) else {
            tracing::debug!("the stored session is corrupt");
            return None;
        };
        if stored.version == VERSION {
            Some(stored)
        } else {
            tracing::debug!("the stored session has another format");
            None
        }
    }
}

/// The file of the session.
#[derive(Debug)]
pub(crate) struct SessionFile {
    path: PathBuf,
    /// Whether the directory is that of geg-gastro, whose mode it fixes.
    own_dir: bool,
}

impl SessionFile {
    pub fn new(path: PathBuf) -> Self {
        let own_dir = default_path().is_some_and(|default| default == path);
        Self { path, own_dir }
    }

    /// The cookies stored for `account`, unless expired. `None` if there is
    /// no usable session for it.
    pub fn load(&self, account: Account<'_>) -> Option<cookie_store::CookieStore> {
        let stored = Stored::read(&self.path)?;
        // Best effort: the next save fixes the modes too, and reports it if it
        // cannot.
        self.fix_modes().ok();
        if stored.username != account.username || stored.base_url != account.base_url {
            tracing::debug!("the stored session is of another account");
            return None;
        }
        let cookies = stored.cookies.into_iter().map(Ok::<_, ()>);
        let store = cookie_store::CookieStore::from_cookies(cookies, false).ok()?;
        if store.iter_unexpired().next().is_none() {
            tracing::debug!("the stored session has expired");
            return None;
        }
        tracing::debug!("uses the stored session");
        Some(store)
    }

    /// Stores the cookies for `account`, unless a session saved after
    /// `saved_at` is in the file already.
    pub fn save(
        &self,
        account: Account<'_>,
        saved_at: Timestamp,
        store: &cookie_store::CookieStore,
    ) -> io::Result<()> {
        let stored = Stored {
            version: VERSION,
            username: account.username.to_owned(),
            base_url: account.base_url.to_owned(),
            saved_at,
            cookies: store.iter_unexpired().cloned().collect(),
        };
        let text = serde_json::to_vec_pretty(&stored).map_err(io::Error::other)?;
        self.create_dir()?;
        let lock = private_file(&lock_path(&self.path), false)?;
        lock.lock()?;
        if Stored::read(&self.path).is_some_and(|current| current.saved_at > saved_at) {
            tracing::debug!("a newer session is stored");
            return Ok(());
        }
        let temporary = {
            let mut name = self.path.as_os_str().to_owned();
            let n = SAVES.fetch_add(1, Ordering::Relaxed);
            name.push(format!(".{}.{n}.tmp", std::process::id()));
            PathBuf::from(name)
        };
        let written = (|| {
            let mut file = private_file(&temporary, true)?;
            io::Write::write_all(&mut file, &text)?;
            file.sync_all()?;
            fs::rename(&temporary, &self.path)
        })();
        if written.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        written?;
        tracing::debug!("stored the session");
        Ok(())
    }

    fn create_dir(&self) -> io::Result<()> {
        let Some(dir) = self.path.parent().filter(|dir| !dir.as_os_str().is_empty()) else {
            return Ok(());
        };
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(dir)?;
        self.fix_modes()
    }

    /// Restricts the file, and the directory of geg-gastro, to their owner.
    fn fix_modes(&self) -> io::Result<()> {
        if self.own_dir
            && let Some(dir) = self.path.parent()
        {
            restrict(dir, 0o700)?;
        }
        match restrict(&self.path, 0o600) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
}

/// Opens a file only its owner can read and write, `truncate`d or as is.
fn private_file(path: &Path, truncate: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.create(true).write(true).truncate(truncate);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(path)?;
    restrict(path, 0o600)?;
    Ok(file)
}

/// Takes the permissions of group and others away from `path`.
#[cfg(unix)]
fn restrict(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let current = fs::metadata(path)?.permissions().mode();
    if current & 0o077 != 0 {
        tracing::debug!(path = %path.display(), "restricts the permissions");
        fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn restrict(_path: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

/// The cookies of the HTTP client, which tells whether the portal changed
/// them. Its `Debug` shows no cookies.
#[derive(Default)]
pub(crate) struct Jar {
    store: Mutex<cookie_store::CookieStore>,
    changed: AtomicBool,
}

impl std::fmt::Debug for Jar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Jar").finish_non_exhaustive()
    }
}

impl Jar {
    pub fn store(&self) -> MutexGuard<'_, cookie_store::CookieStore> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Replaces the cookies.
    pub fn replace(&self, store: cookie_store::CookieStore) {
        *self.store() = store;
        self.changed.store(false, Ordering::SeqCst);
    }

    /// Whether the portal changed a cookie since the last call.
    pub fn take_changed(&self) -> bool {
        self.changed.swap(false, Ordering::SeqCst)
    }
}

impl reqwest::cookie::CookieStore for Jar {
    fn set_cookies(&self, headers: &mut dyn Iterator<Item = &HeaderValue>, url: &Url) {
        let mut store = self.store();
        for header in headers {
            let Some(cookie) = header
                .to_str()
                .ok()
                .and_then(|text| cookie_store::Cookie::parse(text, url).ok())
            else {
                continue;
            };
            let cookie = cookie.into_owned();
            let domain = String::from(&cookie.domain);
            let path = String::from(&cookie.path);
            let same = store
                .get_any(&domain, &path, cookie.name())
                .is_some_and(|old| old.value() == cookie.value() && old.expires == cookie.expires);
            if !same {
                self.changed.store(true, Ordering::SeqCst);
            }
            // Rejected cookies, like one for another domain, change nothing.
            let _ = store.insert(cookie, url);
        }
    }

    fn cookies(&self, url: &Url) -> Option<HeaderValue> {
        let value = self
            .store()
            .get_request_values(url)
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; ");
        if value.is_empty() {
            return None;
        }
        HeaderValue::from_str(&value).ok()
    }
}

#[cfg(test)]
mod tests {
    use reqwest::cookie::CookieStore as _;

    use super::*;

    const ACCOUNT: Account<'static> = Account {
        username: "muster@example.org",
        base_url: "http://127.0.0.1:1",
    };

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    fn url() -> Url {
        Url::parse("http://127.0.0.1:1/kunden/").unwrap()
    }

    fn jar(cookies: &[&str]) -> Jar {
        let jar = Jar::default();
        let headers: Vec<HeaderValue> = cookies
            .iter()
            .map(|cookie| HeaderValue::from_str(cookie).unwrap())
            .collect();
        jar.set_cookies(&mut headers.iter(), &url());
        jar
    }

    fn file(dir: &tempfile::TempDir) -> SessionFile {
        SessionFile::new(dir.path().join("state").join(NAME))
    }

    #[test]
    fn finds_the_file() {
        assert_eq!(
            path(&env(&[(ENV, "/tmp/session.json")])),
            Some(PathBuf::from("/tmp/session.json"))
        );
        assert_eq!(path(&env(&[(ENV, "off")])), None);
        assert_eq!(path(&env(&[(ENV, "OFF")])), None);
        let default = path(&env(&[])).unwrap();
        assert_eq!(path(&env(&[(ENV, "")])), Some(default.clone()));
        assert!(default.ends_with(Path::new("geg-gastro").join(NAME)));
        assert!(SessionFile::new(default).own_dir);
        assert!(!SessionFile::new(PathBuf::from("/tmp/session.json")).own_dir);
    }

    #[test]
    fn tells_changes() {
        let jar = jar(&["sessionid=a; Path=/"]);
        assert!(jar.take_changed());
        assert!(!jar.take_changed());
        let same = HeaderValue::from_static("sessionid=a; Path=/");
        jar.set_cookies(&mut std::iter::once(&same), &url());
        assert!(!jar.take_changed());
        let invalid = HeaderValue::from_static("no cookie");
        jar.set_cookies(&mut std::iter::once(&invalid), &url());
        assert!(!jar.take_changed());
        let renewed = HeaderValue::from_static("sessionid=b; Path=/");
        jar.set_cookies(&mut std::iter::once(&renewed), &url());
        assert!(jar.take_changed());
        assert_eq!(
            jar.cookies(&url()).unwrap(),
            HeaderValue::from_static("sessionid=b")
        );
        assert_eq!(Jar::default().cookies(&url()), None);
        assert_eq!(format!("{jar:?}"), "Jar { .. }");
        jar.replace(cookie_store::CookieStore::default());
        assert_eq!(jar.cookies(&url()), None);
    }

    #[test]
    fn saves_and_loads() {
        let dir = tempfile::tempdir().unwrap();
        let file = file(&dir);
        assert!(file.load(ACCOUNT).is_none());
        let jar = jar(&["sessionid=a; Path=/; HttpOnly", "csrftoken=t; Path=/"]);
        file.save(ACCOUNT, Timestamp::now(), &jar.store()).unwrap();
        let store = file.load(ACCOUNT).unwrap();
        assert_eq!(
            store.get("127.0.0.1", "/", "sessionid").unwrap().value(),
            "a"
        );
        let other = Account {
            username: "other@example.org",
            ..ACCOUNT
        };
        assert!(file.load(other).is_none());
        let elsewhere = Account {
            base_url: "http://127.0.0.1:2",
            ..ACCOUNT
        };
        assert!(file.load(elsewhere).is_none());
        assert!(remove(&file.path).unwrap());
        assert!(!remove(&file.path).unwrap());
        assert!(file.load(ACCOUNT).is_none());
        // Writers that wait for the lock keep sharing it.
        assert!(lock_path(&file.path).exists());
        // Under a file, which is no directory.
        assert!(remove(&lock_path(&file.path).join(NAME)).is_err());
    }

    #[test]
    fn keeps_a_newer_session() {
        let dir = tempfile::tempdir().unwrap();
        let file = file(&dir);
        let now = Timestamp::now();
        file.save(ACCOUNT, now, &jar(&["sessionid=new; Path=/"]).store())
            .unwrap();
        let earlier = now - jiff::SignedDuration::from_secs(1);
        file.save(ACCOUNT, earlier, &jar(&["sessionid=old; Path=/"]).store())
            .unwrap();
        let store = file.load(ACCOUNT).unwrap();
        assert_eq!(
            store.get("127.0.0.1", "/", "sessionid").unwrap().value(),
            "new"
        );
    }

    #[test]
    fn ignores_files_it_cannot_use() {
        let dir = tempfile::tempdir().unwrap();
        let file = file(&dir);
        fs::create_dir_all(file.path.parent().unwrap()).unwrap();
        fs::write(&file.path, "{ not json").unwrap();
        assert!(file.load(ACCOUNT).is_none());
        let stored = Stored {
            version: VERSION + 1,
            username: ACCOUNT.username.to_owned(),
            base_url: ACCOUNT.base_url.to_owned(),
            saved_at: Timestamp::now(),
            cookies: Vec::new(),
        };
        fs::write(&file.path, serde_json::to_vec(&stored).unwrap()).unwrap();
        assert!(file.load(ACCOUNT).is_none());
        let expired = Stored {
            version: VERSION,
            ..stored
        };
        fs::write(&file.path, serde_json::to_vec(&expired).unwrap()).unwrap();
        assert!(file.load(ACCOUNT).is_none());
        // A directory where the file should be.
        let state = file.path.parent().unwrap();
        assert!(SessionFile::new(state.to_owned()).load(ACCOUNT).is_none());
        assert!(remove(state).is_err());
        // A file where the directory should be.
        let blocked = SessionFile::new(file.path.join(NAME));
        let store = jar(&["sessionid=a"]);
        assert!(
            blocked
                .save(ACCOUNT, Timestamp::now(), &store.store())
                .is_err()
        );
        // A directory with contents, which the file cannot replace.
        let occupied = dir.path().join("occupied");
        fs::create_dir_all(occupied.join("x")).unwrap();
        let occupied = SessionFile::new(occupied);
        assert!(
            occupied
                .save(ACCOUNT, Timestamp::now(), &store.store())
                .is_err()
        );
        // Only the lock is left.
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.starts_with("occupied."))
            .collect();
        assert_eq!(names, ["occupied.lock"]);
    }

    #[test]
    fn saves_in_the_current_directory() {
        let file = SessionFile::new(PathBuf::from(NAME));
        assert!(file.create_dir().is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn only_the_owner_can_read_it() {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let dir = tempfile::tempdir().unwrap();
        let mut file = file(&dir);
        file.own_dir = true;
        file.save(ACCOUNT, Timestamp::now(), &jar(&["sessionid=a"]).store())
            .unwrap();
        let state = file.path.parent().unwrap();
        assert_eq!(mode(state), 0o700);
        assert_eq!(mode(&file.path), 0o600);
        assert_eq!(mode(&lock_path(&file.path)), 0o600);
        fs::set_permissions(state, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(&file.path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(file.load(ACCOUNT).is_some());
        assert_eq!(mode(state), 0o700);
        assert_eq!(mode(&file.path), 0o600);
        // Another directory keeps its mode.
        let other = SessionFile::new(dir.path().join(NAME));
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
        other
            .save(ACCOUNT, Timestamp::now(), &jar(&["sessionid=a"]).store())
            .unwrap();
        assert_eq!(mode(dir.path()), 0o755);
        assert_eq!(mode(&other.path), 0o600);
    }

    #[test]
    fn writers_wait_for_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(NAME);
        std::thread::scope(|scope| {
            for n in 0..8 {
                let path = path.clone();
                scope.spawn(move || {
                    let file = SessionFile::new(path);
                    for _ in 0..10 {
                        let store = jar(&[&format!("sessionid=s{n}")]);
                        file.save(ACCOUNT, Timestamp::now(), &store.store())
                            .unwrap();
                        assert!(file.load(ACCOUNT).is_some());
                    }
                });
            }
        });
        assert!(SessionFile::new(path).load(ACCOUNT).is_some());
        let left: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left.len(), 2, "{left:?}");
    }
}
