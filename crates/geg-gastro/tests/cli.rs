//! End-to-end tests of the `geg-gastro` binary against the sim.
//!
//! The tests give every run its own home through `HOME` and the XDG
//! variables. Windows takes the directories from the system instead, so
//! there the tests would share the real ones, and they do not run. No test
//! stores a password in the keychain of the machine.
#![cfg(not(windows))]

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use geg_gastro_sim::{Injection, PASSWORD, Sim, USERNAME};
use serde_json::Value;

/// 07:00 in Germany, like the clock of the sim.
const NOW: &str = "2026-11-30T06:00:00Z";

/// A home for one test: the configuration lives below it.
struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    /// `geg-gastro` without the `GEG_GASTRO_*` variables of the caller, with
    /// its files below the home.
    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_geg-gastro"));
        for (name, _) in std::env::vars().filter(|(n, _)| n.starts_with("GEG_GASTRO_")) {
            command.env_remove(name);
        }
        let home = self.path();
        command
            .env("HOME", home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_STATE_HOME", home.join("state"))
            .env("TZ", "Europe/Berlin")
            .env_remove("COMPLETE")
            .env_remove("SHELL")
            .current_dir(home);
        command
    }

    /// `geg-gastro` against the sim, without a login.
    fn anonymous(&self, sim: &Sim) -> Command {
        let mut command = self.command();
        command
            .env("GEG_GASTRO_BASE_URL", sim.url())
            .env("GEG_GASTRO_NOW", NOW);
        command
    }

    /// Runs `geg-gastro` against the sim, with the login of the sim.
    async fn run(&self, sim: &Sim, args: &[&str]) -> Output {
        let mut command = self.anonymous(sim);
        command
            .env("GEG_GASTRO_USERNAME", USERNAME)
            .env("GEG_GASTRO_PASSWORD", PASSWORD)
            .args(args);
        run(command).await
    }

    async fn json(&self, sim: &Sim, args: &[&str]) -> Value {
        let mut all = vec!["-o", "json"];
        all.extend(args);
        let output = self.run(sim, &all).await;
        assert!(output.status.success(), "{}", stderr(&output));
        serde_json::from_slice(&output.stdout).unwrap()
    }

    async fn text(&self, sim: &Sim, args: &[&str]) -> String {
        let mut all = vec!["-o", "text"];
        all.extend(args);
        let output = self.run(sim, &all).await;
        assert!(output.status.success(), "{}", stderr(&output));
        stdout(&output)
    }

    /// The error of a failed run, as JSON.
    async fn error(&self, sim: &Sim, args: &[&str]) -> Value {
        let mut all = vec!["-o", "json"];
        all.extend(args);
        let output = self.run(sim, &all).await;
        failed(&output)
    }
}

/// Runs the command off the runtime, so that the sim can answer.
async fn run(mut command: Command) -> Output {
    tokio::task::spawn_blocking(move || command.output().expect("run geg-gastro"))
        .await
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The JSON error of a run that failed and printed nothing else.
fn failed(output: &Output) -> Value {
    assert_eq!(output.status.code(), Some(1), "{}", stdout(output));
    assert_eq!(stdout(output), "");
    serde_json::from_slice(&output.stderr).unwrap_or_else(|e| panic!("{e}: {}", stderr(output)))
}

#[test]
fn prints_the_version() {
    let output = Home::new().command().arg("--version").output().unwrap();
    assert!(output.status.success());
    assert_eq!(
        stdout(&output).trim(),
        concat!("geg-gastro ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn needs_a_command() {
    let home = Home::new();
    assert!(!home.command().output().unwrap().status.success());
    let output = home.command().arg("--unknown").output().unwrap();
    assert!(!output.status.success());
    let output = home
        .command()
        .args(["menu", "--week", "W50"])
        .output()
        .unwrap();
    assert!(stderr(&output).contains("is not a week like 2026-W50"));
}

#[tokio::test]
async fn sends_nothing_without_a_login() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    let mut command = home.anonymous(&sim);
    command.args(["-o", "json", "account"]);
    let error = failed(&run(command).await);
    assert_eq!(error["status"], "credentials_missing");
    assert_eq!(sim.requests(), []);
    // As text, too.
    let mut command = home.anonymous(&sim);
    command.args(["-o", "text", "login", "--check"]);
    let output = run(command).await;
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).starts_with("Error: "),
        "{}",
        stderr(&output)
    );
    // Logout without a username removes only the session, and touches no
    // keychain.
    let mut command = home.anonymous(&sim);
    command.args(["-o", "text", "logout"]);
    let output = run(command).await;
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stdout(&output), "no stored session to remove\n");
    assert_eq!(sim.requests(), []);
}

#[tokio::test]
async fn checks_the_login() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    let done = home.json(&sim, &["login", "--check"]).await;
    assert_eq!(done["username"], USERNAME);
    let text = home.text(&sim, &["login", "--check"]).await;
    assert_eq!(text, format!("the login of {USERNAME} works\n"));
    sim.inject(Injection::RejectLogin);
    let error = home.error(&sim, &["login", "--check"]).await;
    assert_eq!(error["status"], "login_failed");
}

#[tokio::test]
async fn stores_nothing_after_a_failed_login() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    let mut command = home.anonymous(&sim);
    command
        .args(["-o", "json", "login", "--username", USERNAME])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = tokio::task::spawn_blocking(move || {
        let mut child = command.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"wrong-password\n")
            .unwrap();
        child.wait_with_output().unwrap()
    })
    .await
    .unwrap();
    let text = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{text}");
    let status = if cfg!(feature = "keychain") {
        "login_failed"
    } else {
        "no keychain"
    };
    assert!(text.contains(status), "{text}");
    assert!(!home.path().join("config").exists());
}

#[tokio::test]
async fn reads_the_account() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    let account = home.json(&sim, &["account"]).await;
    assert_eq!(account["balance"]["cents"], 6300);
    assert_eq!(account["children"].as_array().unwrap().len(), 2);
    let text = home.text(&sim, &["account"]).await;
    assert!(text.starts_with("Balance: 63.00 EUR\n"), "{text}");
    assert!(text.contains("Muster, Mia (number 22222)"), "{text}");
    assert!(text.contains("  allergies: Erdnüsse"), "{text}");
}

#[tokio::test]
async fn reads_the_menu() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    let week = home.json(&sim, &["menu"]).await;
    assert_eq!(week["id"], "2026-W49");
    assert_eq!(week["children"].as_array().unwrap().len(), 2);
    let text = home
        .text(&sim, &["menu", "--week", "2026-W52", "--child", "Max"])
        .await;
    assert!(
        text.starts_with("Week 2026-W52, from Mon 2026-12-21\n"),
        "{text}"
    );
    assert!(text.contains("closed: "), "{text}");
    assert!(text.contains("\nWeeks: 2026-W49, "), "{text}");
    let text = home
        .text(&sim, &["menu", "--date", "2026-12-02", "--child", "22222"])
        .await;
    assert!(text.contains("  Wed 2026-12-02\n    * Veggie: "), "{text}");
    let output = home
        .run(&sim, &["-o", "yaml", "menu", "--week", "2026-W53"])
        .await;
    let yaml = stdout(&output);
    assert!(yaml.contains("note: "), "{yaml}");
}

#[tokio::test]
async fn lists_the_candidates_of_an_ambiguous_child() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    let error = home.error(&sim, &["orders", "--child", "Muster"]).await;
    assert_eq!(error["status"], "ambiguous_child");
    assert_eq!(error["candidates"].as_array().unwrap().len(), 2);
    let output = home
        .run(&sim, &["-o", "text", "menu", "--child", "Muster"])
        .await;
    assert!(
        stderr(&output).contains("Candidates:\n  "),
        "{}",
        stderr(&output)
    );
}

#[tokio::test]
async fn reads_the_orders_and_the_ledger() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    let orders = home
        .json(
            &sim,
            &["orders", "--from", "2026-11-30", "--to", "2026-12-31"],
        )
        .await;
    let count: usize = orders["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|child| child["orders"].as_array().unwrap().len())
        .sum();
    assert_eq!(count, 7);
    let text = home.text(&sim, &["orders", "--child", "Max"]).await;
    assert!(text.starts_with("Orders from 2026-11-30 to "), "{text}");
    assert!(text.contains("  Tue 2026-12-01  Veggie: "), "{text}");
    let text = home
        .text(&sim, &["orders", "--from", "2027-02-01", "--child", "Max"])
        .await;
    assert!(text.contains("  none\n"), "{text}");
    let ledger = home.json(&sim, &["ledger"]).await;
    assert_eq!(ledger["balance"]["cents"], 6300);
    assert_ne!(ledger["entries"].as_array().unwrap().len(), 0);
    let text = home
        .text(
            &sim,
            &["ledger", "--from", "2026-11-01", "--to", "2026-11-27"],
        )
        .await;
    assert!(text.contains("Überweisung vom"), "{text}");
    let text = home
        .text(
            &sim,
            &["ledger", "--from", "2026-11-29", "--to", "2026-11-30"],
        )
        .await;
    assert!(text.ends_with("  none\n"), "{text}");
}

#[tokio::test]
async fn reads_the_invoices_and_the_standing_orders() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    let invoices = home.json(&sim, &["invoices", "list"]).await;
    assert_eq!(invoices["invoices"].as_array().unwrap().len(), 3);
    let text = home.text(&sim, &["invoices", "list"]).await;
    assert!(text.contains("Rechnung_2026_10_1001.pdf"), "{text}");
    let text = home.text(&sim, &["subscription"]).await;
    assert!(
        text.contains("Muster, Max, Grundschule Am Park, Igel, since 2026-09-01"),
        "{text}"
    );
    assert!(text.contains(": none\n"), "{text}");
    assert!(text.contains("\n\nMuster, Mia"), "{text}");
}

#[tokio::test]
async fn downloads_invoices() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    let name = "Rechnung_2026_10_1001.pdf";
    let done = home.json(&sim, &["invoices", "download", name]).await;
    assert_eq!(done["file"], name);
    let saved = std::fs::read(home.path().join(name)).unwrap();
    assert!(saved.starts_with(b"%PDF"));
    // Not over an existing file, unless forced.
    std::fs::write(home.path().join(name), "mine").unwrap();
    let error = home.error(&sim, &["invoices", "download", name]).await;
    assert_eq!(error["status"], "error");
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .contains("cannot save the invoice"),
        "{error}"
    );
    assert_eq!(std::fs::read(home.path().join(name)).unwrap(), b"mine");
    let file = home.path().join("invoice.pdf");
    std::fs::write(&file, "old").unwrap();
    let text = home
        .text(
            &sim,
            &[
                "invoices",
                "download",
                name,
                "--file",
                file.to_str().unwrap(),
                "--force",
            ],
        )
        .await;
    assert!(text.starts_with(&format!("saved {name} to ")), "{text}");
    assert!(std::fs::read(&file).unwrap().starts_with(b"%PDF"));
    let error = home
        .error(&sim, &["invoices", "download", "../secret"])
        .await;
    assert_eq!(error["status"], "invalid_input");
}

#[tokio::test]
async fn reports_portal_failures() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    sim.inject(Injection::Respond {
        path: "/kunden/kinder/".to_owned(),
        status: 503,
    });
    let error = home.error(&sim, &["account"]).await;
    assert_eq!(error["status"], "unavailable");
}

#[test]
fn changes_the_configuration() {
    let home = Home::new();
    let run = |args: &[&str]| home.command().args(args).output().unwrap();
    let output = run(&["config", "path"]);
    let path = stdout(&output);
    assert!(path.trim().ends_with("geg-gastro/config.toml"), "{path}");
    let output = run(&["config", "set", "username", "a@example.org"]);
    assert!(
        stdout(&output).starts_with("set username in "),
        "{}",
        stderr(&output)
    );
    let output = run(&["config", "get", "username"]);
    assert_eq!(stdout(&output), "a@example.org\n");
    let output = run(&["config", "get", "base_url"]);
    assert_eq!(stdout(&output), "");
    let output = run(&["-o", "json", "config", "show"]);
    let shown: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(shown["username"], "a@example.org");
    assert_eq!(
        shown["password"],
        if cfg!(feature = "keychain") {
            Value::from("keychain")
        } else {
            Value::Null
        }
    );
    let output = home
        .command()
        .env("GEG_GASTRO_PASSWORD", "secret-value")
        .args(["-o", "text", "config", "show"])
        .output()
        .unwrap();
    let text = stdout(&output);
    assert!(
        text.contains("password         from the environment"),
        "{text}"
    );
    assert!(!text.contains("secret-value"), "{text}");
    let output = run(&["config", "unset", "username"]);
    assert!(stdout(&output).starts_with("unset username in "));
    let output = run(&["-o", "text", "config", "show"]);
    assert!(stdout(&output).contains("username         (unset)"));
    assert!(stdout(&output).contains("password         (none)"));
    let output = run(&["config", "set", "timeout_seconds", "soon"]);
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn a_broken_configuration_is_reported() {
    let home = Home::new();
    let file = home.path().join("broken.toml");
    std::fs::write(&file, "username = [").unwrap();
    for args in [&["config", "show"][..], &["config", "get", "username"]] {
        let output = home
            .command()
            .env("GEG_GASTRO_CONFIG", &file)
            .args(["-o", "json"])
            .args(args)
            .output()
            .unwrap();
        let error = failed(&output);
        assert_eq!(error["status"], "config_error", "{args:?}");
    }
}

#[test]
fn prints_completion_scripts() {
    let home = Home::new();
    let output = home
        .command()
        .args(["completion", "/bin/zsh"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(stdout(&output).contains("_geg-gastro"));
    let output = home
        .command()
        .env("SHELL", "/bin/bash")
        .arg("completion")
        .output()
        .unwrap();
    assert!(stdout(&output).contains(r#"COMPLETE="bash""#));
    let output = home
        .command()
        .env("COMPLETE", "fish")
        .args(["--", "geg-gastro", "comp"])
        .output()
        .unwrap();
    assert!(
        stdout(&output).contains("completion"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn fails_when_stdout_is_closed() {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let output = Home::new()
        .command()
        .args(["-o", "text", "completion", "bash"])
        .stdout(writer)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).starts_with("Error: "),
        "{}",
        stderr(&output)
    );
}

#[test]
fn rejects_an_invalid_log_filter() {
    let output = Home::new()
        .command()
        .env("GEG_GASTRO_LOG", "geg_gastro=loud")
        .args(["-o", "json", "config", "path"])
        .output()
        .unwrap();
    let error = failed(&output);
    assert!(
        error["error"].as_str().unwrap().contains("GEG_GASTRO_LOG"),
        "{error}"
    );
}

#[tokio::test]
async fn logs_the_requests_to_a_file() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    let log = home.path().join("log.txt");
    let mut command = home.anonymous(&sim);
    command
        .env("GEG_GASTRO_USERNAME", USERNAME)
        .env("GEG_GASTRO_PASSWORD", PASSWORD)
        .env("GEG_GASTRO_LOG_FILE", &log)
        .args(["-vv", "-o", "json", "invoices", "list"]);
    let output = run(command).await;
    assert!(output.status.success(), "{}", stderr(&output));
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains("/kunden/rechnungen/"), "{text}");
    assert!(!text.contains(PASSWORD), "{text}");
}

#[tokio::test]
async fn reports_a_log_file_it_cannot_open() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    let mut command = home.anonymous(&sim);
    command
        .env("GEG_GASTRO_LOG_FILE", home.path().join("missing/log.txt"))
        .args(["-v", "-o", "json", "invoices", "list"]);
    let error = failed(&run(command).await);
    assert!(
        error["error"].as_str().unwrap().contains("log.txt"),
        "{error}"
    );
    assert_eq!(sim.requests(), []);
}

/// The orders and cancellations the sim got.
fn changes(sim: &Sim) -> usize {
    sim.requests()
        .iter()
        .filter(|request| {
            request
                .query
                .as_deref()
                .is_some_and(|q| q.starts_with("order="))
        })
        .count()
}

#[tokio::test]
async fn orders_and_cancels_a_meal() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    let args = ["order", "2026-12-02", "veggie", "--child", "Max", "--yes"];
    let change = home.json(&sim, &args).await;
    assert_eq!(change["child"], "Muster, Max");
    assert_eq!(change["line"], "Veggie");
    assert_eq!(change["date"], "2026-12-02");
    assert_eq!(change["ordered"], 1);
    assert_eq!(change["change"]["cents"], -350);
    assert_eq!(change["balance"]["cents"], 5950);
    let error = home.error(&sim, &args).await;
    assert_eq!(error["status"], "day_already_ordered");
    let text = home
        .text(&sim, &["cancel", "2026-12-02", "--child", "Max", "-y"])
        .await;
    assert_eq!(
        text,
        "Cancelled Veggie for Muster, Max on Wed 2026-12-02: Kartoffelpuffer mit Apfelmus\nBalance: 63.00 EUR (+3.50 EUR)\n"
    );
    let text = home.text(&sim, &args).await;
    assert!(text.ends_with("Balance: 59.50 EUR (-3.50 EUR)\n"), "{text}");
    assert_eq!(changes(&sim), 3);
}

#[tokio::test]
async fn asks_before_a_change() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    let error = home
        .error(&sim, &["order", "2026-12-02", "Veggie", "--child", "Max"])
        .await;
    assert_eq!(error["status"], "invalid_input");
    assert_eq!(
        error["error"],
        "Order Veggie for Max on 2026-12-02, which costs money? Confirm with --yes, as there is no terminal to ask"
    );
    let error = home
        .error(&sim, &["cancel", "2026-11-30", "--child", "Mia"])
        .await;
    assert_eq!(error["status"], "invalid_input");
    assert_eq!(sim.requests(), []);
}

#[tokio::test]
async fn cancels_for_good_only_when_told() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    let cancel = ["cancel", "2026-11-30", "--child", "Mia", "--yes"];
    let error = home.error(&sim, &cancel).await;
    assert_eq!(error["status"], "final_cancel_requires_confirmation");
    assert_eq!(changes(&sim), 0);
    let change = home
        .json(
            &sim,
            &["cancel", "2026-11-30", "--child", "Mia", "-y", "--final"],
        )
        .await;
    assert_eq!(change["ordered"], 0);
    assert_eq!(changes(&sim), 1);
}

/// The logins the sim got so far.
fn logins(sim: &Sim) -> usize {
    sim.requests()
        .iter()
        .filter(|r| r.method == "POST" && r.path == "/login/")
        .count()
}

#[tokio::test]
async fn the_next_run_uses_the_session() {
    use std::os::unix::fs::PermissionsExt as _;
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    home.json(&sim, &["account"]).await;
    let file = home.path().join("state/geg-gastro/session.json");
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&file), 0o600);
    assert_eq!(mode(file.parent().unwrap()), 0o700);
    // The log shows no cookie.
    let output = home.run(&sim, &["-vv", "-o", "json", "account"]).await;
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stderr(&output).contains("uses the stored session"));
    assert!(!stderr(&output).contains("session0"), "{}", stderr(&output));
    assert_eq!(logins(&sim), 1);
    let text = home.text(&sim, &["config", "show"]).await;
    assert!(
        text.contains(&format!("session_file     {}", file.display())),
        "{text}"
    );
    // Logout removes the session.
    let mut command = home.anonymous(&sim);
    command.args(["-o", "json", "logout"]);
    let output = run(command).await;
    assert!(output.status.success(), "{}", stderr(&output));
    let done: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(done["message"], "removed the stored session");
    assert!(!file.exists());
    home.json(&sim, &["account"]).await;
    assert_eq!(logins(&sim), 2);
}

#[tokio::test]
async fn runs_at_once_share_the_session() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    let args: &[&str] = &["account"];
    let accounts = tokio::join!(
        home.json(&sim, args),
        home.json(&sim, args),
        home.json(&sim, args),
        home.json(&sim, args),
    );
    for account in [accounts.0, accounts.1, accounts.2, accounts.3] {
        assert_eq!(account["balance"]["cents"], 6300);
    }
    let before = logins(&sim);
    home.json(&sim, args).await;
    assert_eq!(logins(&sim), before);
}

#[tokio::test]
async fn the_session_can_stay_in_memory() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    let off = |args: &[&str]| {
        let mut command = home.anonymous(&sim);
        command.env("GEG_GASTRO_SESSION_FILE", "off").args(args);
        command
    };
    for _ in 0..2 {
        let mut command = off(&["-o", "json", "account"]);
        command
            .env("GEG_GASTRO_USERNAME", USERNAME)
            .env("GEG_GASTRO_PASSWORD", PASSWORD);
        assert!(run(command).await.status.success());
    }
    assert_eq!(logins(&sim), 2);
    assert!(!home.path().join("state").exists());
    let output = run(off(&["-o", "json", "config", "show"])).await;
    let shown: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(shown["session_file"], Value::Null);
    let output = run(off(&["-o", "text", "config", "show"])).await;
    assert!(stdout(&output).contains("session_file     (off)"));
    let output = run(off(&["-o", "text", "logout"])).await;
    assert_eq!(stdout(&output), "no stored session to remove\n");
}

#[tokio::test]
async fn reports_a_session_it_cannot_remove() {
    let sim = Sim::start().await.unwrap();
    let home = Home::new();
    let mut command = home.anonymous(&sim);
    // A directory cannot be removed as a file.
    command
        .env("GEG_GASTRO_SESSION_FILE", home.path())
        .args(["-o", "json", "logout"]);
    let error = failed(&run(command).await);
    let message = error["error"].as_str().unwrap();
    assert!(
        message.starts_with("cannot remove the session "),
        "{message}"
    );
}
