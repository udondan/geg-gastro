//! The parsers on pages that differ from what the portal usually sends:
//! rows they skip and content they reject. The pages are synthetic.

use geg_gastro_core::model::EntryKind;
use geg_gastro_core::parse::{children, invoices, ledger, orders, subscription, week};
use jiff::civil::{DateTime, date};
use scraper::Html;

fn page(body: &str) -> Html {
    Html::parse_document(&format!("<html><body>{body}</body></html>"))
}

fn now() -> DateTime {
    date(2026, 11, 30).at(7, 0, 0, 0)
}

/// A week page with the tabs and the panel of one child.
fn week_page(tabs: &str, head: &str, body: &str) -> Html {
    page(&format!(
        r#"<div class="big_view">
  <ul class="nav-pills">{tabs}</ul>
  <div class="panel panel-mealplan">
    <div class="panel-heading"><span class="childname">Muster, Max</span></div>
    <table class="food-order">
      <thead><tr><th></th>{head}</tr></thead>
      <tbody>{body}</tbody>
    </table>
  </div>
</div>"#
    ))
}

#[test]
fn skips_tabs_without_a_week() {
    let tabs = r#"<li>Kein Link</li>
<li><a class="tabnav-menu-tab" href="/kunden/abo/">Abo</a></li>
<li class="active"><a class="tabnav-menu-tab" href="/kunden/essen/2026/49/">KW 49</a></li>"#;
    let week = week::parse(
        &week_page(tabs, "<th>Montag, 30.11.26</th>", ""),
        None,
        now(),
    )
    .unwrap();
    assert_eq!(week.id, "2026-W49");
    let ids: Vec<&str> = week.weeks.iter().map(|w| w.id.as_str()).collect();
    assert_eq!(ids, ["2026-W49"]);
}

#[test]
fn rejects_days_without_a_date() {
    let error = week::parse(&week_page("", "<th>Montag</th>", ""), None, now());
    assert!(error.is_err());
    let requested = week::WeekId::parse("2026-W49");
    let error = week::parse(&week_page("", "<th>Montag</th>", ""), requested, now()).unwrap_err();
    assert!(error.contains("no date"), "{error}");
}

#[test]
fn skips_cells_without_a_line() {
    let body = r#"<tr>
  <td class="menu-cell">vor der Linie</td>
  <td class="menu-meal">Veggie</td>
  <td class="menu-cell">Suppe</td>
  <td class="menu-cell">zu viel</td>
</tr>
<tr>
  <td class="menu-meal">Klassik</td>
  <td class="menu-cell day-closed"></td>
</tr>
<tr><td class="unknown">?</td></tr>"#;
    let requested = week::WeekId::parse("2026-W49");
    let week = week::parse(
        &week_page("", "<th>Montag, 30.11.26</th>", body),
        requested,
        now(),
    )
    .unwrap();
    let day = &week.children[0].days[0];
    // One line is closed, the other is not: the day is open.
    assert_eq!(day.closed, None);
    assert_eq!(day.meals.len(), 1);
    assert_eq!(day.meals[0].description, "Suppe");

    let body =
        r#"<tr><td class="menu-meal">Klassik</td><td class="menu-cell day-closed"></td></tr>"#;
    let week = week::parse(
        &week_page("", "<th>Montag, 30.11.26</th>", body),
        requested,
        now(),
    )
    .unwrap();
    assert_eq!(week.children[0].days[0].closed.as_deref(), Some("closed"));
}

#[test]
fn reads_bookings_without_a_time() {
    let table = r"<table>
  <tr><th>Datum</th><th>Betrag</th><th>Text</th></tr>
  <tr><td>nur eine Zelle</td></tr>
  <tr><td>20.11.2026</td><td>-2,50 €</td><td>Gebühr</td></tr>
</table>";
    let page = ledger::parse(&page(table)).unwrap();
    assert_eq!(page.entries.len(), 1);
    let entry = &page.entries[0];
    assert_eq!(entry.time, date(2026, 11, 20).at(0, 0, 0, 0));
    assert_eq!(entry.amount.cents, -250);
    assert_eq!(entry.kind, EntryKind::Other);
}

#[test]
fn rejects_bookings_it_cannot_read() {
    for (time, amount, expected) in [
        ("gestern", "1,00 €", "no time"),
        ("20.11.2026", "viel", "no amount"),
    ] {
        let table = format!(
            "<table><tr><th>Betrag</th></tr><tr><td>{time}</td><td>{amount}</td><td>x</td></tr></table>"
        );
        let error = ledger::parse(&page(&table)).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn rejects_orders_it_cannot_read() {
    for (row, expected) in [
        ("<td>01.12.26</td>", "1 cells instead of 4"),
        (
            "<td>Dienstag</td><td>Veggie</td><td>Suppe</td><td>1</td>",
            "no date",
        ),
        (
            "<td>Dienstag, 01.12.26</td><td>Veggie</td><td>Suppe</td><td>eins</td>",
            "no quantity",
        ),
    ] {
        let html = format!(
            r#"<input name="date_from">
<div class="panel-mealplan"><span class="childname">Muster, Max</span>
<table class="food-order"><tbody><tr>{row}</tr></tbody></table></div>"#
        );
        let error = orders::parse(&page(&html)).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn skips_rows_of_children_it_does_not_know() {
    let html = r#"<div class="panel"><div class="panel-heading">Ohne Link</div></div>
<div class="panel">
  <div class="panel-heading">Muster, Max <a href="/kunden/kinder/edit/11111/">Bearbeiten</a></div>
  <table>
    <tr><td>Nur eine Zelle</td></tr>
    <tr><td>Lieblingsessen:</td><td>Suppe</td></tr>
    <tr><td>Allergene:</td><td>keine</td></tr>
  </table>
</div>"#;
    let children = children::parse(&page(html)).unwrap();
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].id, 11111);
    assert_eq!(children[0].allergies, None);
}

#[test]
fn rejects_invoices_it_cannot_read() {
    for (row, expected) in [
        (
            "<td>Rechnung</td><td>01.11.2026</td><td>10,00 €</td>",
            "no invoice",
        ),
        (
            r#"<td><a href="/kunden/rechnungen/Rechnung_2026_11_1.pdf">PDF</a></td><td>01.11.2026</td><td>viel</td>"#,
            "no amount",
        ),
    ] {
        let html =
            format!(r#"<table class="invoices"><tr><td>nur eine</td></tr><tr>{row}</tr></table>"#);
        let error = invoices::parse(&page(&html)).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn reads_standing_orders_without_a_group() {
    let html = r#"<div class="panel"><div class="panel-heading">Kein Abo</div></div>
<div class="panel">
  <div class="panel-heading">Muster, Max - Grundschule <a href="/kunden/abo/edit/11111/">Bearbeiten</a></div>
  <table class="days">
    <tr><th>Linie</th><th>Mo</th></tr>
    <tr><td>Veggie</td><td><input type="checkbox" class="mealtimecb11111_1" value="1" checked></td></tr>
  </table>
</div>"#;
    let children = subscription::parse(&page(html)).unwrap();
    assert_eq!(children.len(), 1);
    let child = &children[0];
    assert_eq!(child.child, "Muster, Max");
    assert_eq!(child.facility.as_deref(), Some("Grundschule"));
    assert_eq!(child.group, None);
    assert_eq!(child.since, None);
    assert_eq!(child.child_id, Some(11111));
    assert_eq!(child.lines.len(), 1);
    assert_eq!(child.lines[0].days, ["monday"]);
}
