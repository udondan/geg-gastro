//! The service against the fake portal.

use std::sync::Arc;
use std::time::Duration;

use geg_gastro_core::client::{Client, USER_AGENT};
use geg_gastro_core::model::EntryKind;
use geg_gastro_core::{Config, Error, GegGastro, MenuQuery, Period, WeekId, no_keychain};
use geg_gastro_sim::{Injection, PASSWORD, Sim, USERNAME};
use jiff::civil::date;

/// The time of the fake portal, 7 o'clock in Berlin.
const NOW: &str = "2026-11-30T06:00:00Z";

fn config(sim: &Sim) -> Config {
    Config {
        username: Some(USERNAME.to_owned()),
        password: Some(PASSWORD.to_owned()),
        base_url: sim.url().to_owned(),
        timeout: Duration::from_secs(5),
        now: Some(NOW.parse().unwrap()),
    }
}

fn portal(sim: &Sim) -> GegGastro {
    GegGastro::new(config(sim), no_keychain()).unwrap()
}

/// The paths of the requests so far, with the method.
fn paths(sim: &Sim) -> Vec<String> {
    sim.requests()
        .iter()
        .map(|r| format!("{} {}", r.method, r.path))
        .collect()
}

#[tokio::test]
async fn logs_in_like_a_browser() {
    let sim = Sim::start().await.unwrap();
    let account = portal(&sim).account().await.unwrap();
    assert_eq!(account.balance.cents, 6300);
    assert_eq!(
        paths(&sim),
        [
            "GET /login/",
            "POST /login/",
            "GET /kunden/essen/",
            "GET /kunden/kinder/"
        ]
    );
    let requests = sim.requests();
    let login = &requests[1];
    assert!(login.referer.as_deref().unwrap().ends_with("/login/"));
    let fields: Vec<&str> = login.form.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(
        fields,
        ["csrfmiddlewaretoken", "username", "password", "next"]
    );
    assert!(
        requests
            .iter()
            .all(|r| r.user_agent.as_deref() == Some(USER_AGENT))
    );
}

#[tokio::test]
async fn reads_the_children() {
    let sim = Sim::start().await.unwrap();
    let children = portal(&sim).account().await.unwrap().children;
    assert_eq!(children.len(), 2);
    let max = &children[0];
    assert_eq!(max.id, 11111);
    assert_eq!(max.name, "Muster, Max");
    assert_eq!(max.facility.as_deref(), Some("Grundschule Am Park"));
    assert_eq!(max.group.as_deref(), Some("Igel"));
    assert_eq!(max.active_since, Some(date(2024, 8, 1)));
    assert_eq!(max.birthday, Some(date(2018, 3, 14)));
    assert_eq!(max.discount, None);
    assert_eq!(max.allergies, None);
    assert_eq!(children[1].allergies.as_deref(), Some("Erdnüsse"));
}

#[tokio::test]
async fn reads_the_first_week() {
    let sim = Sim::start().await.unwrap();
    let week = portal(&sim).menu(&MenuQuery::default()).await.unwrap();
    assert_eq!(week.id, "2026-W49");
    assert_eq!(week.monday, date(2026, 11, 30));
    assert_eq!(week.note, None);
    let tabs: Vec<&str> = week.weeks.iter().map(|w| w.id.as_str()).collect();
    assert_eq!(
        tabs,
        ["2026-W49", "2026-W50", "2026-W51", "2026-W52", "2026-W53"]
    );
    assert_eq!(week.weeks[0].label, "KW 49 30.11. - 04.12.");
    let max = &week.children[0];
    assert_eq!(max.child_id, Some(11111));
    assert_eq!(max.child, "Muster, Max");
    assert_eq!(max.facility.as_deref(), Some("Grundschule Am Park"));
    assert_eq!(max.group.as_deref(), Some("Igel"));
    assert_eq!(max.days.len(), 5);

    // Monday: too late to order.
    let monday = &max.days[0];
    assert_eq!(monday.closed, None);
    let veggie = &monday.meals[0];
    assert_eq!(veggie.line, "Veggie");
    assert_eq!(
        veggie.description,
        "Gemüsesuppe / Spaghetti mit Tomatensoße / Apfel"
    );
    assert_eq!(veggie.allergens, ["A", "C", "G"]);
    assert!(veggie.orderable && !veggie.can_order && !veggie.can_cancel);
    assert_eq!(veggie.ordered, 0);
    assert_eq!(veggie.order_until, None);
    assert_eq!(
        veggie.note.as_deref(),
        Some("Die Bestellfrist ist abgelaufen.")
    );
    assert!(!veggie.can_reorder);
    let side = &monday.meals[2];
    assert_eq!(side.line, "Beilagensalat");
    assert!(!side.orderable && !side.can_order);
    assert_eq!(side.allergens, Vec::<String>::new());

    // Tuesday: ordered, and still to cancel.
    let tuesday = &max.days[1];
    let ordered = &tuesday.meals[0];
    assert_eq!(ordered.ordered, 1);
    assert!(ordered.can_cancel && !ordered.can_order);
    assert_eq!(ordered.cancel_until, Some(date(2026, 12, 1).at(8, 0, 0, 0)));
    assert_eq!(ordered.note, None);
    let other = &tuesday.meals[1];
    assert!(!other.can_order);
    assert_eq!(
        other.note.as_deref(),
        Some("Pro Tag ist nur ein Menü bestellbar.")
    );

    // Wednesday: free to order.
    let free = &max.days[2].meals[1];
    assert!(free.can_order && free.can_reorder);
    assert_eq!(free.order_until, Some(date(2026, 12, 1).at(12, 0, 0, 0)));
    assert_eq!(free.note, None);

    // Mia's Monday: ordered, cancel until 8 o'clock.
    let mia = &week.children[1];
    assert_eq!(mia.days[0].meals.len(), 4);
    let salad = &mia.days[0].meals[2];
    assert_eq!((salad.line.as_str(), salad.ordered), ("Salatteller", 1));
    assert!(salad.can_cancel);
}

#[tokio::test]
async fn reads_closed_days() {
    let sim = Sim::start().await.unwrap();
    let query = MenuQuery {
        week: WeekId::parse("2026-W52"),
        ..MenuQuery::default()
    };
    let week = portal(&sim).menu(&query).await.unwrap();
    assert_eq!(week.id, "2026-W52");
    let max = &week.children[0];
    let closed: Vec<Option<&str>> = max.days.iter().map(|d| d.closed.as_deref()).collect();
    assert_eq!(
        closed,
        [
            None,
            None,
            Some("Weihnachtsferien"),
            Some("Weihnachtsferien"),
            Some("Weihnachtsferien")
        ]
    );
    assert_eq!(max.days[2].meals, []);
    assert_eq!(
        week.children[1].days[1].closed.as_deref(),
        Some("Weihnachtsferien")
    );
    assert_eq!(paths(&sim).last().unwrap(), "GET /kunden/essen/2026/52/");
}

#[tokio::test]
async fn reads_weeks_without_a_menu() {
    let sim = Sim::start().await.unwrap();
    let portal = portal(&sim);
    for (id, note) in [
        ("2026-W53", "In dieser Woche ist keine Bestellung möglich."),
        (
            "2027-W06",
            "Für diese Woche liegt noch kein Speiseplan vor.",
        ),
    ] {
        for child in [None, Some("Mia".to_owned())] {
            let query = MenuQuery {
                week: WeekId::parse(id),
                child,
                ..MenuQuery::default()
            };
            let week = portal.menu(&query).await.unwrap();
            assert_eq!(week.id, id);
            assert_eq!(week.note.as_deref(), Some(note));
            assert_eq!(week.children, []);
            assert_eq!(week.weeks.len(), 5);
        }
    }
}

#[tokio::test]
async fn picks_a_day_and_a_child() {
    let sim = Sim::start().await.unwrap();
    let query = MenuQuery {
        week: None,
        date: Some(date(2026, 12, 9)),
        child: Some("mia".to_owned()),
    };
    let week = portal(&sim).menu(&query).await.unwrap();
    assert_eq!(week.id, "2026-W50");
    assert_eq!(week.children.len(), 1);
    let mia = &week.children[0];
    assert_eq!(mia.child_id, Some(22222));
    assert_eq!(mia.days.len(), 1);
    assert_eq!(mia.days[0].date, date(2026, 12, 9));
    assert_eq!(mia.days[0].meals[2].ordered, 1);
    assert_eq!(paths(&sim).last().unwrap(), "GET /kunden/essen/2026/50/");

    let query = MenuQuery {
        child: Some("Erika".to_owned()),
        ..MenuQuery::default()
    };
    let Err(Error::UnknownChild { candidates, .. }) = portal(&sim).menu(&query).await else {
        panic!("Erika is known");
    };
    assert_eq!(candidates, ["Muster, Max", "Muster, Mia"]);
}

#[tokio::test]
async fn reads_the_orders() {
    let sim = Sim::start().await.unwrap();
    let portal = portal(&sim);
    let orders = portal.orders(&Period::default(), None).await.unwrap();
    assert_eq!(
        (orders.from, orders.to),
        (date(2026, 11, 30), date(2026, 12, 30))
    );
    let request = sim.requests().pop().unwrap();
    assert_eq!(
        request.query.as_deref(),
        Some("date_from=30.11.2026&date_to=30.12.2026")
    );
    assert_eq!(orders.children.len(), 2);
    let max = &orders.children[0];
    assert_eq!(
        (max.child_id, max.child.as_str()),
        (Some(11111), "Muster, Max")
    );
    let days: Vec<_> = max.orders.iter().map(|o| o.date).collect();
    assert_eq!(
        days,
        [date(2026, 12, 1), date(2026, 12, 3), date(2026, 12, 7)]
    );
    let first = &max.orders[0];
    assert_eq!(first.line, "Veggie");
    assert_eq!(first.description, "Linsencurry mit Reis / Joghurt");
    assert_eq!(first.quantity, 1);
    assert_eq!(orders.children[1].orders.len(), 4);

    let period = Period {
        from: Some(date(2026, 12, 5)),
        to: Some(date(2026, 12, 31)),
    };
    let orders = portal.orders(&period, Some("Mia Muster")).await.unwrap();
    assert_eq!(orders.children.len(), 1);
    let mia = &orders.children[0];
    assert_eq!(mia.child, "Muster, Mia");
    assert_eq!(mia.orders.len(), 1);
    assert_eq!(mia.orders[0].date, date(2026, 12, 9));
}

#[tokio::test]
async fn checks_the_period_before_asking() {
    let sim = Sim::start().await.unwrap();
    let portal = portal(&sim);
    let backwards = Period {
        from: Some(date(2026, 12, 5)),
        to: Some(date(2026, 12, 1)),
    };
    assert!(matches!(
        portal.orders(&backwards, None).await,
        Err(Error::InvalidInput(_))
    ));
    assert!(matches!(
        portal.ledger(&backwards).await,
        Err(Error::InvalidInput(_))
    ));
    assert_eq!(sim.requests(), []);
}

#[tokio::test]
async fn reads_the_ledger_of_30_days() {
    let sim = Sim::start().await.unwrap();
    let ledger = portal(&sim).ledger(&Period::default()).await.unwrap();
    assert_eq!(ledger.balance.cents, 6300);
    assert_eq!(
        (ledger.from, ledger.to),
        (date(2026, 10, 31), date(2026, 11, 30))
    );
    // From 27 November back to 31 October, one a day.
    assert_eq!(ledger.entries.len(), 28);
    let newest = &ledger.entries[0];
    assert_eq!(newest.time, date(2026, 11, 27).at(8, 15, 0, 0));
    assert_eq!(newest.amount.cents, -350);
    assert_eq!(newest.kind, EntryKind::Meal);
    let meal = newest.meal.as_ref().unwrap();
    assert_eq!(
        (meal.line.as_str(), meal.date, meal.child.as_str()),
        ("Veggie", date(2026, 11, 27), "Max Muster")
    );
    let payment = &ledger.entries[4];
    assert_eq!(payment.kind, EntryKind::Payment);
    assert_eq!(payment.amount.cents, 6000);
    assert_eq!(payment.text, "Überweisung vom 23.11.2026");
    assert_eq!(payment.meal, None);
    // The second page has older bookings, so the third is not read.
    let pages: Vec<_> = sim
        .requests()
        .into_iter()
        .filter(|r| r.path == "/kunden/guthaben/")
        .map(|r| r.query.unwrap())
        .collect();
    assert_eq!(pages, ["page=1", "page=2"]);
}

#[tokio::test]
async fn reads_every_page_of_the_ledger() {
    let sim = Sim::start().await.unwrap();
    let period = Period {
        from: Some(date(2026, 1, 1)),
        to: Some(date(2026, 11, 20)),
    };
    let ledger = portal(&sim).ledger(&period).await.unwrap();
    assert_eq!(ledger.entries.len(), 38);
    assert_eq!(ledger.entries[0].time.date(), date(2026, 11, 20));
    let pages = sim
        .requests()
        .iter()
        .filter(|r| r.path == "/kunden/guthaben/")
        .count();
    assert_eq!(pages, 3);
}

#[tokio::test]
async fn reads_the_invoices() {
    let sim = Sim::start().await.unwrap();
    let portal = portal(&sim);
    let invoices = portal.invoices().await.unwrap().invoices;
    let names: Vec<&str> = invoices.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Rechnung_2026_10_1001.pdf",
            "Rechnung_2026_09_0987.pdf",
            "Rechnung_2026_08_0950.pdf"
        ]
    );
    assert_eq!(invoices[0].date, date(2026, 11, 5));
    assert_eq!(invoices[0].amount.cents, 8470);

    let pdf = portal.invoice_pdf(&invoices[0].name).await.unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    assert!(matches!(
        portal.invoice_pdf("Rechnung_2026_10_9999.pdf").await,
        Err(Error::NotFound(_))
    ));
    let before = sim.requests().len();
    assert!(matches!(
        portal.invoice_pdf("../kunden/kinder/").await,
        Err(Error::InvalidInput(_))
    ));
    assert_eq!(sim.requests().len(), before);
    sim.inject(Injection::Malformed {
        path: "/kunden/rechnungen/Rechnung_2026_10_1001.pdf".into(),
    });
    let Err(Error::UnexpectedPage { reason, .. }) = portal.invoice_pdf(&invoices[0].name).await
    else {
        panic!("a page is a PDF");
    };
    assert_eq!(reason, "not a PDF document");
}

#[tokio::test]
async fn reads_the_standing_orders() {
    let sim = Sim::start().await.unwrap();
    let children = portal(&sim).subscription().await.unwrap().children;
    assert_eq!(children.len(), 2);
    let max = &children[0];
    assert_eq!(max.child_id, Some(11111));
    assert_eq!(max.child, "Muster, Max");
    assert_eq!(max.facility.as_deref(), Some("Grundschule Am Park"));
    assert_eq!(max.group.as_deref(), Some("Igel"));
    assert_eq!(max.since, Some(date(2026, 9, 1)));
    assert_eq!(max.lines.len(), 2);
    assert_eq!(max.lines[0].line, "Veggie");
    assert_eq!(max.lines[0].days, ["monday", "wednesday"]);
    assert_eq!(max.lines[1].days, Vec::<String>::new());
    assert_eq!(children[1].lines.len(), 3);
}

#[tokio::test]
async fn needs_credentials_before_sending() {
    let sim = Sim::start().await.unwrap();
    let mut config = config(&sim);
    config.password = None;
    let portal = GegGastro::new(config, no_keychain()).unwrap();
    assert!(matches!(
        portal.login().await,
        Err(Error::CredentialsMissing)
    ));
    assert_eq!(sim.requests(), []);
}

#[tokio::test]
async fn takes_the_password_from_the_keychain() {
    let sim = Sim::start().await.unwrap();
    let mut config = config(&sim);
    config.password = None;
    let keychain = Arc::new(|user: &str| {
        assert_eq!(user, USERNAME);
        Ok::<_, Error>(Some(PASSWORD.to_owned()))
    });
    let portal = GegGastro::new(config, keychain).unwrap();
    portal.login().await.unwrap();
    portal.login().await.unwrap();
    let logins = sim.requests().iter().filter(|r| r.method == "POST").count();
    assert_eq!(logins, 2);
}

#[tokio::test]
async fn reports_a_rejected_login() {
    let sim = Sim::start().await.unwrap();
    let mut config = config(&sim);
    config.password = Some("falsch".to_owned());
    let portal = GegGastro::new(config, no_keychain()).unwrap();
    assert!(matches!(portal.account().await, Err(Error::LoginFailed)));

    sim.inject(Injection::RejectLogin);
    assert!(matches!(
        self::portal(&sim).login().await,
        Err(Error::LoginFailed)
    ));
}

#[tokio::test]
async fn logs_in_again_once() {
    let sim = Sim::start().await.unwrap();
    let portal = portal(&sim);
    portal.account().await.unwrap();
    sim.inject(Injection::ExpireSession {
        path: "/kunden/rechnungen/".into(),
    });
    portal.invoices().await.unwrap();
    let logins = sim.requests().iter().filter(|r| r.method == "POST").count();
    assert_eq!(logins, 2);

    for _ in 0..2 {
        sim.inject(Injection::ExpireSession {
            path: "/kunden/abo/".into(),
        });
    }
    assert!(matches!(
        portal.subscription().await,
        Err(Error::SessionExpired)
    ));
}

#[tokio::test]
async fn reports_pages_it_does_not_know() {
    let sim = Sim::start().await.unwrap();
    let portal = portal(&sim);
    let cases: [(&str, &str); 6] = [
        ("/kunden/kinder/", "no children"),
        ("/kunden/essen/", "no menu"),
        ("/kunden/bestelluebersicht/", "no period"),
        ("/kunden/guthaben/", "no bookings"),
        ("/kunden/rechnungen/", "no invoices"),
        ("/kunden/abo/", "no standing orders"),
    ];
    for (path, expected) in cases {
        sim.inject(Injection::Malformed { path: path.into() });
        let result = match path {
            "/kunden/kinder/" => portal.account().await.map(|_| ()),
            "/kunden/essen/" => portal.menu(&MenuQuery::default()).await.map(|_| ()),
            "/kunden/bestelluebersicht/" => {
                portal.orders(&Period::default(), None).await.map(|_| ())
            }
            "/kunden/guthaben/" => portal.ledger(&Period::default()).await.map(|_| ()),
            "/kunden/rechnungen/" => portal.invoices().await.map(|_| ()),
            _ => portal.subscription().await.map(|_| ()),
        };
        let Err(Error::UnexpectedPage { page, reason }) = result else {
            panic!("{path} is fine");
        };
        assert_eq!(page, path);
        assert_eq!(reason, expected);
    }
}

#[tokio::test]
async fn needs_the_balance() {
    let sim = Sim::start().await.unwrap();
    let portal = portal(&sim);
    portal.login().await.unwrap();
    for path in ["/kunden/kinder/", "/kunden/guthaben/"] {
        sim.inject(Injection::Respond {
            path: path.into(),
            status: 200,
        });
    }
    let Err(Error::UnexpectedPage { reason, .. }) = portal.account().await else {
        panic!("no balance is fine");
    };
    assert_eq!(reason, "no balance");
    assert!(matches!(
        portal.ledger(&Period::default()).await,
        Err(Error::UnexpectedPage { .. })
    ));
}

#[tokio::test]
async fn reports_odd_login_pages() {
    let sim = Sim::start().await.unwrap();
    sim.inject(Injection::Respond {
        path: "/login/".into(),
        status: 200,
    });
    let Err(Error::UnexpectedPage { reason, .. }) = portal(&sim).login().await else {
        panic!("a login without a token");
    };
    assert_eq!(reason, "no CSRF token");

    sim.inject(Injection::Respond {
        path: "/kunden/essen/".into(),
        status: 200,
    });
    let Err(Error::UnexpectedPage { reason, .. }) = portal(&sim).login().await else {
        panic!("a login without a balance");
    };
    assert_eq!(reason, "neither logged in nor rejected");
}

#[tokio::test]
async fn reports_errors_of_the_portal() {
    let sim = Sim::start().await.unwrap();
    let portal = portal(&sim);
    sim.inject(Injection::Respond {
        path: "/kunden/kinder/".into(),
        status: 503,
    });
    let Err(Error::Unavailable(message)) = portal.account().await else {
        panic!("503 is fine");
    };
    assert_eq!(message, "503 Service Unavailable for /kunden/kinder/");
}

#[tokio::test]
async fn gives_up_after_the_timeout() {
    let sim = Sim::start().await.unwrap();
    let mut config = config(&sim);
    config.timeout = Duration::from_millis(200);
    let portal = GegGastro::new(config, no_keychain()).unwrap();
    sim.inject(Injection::Slow {
        path: "/login/".into(),
        delay: Duration::from_secs(2),
    });
    assert!(matches!(portal.login().await, Err(Error::Timeout)));
}

#[tokio::test]
async fn reports_an_unreachable_portal() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let sim = Sim::start().await.unwrap();
    let mut config = config(&sim);
    config.base_url = url;
    let portal = GegGastro::new(config, no_keychain()).unwrap();
    assert!(matches!(portal.login().await, Err(Error::Unavailable(_))));
}

#[tokio::test]
async fn pages_are_html() {
    let sim = Sim::start().await.unwrap();
    let client = Client::new(config(&sim), no_keychain()).unwrap();
    let path = "/kunden/rechnungen/Rechnung_2026_10_1001.pdf";
    let Err(Error::UnexpectedPage { reason, .. }) = client.page(path).await else {
        panic!("a PDF is a page");
    };
    assert_eq!(reason, "not an HTML page");
    let response = client.get("/kunden/kinder/").await.unwrap();
    assert!(response.html && response.text().contains("Muster, Max"));
}

#[test]
fn rejects_an_invalid_base_url() {
    let config = Config {
        username: None,
        password: None,
        base_url: "not a url".to_owned(),
        timeout: Duration::from_secs(1),
        now: None,
    };
    assert!(matches!(
        GegGastro::new(config, no_keychain()),
        Err(Error::InvalidInput(_))
    ));
}

#[test]
fn tells_the_time_of_the_portal() {
    let config = Config {
        username: None,
        password: None,
        base_url: "http://127.0.0.1:9".to_owned(),
        timeout: Duration::from_secs(1),
        now: Some("2026-06-30T22:30:00Z".parse().unwrap()),
    };
    let portal = GegGastro::new(config, no_keychain()).unwrap();
    assert_eq!(portal.now(), date(2026, 7, 1).at(0, 30, 0, 0));
    assert_eq!(portal.today(), date(2026, 7, 1));
}
