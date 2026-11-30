//! End-to-end tests of the binary.

use std::process::{Command, Output};

fn command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_geg-gastro"));
    command.env_remove("COMPLETE").env_remove("SHELL");
    command
}

fn run(args: &[&str]) -> Output {
    command().args(args).output().unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

#[test]
fn prints_the_version() {
    let output = run(&["--version"]);
    assert!(output.status.success());
    assert_eq!(
        stdout(&output).trim(),
        concat!("geg-gastro ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn needs_a_command() {
    assert!(!run(&[]).status.success());
    assert!(!run(&["--unknown"]).status.success());
}

#[test]
fn prints_completion_scripts() {
    let output = run(&["completion", "/bin/zsh"]);
    assert!(output.status.success());
    assert!(stdout(&output).contains("_geg-gastro"));
    let output = command()
        .env("SHELL", "/bin/bash")
        .arg("completion")
        .output()
        .unwrap();
    assert!(stdout(&output).contains(r#"COMPLETE="bash""#));
    let output = command()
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
    let output = command()
        .args(["completion", "bash"])
        .stdout(writer)
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.starts_with("geg-gastro: "), "{stderr}");
}
