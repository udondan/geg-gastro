//! End-to-end tests of the binary.

use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_geg-gastro"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn prints_the_version() {
    let out = run(&["--version"]);
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        stdout.trim(),
        concat!("geg-gastro ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn runs_without_arguments() {
    assert!(run(&[]).status.success());
}

#[test]
fn rejects_unknown_arguments() {
    assert!(!run(&["--unknown"]).status.success());
}
