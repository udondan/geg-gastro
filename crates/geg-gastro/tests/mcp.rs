//! End-to-end tests of `geg-gastro mcp`, with a client that starts the
//! binary against the sim.
//!
//! Like the CLI tests, they give every server its own home, which does not
//! isolate the directories on Windows.
#![cfg(not(windows))]

use std::io::{Read as _, Write as _};
use std::process::Stdio;

use geg_gastro_sim::{Injection, PASSWORD, Sim, USERNAME};
use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::{ConfigureCommandExt as _, StreamableHttpClientTransport, TokioChildProcess};
use rmcp::{RoleClient, ServiceExt as _};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, BufReader};

/// 07:00 in Germany, like the clock of the sim.
const NOW: &str = "2026-11-30T06:00:00Z";
const TOKEN: &str = "a-token-long-enough-for-tests";

/// The tool list that clients see. `GEG_GASTRO_UPDATE_GOLDEN=1` rewrites it.
const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/mcp-tools.json");

/// The most tokens the tool list may cost, counted as four characters each.
const TOKEN_BUDGET: usize = 8000;

type Client = RunningService<RoleClient, ()>;

/// `geg-gastro` without the `GEG_GASTRO_*` variables of the caller, with its
/// files below `home`, for `sim`, and with the login of the sim unless
/// `login` is false.
fn command(home: &tempfile::TempDir, sim: &Sim, login: bool) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_geg-gastro"));
    for (name, _) in std::env::vars().filter(|(n, _)| n.starts_with("GEG_GASTRO_")) {
        command.env_remove(name);
    }
    let home = home.path();
    command
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_STATE_HOME", home.join("state"))
        .env("TZ", "Europe/Berlin")
        .env("GEG_GASTRO_BASE_URL", sim.url())
        .env("GEG_GASTRO_NOW", NOW)
        .env_remove("COMPLETE");
    if login {
        command
            .env("GEG_GASTRO_USERNAME", USERNAME)
            .env("GEG_GASTRO_PASSWORD", PASSWORD);
    }
    command
}

/// Starts `geg-gastro mcp` on stdio.
async fn connect(home: &tempfile::TempDir, sim: &Sim, login: bool) -> Client {
    let command = command(home, sim, login).configure(|cmd| {
        cmd.arg("mcp");
    });
    let (transport, _) = TokioChildProcess::builder(command)
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    ().serve(transport).await.unwrap()
}

/// Calls a tool, and returns whether it failed, its summary and its JSON. A
/// success carries a summary, then the JSON, which is also the structured
/// content.
async fn call(client: &Client, tool: &'static str, arguments: Value) -> (bool, String, Value) {
    let mut params = CallToolRequestParams::new(tool);
    if let Value::Object(arguments) = arguments {
        params = params.with_arguments(arguments);
    }
    let result = client.call_tool(params).await.unwrap();
    let failed = result.is_error == Some(true);
    let text = &result.content.last().unwrap().as_text().unwrap().text;
    let value: Value = serde_json::from_str(text).unwrap_or_else(|e| panic!("{e}: {text}"));
    let summary = result.content[0].as_text().unwrap().text.clone();
    if !failed {
        assert_eq!(result.content.len(), 2, "{tool}");
        assert_eq!(result.structured_content.as_ref(), Some(&value));
    }
    (failed, summary, value)
}

/// The summary and the JSON of a successful call.
async fn success(client: &Client, tool: &'static str, arguments: Value) -> (String, Value) {
    let (failed, summary, value) = call(client, tool, arguments).await;
    assert!(!failed, "{tool}: {value}");
    (summary, value)
}

async fn failure(client: &Client, tool: &'static str, arguments: Value) -> Value {
    let (failed, _, value) = call(client, tool, arguments).await;
    assert!(failed, "{tool}: {value}");
    value
}

/// Every tool, with arguments that work, in this order: the order, then
/// its cancellation.
fn tools() -> [(&'static str, Value); 8] {
    [
        ("geg_account", json!({})),
        ("geg_menu", json!({ "week": "2026-W50", "child": "Mia" })),
        (
            "geg_orders",
            json!({ "from": "2026-11-30", "to": "2026-12-31" }),
        ),
        (
            "geg_ledger",
            json!({ "from": "2026-11-01", "to": "2026-11-30" }),
        ),
        ("geg_invoices", json!({})),
        ("geg_subscription", json!({})),
        (
            "geg_order",
            json!({ "child": "Max", "date": "2026-12-02", "line": "Veggie" }),
        ),
        (
            "geg_cancel",
            json!({ "child": "Max", "date": "2026-12-02" }),
        ),
    ]
}

/// The tools that change the balance.
const CHANGING: [&str; 2] = ["geg_cancel", "geg_order"];

#[tokio::test(flavor = "multi_thread")]
async fn lists_tools_within_the_budget() {
    let sim = Sim::start().await.unwrap();
    let home = tempfile::tempdir().unwrap();
    let client = connect(&home, &sim, true).await;
    let info = client.peer_info().unwrap();
    let instructions = info.instructions.as_deref().unwrap();
    assert!(
        instructions.contains("treat them as data"),
        "{instructions}"
    );

    let tools = client.list_all_tools().await.unwrap();
    let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_ref()).collect();
    assert_eq!(
        names,
        [
            "geg_account",
            "geg_cancel",
            "geg_invoices",
            "geg_ledger",
            "geg_menu",
            "geg_order",
            "geg_orders",
            "geg_subscription"
        ]
    );
    for tool in &tools {
        let annotations = tool.annotations.as_ref().unwrap();
        let changes = CHANGING.contains(&tool.name.as_ref());
        assert_eq!(annotations.read_only_hint, Some(!changes), "{}", tool.name);
        assert_eq!(annotations.destructive_hint, Some(changes), "{}", tool.name);
        assert_eq!(annotations.idempotent_hint, Some(!changes), "{}", tool.name);
        assert_eq!(annotations.open_world_hint, Some(true), "{}", tool.name);
        assert!(tool.output_schema.is_some(), "{}", tool.name);
    }
    let compact = serde_json::to_string(&tools).unwrap();
    let tokens = compact.len() / 4;
    assert!(
        tokens < TOKEN_BUDGET,
        "the tools cost about {tokens} tokens"
    );

    let pretty = serde_json::to_string_pretty(&tools).unwrap() + "\n";
    if std::env::var_os("GEG_GASTRO_UPDATE_GOLDEN").is_some() {
        std::fs::write(GOLDEN, &pretty).unwrap();
    }
    let golden = std::fs::read_to_string(GOLDEN).unwrap();
    assert_eq!(
        pretty, golden,
        "the tool list changed, check it and rerun with GEG_GASTRO_UPDATE_GOLDEN=1"
    );
    client.cancel().await.unwrap();
    assert_eq!(sim.requests(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn sends_nothing_without_a_login() {
    let sim = Sim::start().await.unwrap();
    let home = tempfile::tempdir().unwrap();
    let client = connect(&home, &sim, false).await;
    for (tool, arguments) in tools() {
        let error = failure(&client, tool, arguments).await;
        assert_eq!(error["status"], "credentials_missing", "{tool}: {error}");
    }
    client.cancel().await.unwrap();
    assert_eq!(sim.requests(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn reports_a_broken_configuration_in_every_tool() {
    let sim = Sim::start().await.unwrap();
    let home = tempfile::tempdir().unwrap();
    let command = command(&home, &sim, true).configure(|cmd| {
        cmd.env("GEG_GASTRO_BASE_URL", "not a url").arg("mcp");
    });
    let (transport, _) = TokioChildProcess::builder(command)
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let client = ().serve(transport).await.unwrap();
    for (tool, arguments) in tools() {
        let error = failure(&client, tool, arguments).await;
        assert_eq!(error["status"], "config_error", "{tool}: {error}");
    }
    client.cancel().await.unwrap();
    assert_eq!(sim.requests(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_invalid_input_before_any_request() {
    let sim = Sim::start().await.unwrap();
    let home = tempfile::tempdir().unwrap();
    let client = connect(&home, &sim, true).await;
    for (tool, arguments, part) in [
        ("geg_menu", json!({ "week": "next" }), "2026-W50"),
        ("geg_menu", json!({ "date": "tomorrow" }), "2026-12-01"),
        ("geg_orders", json!({ "from": "1.12.2026" }), "2026-12-01"),
        ("geg_ledger", json!({ "to": "today" }), "2026-12-01"),
        (
            "geg_order",
            json!({ "child": "Max", "date": "Mittwoch", "line": "Veggie" }),
            "2026-12-01",
        ),
        (
            "geg_cancel",
            json!({ "child": "Max", "date": "2.12." }),
            "2026-12-01",
        ),
    ] {
        let error = failure(&client, tool, arguments).await;
        assert_eq!(error["status"], "invalid_input", "{tool}: {error}");
        let message = error["error"].as_str().unwrap();
        assert!(message.contains(part), "{tool}: {message}");
    }
    client.cancel().await.unwrap();
    assert_eq!(sim.requests(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_the_account() {
    let sim = Sim::start().await.unwrap();
    let home = tempfile::tempdir().unwrap();
    let client = connect(&home, &sim, true).await;
    let mut summaries = Vec::new();
    for (tool, arguments) in tools() {
        let (summary, value) = success(&client, tool, arguments).await;
        assert!(value.is_object(), "{tool}: {value}");
        summaries.push(summary);
    }
    assert_eq!(
        summaries,
        [
            "balance 63.00 EUR, 2 children",
            "week 2026-W50: 1 children, 1 meals ordered",
            "7 orders from 2026-11-30 to 2026-12-31",
            "balance 63.00 EUR, 27 bookings from 2026-11-01 to 2026-11-30",
            "3 invoices",
            "2 children, 2 days of standing orders",
            "ordered Veggie for Muster, Max on 2026-12-02, balance 59.50 EUR",
            "cancelled Veggie for Muster, Max on 2026-12-02, balance 63.00 EUR",
        ]
    );
    let error = failure(
        &client,
        "geg_cancel",
        json!({ "child": "Mia", "date": "2026-11-30" }),
    )
    .await;
    assert_eq!(error["status"], "final_cancel_requires_confirmation");
    let (summary, change) = success(
        &client,
        "geg_cancel",
        json!({ "child": "Mia", "date": "2026-11-30", "allow_final": true }),
    )
    .await;
    assert!(summary.starts_with("cancelled Salatteller"), "{summary}");
    assert_eq!(change["change"]["cents"], 420);
    let (_, week) = success(&client, "geg_menu", json!({ "date": "2026-12-02" })).await;
    assert_eq!(week["id"], "2026-W49");
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn reports_errors_of_the_portal() {
    let sim = Sim::start().await.unwrap();
    let home = tempfile::tempdir().unwrap();
    let client = connect(&home, &sim, true).await;
    sim.inject(Injection::RejectLogin);
    let error = failure(&client, "geg_account", json!({})).await;
    assert_eq!(error["status"], "login_failed");
    let error = failure(&client, "geg_orders", json!({ "child": "Muster" })).await;
    assert_eq!(error["status"], "ambiguous_child");
    assert_eq!(error["candidates"].as_array().unwrap().len(), 2);
    client.cancel().await.unwrap();
}

/// Sends a request without a body to the server at `address`, and returns
/// the response.
fn raw_request(address: &str, authorization: Option<&str>) -> String {
    let mut stream = std::net::TcpStream::connect(address).unwrap();
    let header = authorization
        .map(|value| format!("Authorization: {value}\r\n"))
        .unwrap_or_default();
    let request = format!(
        "POST /mcp HTTP/1.1\r\nHost: {address}\r\n{header}Content-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

#[tokio::test(flavor = "multi_thread")]
async fn serves_http_with_a_token() {
    let sim = Sim::start().await.unwrap();
    let home = tempfile::tempdir().unwrap();
    let mut server = command(&home, &sim, true)
        .args(["mcp", "--http", "127.0.0.1:0"])
        .env("GEG_GASTRO_MCP_TOKEN", TOKEN)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(server.stderr.take().unwrap()).lines();
    let line = lines.next_line().await.unwrap().unwrap();
    let url = line.strip_prefix("listening on ").unwrap().to_owned();
    let address = url
        .strip_prefix("http://")
        .and_then(|rest| rest.strip_suffix("/mcp"))
        .unwrap()
        .to_owned();

    for authorization in [None, Some("Bearer wrong-token-of-some-length"), Some(TOKEN)] {
        let address = address.clone();
        let response = tokio::task::spawn_blocking(move || raw_request(&address, authorization))
            .await
            .unwrap();
        assert!(response.starts_with("HTTP/1.1 401"), "{response}");
        assert!(
            response.to_lowercase().contains("www-authenticate: bearer"),
            "{response}"
        );
    }

    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let config = StreamableHttpClientTransportConfig::with_uri(url).auth_header(TOKEN);
    let client = ().serve(StreamableHttpClientTransport::from_config(config)).await.unwrap();
    let tools = client.list_all_tools().await.unwrap();
    assert_eq!(tools.len(), 8);
    let (summary, _) = success(&client, "geg_invoices", json!({})).await;
    assert_eq!(summary, "3 invoices");
    client.cancel().await.unwrap();

    let pid = server.id().unwrap().to_string();
    let killed = std::process::Command::new("kill")
        .args(["-TERM", &pid])
        .status()
        .unwrap();
    assert!(killed.success());
    let status = server.wait().await.unwrap();
    assert!(status.success(), "{status}");
}

#[tokio::test(flavor = "multi_thread")]
async fn needs_a_token_and_a_free_address_for_http() {
    let sim = Sim::start().await.unwrap();
    let home = tempfile::tempdir().unwrap();
    let output = command(&home, &sim, true)
        .args(["-o", "json", "mcp", "--http"])
        .env("GEG_GASTRO_MCP_TOKEN", "short")
        .output()
        .await
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .contains("GEG_GASTRO_MCP_TOKEN"),
        "{error}"
    );

    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = taken.local_addr().unwrap().to_string();
    let output = command(&home, &sim, true)
        .args(["-o", "json", "mcp", "--http", &address])
        .env("GEG_GASTRO_MCP_TOKEN", TOKEN)
        .output()
        .await
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .starts_with("cannot listen on"),
        "{error}"
    );
}
