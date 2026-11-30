//! The session stored in a file, against the fake portal.

use std::path::{Path, PathBuf};
use std::time::Duration;

use geg_gastro_core::{Config, GegGastro, no_keychain};
use geg_gastro_sim::{Injection, PASSWORD, Sim, USERNAME};
use serde_json::Value;

fn config(sim: &Sim) -> Config {
    Config {
        username: Some(USERNAME.to_owned()),
        password: Some(PASSWORD.to_owned()),
        base_url: sim.url().to_owned(),
        timeout: Duration::from_secs(5),
        now: Some("2026-11-30T06:00:00Z".parse().unwrap()),
    }
}

fn portal(config: Config, file: &Path) -> GegGastro {
    GegGastro::new(config, no_keychain())
        .unwrap()
        .with_session_file(Some(file.to_owned()))
}

/// The logins the portal got so far.
fn logins(sim: &Sim) -> usize {
    sim.requests()
        .iter()
        .filter(|r| r.method == "POST" && r.path == "/login/")
        .count()
}

fn stored(file: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
}

/// The session cookie in the file.
fn session_id(file: &Path) -> String {
    stored(file)["cookies"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|cookie| {
            let raw = cookie["raw_cookie"].as_str()?;
            raw.strip_prefix("sessionid=")
                .map(|rest| rest.split(';').next().unwrap().to_owned())
        })
        .unwrap()
}

fn file(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("state").join("session.json")
}

#[tokio::test]
async fn the_next_process_uses_the_session() {
    let sim = Sim::start().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    portal(config(&sim), &file).account().await.unwrap();
    assert_eq!(logins(&sim), 1);
    let stored = stored(&file);
    assert_eq!(stored["username"], USERNAME);
    assert_eq!(stored["base_url"], sim.url());
    // Neither the password nor the username in the cookies.
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains(PASSWORD));
    let before = sim.requests().len();
    portal(config(&sim), &file).account().await.unwrap();
    assert_eq!(logins(&sim), 1);
    let paths: Vec<String> = sim.requests()[before..]
        .iter()
        .map(|r| r.path.clone())
        .collect();
    assert_eq!(paths, ["/kunden/kinder/"]);
}

#[tokio::test]
async fn needs_no_password_for_a_stored_session() {
    let sim = Sim::start().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    portal(config(&sim), &file).account().await.unwrap();
    let without = Config {
        password: None,
        ..config(&sim)
    };
    portal(without, &file).account().await.unwrap();
    assert_eq!(logins(&sim), 1);
}

#[tokio::test]
async fn an_ended_session_logs_in_once() {
    let sim = Sim::start().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    portal(config(&sim), &file).account().await.unwrap();
    let old = session_id(&file);
    sim.inject(Injection::ExpireSession {
        path: "/kunden/kinder/".to_owned(),
    });
    portal(config(&sim), &file).account().await.unwrap();
    assert_eq!(logins(&sim), 2);
    assert_ne!(session_id(&file), old);
    // The new session is the one the next process uses.
    portal(config(&sim), &file).account().await.unwrap();
    assert_eq!(logins(&sim), 2);
}

#[tokio::test]
async fn stores_a_renewed_session() {
    let sim = Sim::start().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    portal(config(&sim), &file).account().await.unwrap();
    let old = session_id(&file);
    sim.inject(Injection::RenewSession {
        path: "/kunden/kinder/".to_owned(),
    });
    portal(config(&sim), &file).account().await.unwrap();
    assert_ne!(session_id(&file), old);
    portal(config(&sim), &file).account().await.unwrap();
    assert_eq!(logins(&sim), 1);
}

#[tokio::test]
async fn an_ended_session_fails_if_the_login_fails() {
    let sim = Sim::start().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    portal(config(&sim), &file).account().await.unwrap();
    let old = session_id(&file);
    sim.inject(Injection::ExpireSession {
        path: "/kunden/kinder/".to_owned(),
    });
    sim.inject(Injection::RejectLogin);
    let error = portal(config(&sim), &file).account().await.unwrap_err();
    assert_eq!(error.status(), "login_failed");
    assert_eq!(session_id(&file), old);
}

#[tokio::test]
async fn logs_in_instead_of_using_a_file_it_cannot_use() {
    let sim = Sim::start().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    // No file.
    portal(config(&sim), &file).account().await.unwrap();
    assert_eq!(logins(&sim), 1);
    // A corrupt file.
    std::fs::write(&file, "{\"version\": 1, \"cookies\": [").unwrap();
    portal(config(&sim), &file).account().await.unwrap();
    assert_eq!(logins(&sim), 2);
    assert_eq!(stored(&file)["username"], USERNAME);
    // The file of another username.
    let other = Config {
        username: Some("other@example.org".to_owned()),
        ..config(&sim)
    };
    let error = portal(other, &file).account().await.unwrap_err();
    assert_eq!(error.status(), "login_failed");
    assert_eq!(logins(&sim), 3);
    assert_eq!(stored(&file)["username"], USERNAME);
    // The file of another portal.
    let mut elsewhere = stored(&file);
    elsewhere["base_url"] = Value::from("http://127.0.0.1:1");
    std::fs::write(&file, serde_json::to_vec(&elsewhere).unwrap()).unwrap();
    portal(config(&sim), &file).account().await.unwrap();
    assert_eq!(logins(&sim), 4);
    assert_eq!(stored(&file)["base_url"], sim.url());
}

#[tokio::test]
async fn checking_the_login_logs_in_and_stores_it() {
    let sim = Sim::start().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    portal(config(&sim), &file).login().await.unwrap();
    portal(config(&sim), &file).login().await.unwrap();
    assert_eq!(logins(&sim), 2);
    portal(config(&sim), &file).account().await.unwrap();
    assert_eq!(logins(&sim), 2);
}

#[tokio::test]
async fn stores_nothing_without_a_file() {
    let sim = Sim::start().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    GegGastro::new(config(&sim), no_keychain())
        .unwrap()
        .with_session_file(None)
        .account()
        .await
        .unwrap();
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn processes_share_the_file() {
    let sim = Sim::start().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = file(&dir);
    let tasks: Vec<_> = (0..6)
        .map(|_| {
            let portal = portal(config(&sim), &file);
            tokio::spawn(async move { portal.account().await.map(|_| ()) })
        })
        .collect();
    for task in tasks {
        task.await.unwrap().unwrap();
    }
    let before = logins(&sim);
    assert!((1..=6).contains(&before), "{before}");
    portal(config(&sim), &file).account().await.unwrap();
    assert_eq!(logins(&sim), before);
}

#[tokio::test]
async fn a_failed_store_costs_only_a_login() {
    let sim = Sim::start().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    // A file where the directory should be.
    let blocker = dir.path().join("state");
    std::fs::write(&blocker, "").unwrap();
    let file = blocker.join("session.json");
    portal(config(&sim), &file).account().await.unwrap();
    portal(config(&sim), &file).account().await.unwrap();
    assert_eq!(logins(&sim), 2);
}
