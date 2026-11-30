//! Orders and cancellations against the fake portal.

use std::time::Duration;

use geg_gastro_core::{Config, Error, GegGastro, no_keychain};
use geg_gastro_sim::{Injection, PASSWORD, Sim, USERNAME};
use jiff::civil::{Date, date};

/// 7 o'clock in Berlin, the time of the fake portal.
const NOW: &str = "2026-11-30T06:00:00Z";

fn portal_at(sim: &Sim, now: &str) -> GegGastro {
    let config = Config {
        username: Some(USERNAME.to_owned()),
        password: Some(PASSWORD.to_owned()),
        base_url: sim.url().to_owned(),
        timeout: Duration::from_secs(5),
        now: Some(now.parse().unwrap()),
    };
    GegGastro::new(config, no_keychain()).unwrap()
}

fn portal(sim: &Sim) -> GegGastro {
    portal_at(sim, NOW)
}

/// The orders and cancellations the portal got.
fn changes(sim: &Sim) -> Vec<String> {
    sim.requests()
        .into_iter()
        .filter_map(|request| request.query.filter(|query| query.starts_with("order=")))
        .collect()
}

const MAX: &str = "Max";
const MIA: &str = "Mia";
/// A Wednesday Max has no meal on yet.
const FREE: Date = date(2026, 12, 2);

#[tokio::test]
async fn orders_a_meal() {
    let sim = Sim::start().await.unwrap();
    let portal = portal(&sim);
    let change = portal.order(MAX, FREE, "veggie").await.unwrap();
    assert_eq!(change.child, "Muster, Max");
    assert_eq!(change.child_id, Some(11111));
    assert_eq!(change.date, FREE);
    assert_eq!(change.line, "Veggie");
    assert_eq!(change.description, "Kartoffelpuffer mit Apfelmus");
    assert_eq!(change.ordered, 1);
    assert_eq!(change.change.cents, -350);
    assert_eq!(change.balance.cents, 5950);
    assert_eq!(sim.balance_cents(), 5950);
    assert_eq!(
        changes(&sim),
        ["order=11111-40021-1&quantity=1&switch-order=0"]
    );
    let request = sim.requests().pop().unwrap();
    assert_eq!(request.method, "GET");
    assert_eq!(request.path, "/kunden/essen/2026/49/");
    // Like the script of the page: the portal ignores other order requests.
    assert!(request.script);
    assert_eq!(
        request.referer,
        Some(format!("{}/kunden/essen/2026/49/", sim.url()))
    );

    // One meal a day.
    let error = portal.order(MAX, FREE, "Zertifiziert").await.unwrap_err();
    assert_eq!(error.status(), "day_already_ordered");
    assert_eq!(
        error.to_string(),
        "Veggie is ordered on 2026-12-02 already, and one meal a day is the limit: cancel it first"
    );

    let change = portal.cancel(MAX, FREE, false).await.unwrap();
    assert_eq!(change.ordered, 0);
    assert_eq!(change.change.cents, 350);
    assert_eq!(change.balance.cents, 6300);
    assert_eq!(
        changes(&sim)[1],
        "order=11111-40021-0&quantity=0&switch-order=0"
    );
    assert_eq!(changes(&sim).len(), 2);
}

#[tokio::test]
async fn chooses_the_line() {
    let sim = Sim::start().await.unwrap();
    let portal = portal(&sim);
    let change = portal.order(MIA, date(2026, 12, 8), " zert").await.unwrap();
    assert_eq!(change.line, "Zertifiziert");
    for query in ["Fisch", "e", "Dessert", ""] {
        let error = portal
            .order(MIA, date(2026, 12, 10), query)
            .await
            .unwrap_err();
        let Error::UnknownMenu { candidates, .. } = &error else {
            panic!("{query}: {error}");
        };
        assert_eq!(candidates, &["Veggie", "Zertifiziert", "Salatteller"]);
    }
    assert_eq!(changes(&sim).len(), 1);
}

#[tokio::test]
async fn needs_a_menu() {
    let sim = Sim::start().await.unwrap();
    let portal = portal(&sim);
    let cases = [
        (date(2026, 12, 5), "the menu has no such day"),
        (date(2026, 12, 23), "Weihnachtsferien"),
        (
            date(2026, 12, 29),
            "In dieser Woche ist keine Bestellung möglich.",
        ),
    ];
    for (day, reason) in cases {
        let error = portal.order(MAX, day, "Veggie").await.unwrap_err();
        assert_eq!(error.status(), "no_menu");
        assert_eq!(
            error.to_string(),
            format!("nothing can be ordered on {day}: {reason}")
        );
    }
    sim.inject(Injection::Respond {
        path: "/kunden/essen/2027/2/".into(),
        status: 404,
    });
    let error = portal
        .order(MAX, date(2027, 1, 12), "Veggie")
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "nothing can be ordered on 2027-01-12: the portal offers no menu for 2027-W02"
    );
    let error = portal.order("Erika", FREE, "Veggie").await.unwrap_err();
    assert_eq!(error.status(), "unknown_child");
    sim.inject(Injection::Malformed {
        path: "/kunden/essen/2026/49/".into(),
    });
    let error = portal.cancel(MAX, FREE, false).await.unwrap_err();
    assert_eq!(error.status(), "unexpected_page");
    sim.inject(Injection::Respond {
        path: "/kunden/essen/2026/49/".into(),
        status: 503,
    });
    let error = portal.cancel(MAX, FREE, false).await.unwrap_err();
    assert_eq!(error.status(), "unavailable");
    assert_eq!(changes(&sim), Vec::<String>::new());
}

#[tokio::test]
async fn keeps_the_deadlines() {
    let sim = Sim::start().await.unwrap();
    // Too late on Monday: the portal shows no deadline any more.
    let error = portal(&sim)
        .order(MAX, date(2026, 11, 30), "Veggie")
        .await
        .unwrap_err();
    assert_eq!(error.status(), "portal_error");
    assert_eq!(
        error.to_string(),
        "the portal refused: Die Bestellfrist ist abgelaufen."
    );
    // The deadline passed since the portal showed the page.
    let later = portal_at(&sim, "2026-12-01T12:00:00Z");
    let error = later.order(MAX, FREE, "Veggie").await.unwrap_err();
    assert_eq!(
        error.to_string(),
        "the deadline to order on 2026-12-02 has passed (2026-12-01T12:00:00)"
    );
    let error = portal_at(&sim, "2026-11-30T08:00:00Z")
        .cancel(MIA, date(2026, 11, 30), true)
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "the deadline to cancel on 2026-11-30 has passed (2026-11-30T08:00:00)"
    );
    assert_eq!(changes(&sim), Vec::<String>::new());
}

#[tokio::test]
async fn confirms_final_cancellations() {
    let sim = Sim::start().await.unwrap();
    let portal = portal(&sim);
    let monday = date(2026, 11, 30);
    let error = portal.cancel(MIA, monday, false).await.unwrap_err();
    assert_eq!(error.status(), "final_cancel_requires_confirmation");
    assert_eq!(
        error.to_string(),
        "Salatteller on 2026-11-30 cannot be ordered again once cancelled; confirm to cancel it for good"
    );
    assert_eq!(changes(&sim), Vec::<String>::new());
    let change = portal.cancel(MIA, monday, true).await.unwrap();
    assert_eq!(change.line, "Salatteller");
    assert_eq!(change.change.cents, 420);
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_one_after_another() {
    let sim = Sim::start().await.unwrap();
    let portal = portal(&sim);
    let (max, mia) = tokio::join!(
        portal.order(MAX, FREE, "Veggie"),
        portal.order(MIA, date(2026, 12, 8), "Veggie"),
    );
    let (max, mia) = (max.unwrap(), mia.unwrap());
    // Each change is the price of its own meal, whichever came first.
    assert_eq!(max.change.cents, -350);
    assert_eq!(mia.change.cents, -420);
    assert_eq!(max.balance.cents.min(mia.balance.cents), 5530);
    assert_eq!(sim.balance_cents(), 5530);
}

#[tokio::test]
async fn cancels_only_orders() {
    let sim = Sim::start().await.unwrap();
    let error = portal(&sim).cancel(MAX, FREE, true).await.unwrap_err();
    assert_eq!(error.status(), "not_ordered");
    assert_eq!(error.to_string(), "nothing is ordered on 2026-12-02");
    assert_eq!(changes(&sim), Vec::<String>::new());
}

#[tokio::test]
async fn reports_refusals() {
    let sim = Sim::start().await.unwrap();
    // An injection for another page stays for that page.
    sim.inject(Injection::Respond {
        path: "/kunden/abo/".into(),
        status: 503,
    });
    sim.inject(Injection::Refuse {
        message: "Ihr Guthaben\n\treicht \"nicht\" aus.".into(),
    });
    let error = portal(&sim).order(MAX, FREE, "Veggie").await.unwrap_err();
    assert_eq!(error.status(), "portal_error");
    assert_eq!(
        error.to_string(),
        "the portal refused: Ihr Guthaben reicht \"nicht\" aus."
    );
    assert_eq!(sim.balance_cents(), 6300);
    assert_eq!(changes(&sim).len(), 1);
    let error = portal(&sim).subscription().await.unwrap_err();
    assert_eq!(error.status(), "unavailable");
}
