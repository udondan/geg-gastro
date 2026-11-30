//! The fake portal over plain HTTP/1.1.

use geg_gastro_sim::{Injection, NOW, PASSWORD, Sim, USERNAME};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Reply {
    status: u16,
    head: String,
    body: String,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name).then(|| value.trim())
        })
    }

    /// The `name=value` of a `Set-Cookie`.
    fn cookie(&self) -> String {
        self.header("set-cookie")
            .and_then(|cookie| cookie.split(';').next())
            .unwrap()
            .to_owned()
    }
}

async fn send(sim: &Sim, request: &str) -> Reply {
    let address = sim.url().strip_prefix("http://").unwrap();
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).await.unwrap();
    let reply = String::from_utf8_lossy(&reply).into_owned();
    let (head, body) = reply.split_once("\r\n\r\n").unwrap();
    Reply {
        status: head[9..12].parse().unwrap(),
        head: head.to_owned(),
        body: body.to_owned(),
    }
}

async fn get(sim: &Sim, path: &str, cookies: &str) -> Reply {
    send(
        sim,
        &format!(
            "GET {path} HTTP/1.1\r\nHost: x\r\nCookie: {cookies}\r\nConnection: close\r\n\r\n"
        ),
    )
    .await
}

async fn post(sim: &Sim, form: &str, cookies: &str, referer: &str) -> Reply {
    send(
        sim,
        &format!(
            "POST /login/ HTTP/1.1\r\nHost: x\r\nCookie: {cookies}\r\nReferer: {referer}\r\n\
             Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{form}",
            form.len()
        ),
    )
    .await
}

/// Logs in and returns the cookies.
async fn log_in(sim: &Sim) -> String {
    let page = get(sim, "/login/", "").await;
    let csrf = page.cookie();
    let token = csrf.strip_prefix("csrftoken=").unwrap();
    let form = format!(
        "csrfmiddlewaretoken={token}&username={}&password={PASSWORD}&next=%2Fkunden%2Fabo%2F",
        USERNAME.replace('@', "%40")
    );
    let reply = post(sim, &form, &csrf, &format!("{}/login/", sim.url())).await;
    assert_eq!(reply.status, 302);
    assert_eq!(reply.header("location"), Some("/kunden/abo/"));
    format!("{csrf}; {}", reply.cookie())
}

#[tokio::test]
async fn checks_the_csrf_token_and_the_referer() {
    let sim = Sim::start().await.unwrap();
    let page = get(&sim, "/login/?next=/kunden/guthaben/", "").await;
    assert!(
        page.body
            .contains(r#"name="next" value="/kunden/guthaben/""#)
    );
    let csrf = page.cookie();
    let token = csrf.strip_prefix("csrftoken=").unwrap();
    let form = format!("csrfmiddlewaretoken={token}&username=x&password=y");
    let referer = format!("{}/login/", sim.url());
    for (form, cookies, referer) in [
        (form.as_str(), "", referer.as_str()),
        ("username=x", csrf.as_str(), referer.as_str()),
        (form.as_str(), csrf.as_str(), "https://example.org/"),
    ] {
        let reply = post(&sim, form, cookies, referer).await;
        assert_eq!(reply.status, 403, "{form} {cookies} {referer}");
    }
    let reply = post(&sim, &form, &csrf, &referer).await;
    assert_eq!(reply.status, 200);
    assert!(reply.body.contains("alert-danger"));
}

#[tokio::test]
async fn logs_out() {
    let sim = Sim::start().await.unwrap();
    let cookies = log_in(&sim).await;
    assert_eq!(get(&sim, "/kunden/abo/", &cookies).await.status, 200);
    let reply = get(&sim, "/logout/", &cookies).await;
    assert_eq!(reply.header("location"), Some("/login/"));
    let reply = get(&sim, "/kunden/abo/", &cookies).await;
    assert_eq!(reply.status, 302);
    assert_eq!(reply.header("location"), Some("/login/?next=/kunden/abo/"));
}

#[tokio::test]
async fn renews_the_session() {
    let sim = Sim::start().await.unwrap();
    let cookies = log_in(&sim).await;
    sim.inject(Injection::RenewSession {
        path: "/kunden/abo/".to_owned(),
    });
    let reply = get(&sim, "/kunden/abo/", &cookies).await;
    assert_eq!(reply.status, 200);
    let renewed = reply.cookie();
    assert!(renewed.starts_with("sessionid="), "{renewed}");
    assert!(!cookies.contains(&renewed));
    // The old session has ended, the new one works.
    assert_eq!(get(&sim, "/kunden/abo/", &cookies).await.status, 302);
    assert_eq!(get(&sim, "/kunden/abo/", &renewed).await.status, 200);
}

#[tokio::test]
async fn knows_its_pages() {
    let sim = Sim::start().await.unwrap();
    let cookies = log_in(&sim).await;
    for (path, status) in [
        ("/kunden/guthaben/?page=3", 200),
        ("/kunden/guthaben/?page=4", 404),
        ("/kunden/guthaben/?page=x", 404),
        ("/kunden/essen/2026/60/", 404),
        ("/kunden/essen/2026/x/", 404),
        ("/kunden/rechnungen/Rechnung_2026_10_9999.pdf", 404),
        ("/kunden/unbekannt/", 404),
        ("/kunden/bestelluebersicht/?date_from=01.12.2026", 200),
    ] {
        assert_eq!(get(&sim, path, &cookies).await.status, status, "{path}");
    }
    let invoice = get(
        &sim,
        "/kunden/rechnungen/Rechnung_2026_10_1001.pdf",
        &cookies,
    )
    .await;
    assert_eq!(invoice.header("content-type"), Some("application/pdf"));
    assert!(invoice.body.starts_with("%PDF-"));
}

#[tokio::test]
async fn answers_with_an_injected_status() {
    let sim = Sim::start().await.unwrap();
    sim.inject(Injection::Respond {
        path: "/login/".into(),
        status: 1000,
    });
    assert_eq!(get(&sim, "/login/", "").await.status, 500);
    assert_eq!(get(&sim, "/login/", "").await.status, 200);
}

#[tokio::test]
async fn keeps_the_time_and_the_balance() {
    let sim = Sim::start().await.unwrap();
    assert_eq!(sim.balance_cents(), 6300);
    let cookies = log_in(&sim).await;
    let before = get(&sim, "/kunden/essen/", &cookies).await.body;
    assert!(before.contains("Bestellbar bis: 01.12.26 12:00"));
    sim.set_now(NOW.saturating_add(jiff::Span::new().days(2)));
    let after = get(&sim, "/kunden/essen/", &cookies).await.body;
    assert!(!after.contains("Bestellbar bis: 01.12.26 12:00"));
    assert!(after.contains("Bestellbar bis: 02.12.26 12:00"));
}

#[tokio::test]
async fn orders_only_from_the_script_of_the_page() {
    let sim = Sim::start().await.unwrap();
    let cookies = log_in(&sim).await;
    let path = "/kunden/essen/2026/49/?order=11111-40021-1&quantity=1&switch-order=0";
    // A plain request gets the page and orders nothing, like on the portal.
    let page = get(&sim, path, &cookies).await;
    assert_eq!(page.status, 200);
    assert!(
        page.header("content-type")
            .unwrap()
            .starts_with("text/html")
    );
    assert_eq!(sim.balance_cents(), 6300);
    let reply = send(
        &sim,
        &format!(
            "GET {path} HTTP/1.1\r\nHost: x\r\nCookie: {cookies}\r\n\
             X-Requested-With: XMLHttpRequest\r\nConnection: close\r\n\r\n"
        ),
    )
    .await;
    assert_eq!(reply.header("content-type"), Some("application/json"));
    assert_eq!(sim.balance_cents(), 5950);
    let scripts: Vec<bool> = sim
        .requests()
        .iter()
        .rev()
        .take(2)
        .map(|r| r.script)
        .collect();
    assert_eq!(scripts, [true, false]);
}
