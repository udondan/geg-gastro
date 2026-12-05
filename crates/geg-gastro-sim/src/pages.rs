//! The HTML pages, shaped like those of the portal.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use jiff::civil::Date;

use crate::data::{Booking, CHILDREN, INVOICES};

mod week;

pub use week::week;

/// The orders: child and day to the code of the line.
pub type Orders = BTreeMap<(u64, Date), i64>;

/// Bookings on a page of the ledger.
pub const LEDGER_PAGE: usize = 20;

const SHORT_WEEKDAYS: [&str; 7] = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];

/// Text for HTML, in an element or an attribute.
pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `63,00`
pub fn amount(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let cents = cents.unsigned_abs();
    format!("{sign}{},{:02}", cents / 100, cents % 100)
}

/// A page after the login, with the balance in the header.
pub fn layout(balance: i64, title: &str, content: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="de"><head><meta charset="utf-8"><title>{title} - GEG Gastro</title></head>
<body>
<nav class="navbar"><ul class="nav navbar-nav">
<li class="active"><a href="/kunden/essen/">Speiseplan</a></li>
<li><a href="/kunden/bestelluebersicht/">Bestellübersicht</a></li>
<li><a href="/kunden/guthaben/">Guthaben</a></li>
</ul>
<p class="navbar-text">Guthaben: <span id="header_account_balance_value">{}</span> &euro;</p>
</nav>
<div class="container">
{content}
</div>
</body></html>
"#,
        amount(balance)
    )
}

pub fn login(token: &str, next: &str, failed: bool) -> String {
    let error = if failed {
        r#"<div class="alert alert-danger">Bitte geben Sie einen korrekten Benutzernamen und ein Passwort ein.</div>"#
    } else {
        ""
    };
    let token = escape(token);
    let next = escape(next);
    format!(
        r#"<!DOCTYPE html>
<html lang="de"><head><meta charset="utf-8"><title>Anmelden - GEG Gastro</title></head>
<body>
<form id="login_form" class="navbar-form" action="/login/" method="post">
<input type="hidden" name="csrfmiddlewaretoken" value="{token}">
<input type="text" name="username" placeholder="E-Mail"><input type="password" name="password">
</form>
<div class="container">
{error}
<form method="post" action="/login/">
<input type="hidden" name="csrfmiddlewaretoken" value="{token}">
<input type="hidden" name="next" value="{next}">
<input type="text" name="username" id="id_username"><input type="password" name="password" id="id_password">
<button type="submit">Anmelden</button>
</form>
</div>
</body></html>
"#
    )
}

/// The overview of the orders from `from` to `to`, newest first.
pub fn overview(from: Date, to: Date, orders: &Orders) -> String {
    let mut page = format!(
        "<form method=\"get\" action=\"/kunden/bestelluebersicht/\">\n<input type=\"text\" name=\"date_from\" value=\"{}\"><input type=\"text\" name=\"date_to\" value=\"{}\">\n</form>\n",
        from.strftime("%d.%m.%Y"),
        to.strftime("%d.%m.%Y")
    );
    for child in &CHILDREN {
        let _ = write!(
            page,
            "<div class=\"panel panel-default panel-mealplan\" id=\"order-table\">\n<div class=\"panel-heading\"><span class=\"childname\">{}</span> <a href=\"/kunden/bestelluebersicht/pdf/?child_id={}&amp;date_from={}&amp;date_to={}\">PDF</a></div>\n<table class=\"table food-order\">\n<thead><tr><th>Datum</th><th>Menü</th><th>Beschreibung</th><th>Menge</th></tr></thead>\n<tbody>\n",
            escape(&child.name()),
            child.id,
            from.strftime("%d.%m.%Y"),
            to.strftime("%d.%m.%Y")
        );
        let ordered = orders
            .range((child.id, from)..=(child.id, to))
            .rev()
            .filter_map(|(&(_, day), &code)| Some((day, child.line(code)?)));
        for (day, line) in ordered {
            let weekday = usize::from(day.weekday().to_monday_zero_offset().unsigned_abs());
            let dish = line.dishes.get(weekday).copied().unwrap_or_default();
            let weekday = SHORT_WEEKDAYS[weekday];
            let _ = writeln!(
                page,
                "<tr><td>{weekday} {}</td><td>{}</td><td>{}</td><td>1</td></tr>",
                day.strftime("%d.%m.%y"),
                escape(line.name),
                escape(dish)
            );
        }
        page.push_str("</tbody></table>\n</div>\n");
    }
    page
}

/// A page of the bookings, from 1. `None` past the last page.
pub fn ledger(bookings: &[Booking], number: usize) -> Option<String> {
    let pages = bookings.len().div_ceil(LEDGER_PAGE).max(1);
    if number == 0 || number > pages {
        return None;
    }
    let mut page = String::from(
        "<table class=\"table\" id=\"orders\">\n<thead><tr><th>Datum</th><th>Betrag</th><th>Beschreibung</th></tr></thead>\n<tbody>\n",
    );
    for booking in bookings
        .iter()
        .skip((number - 1) * LEDGER_PAGE)
        .take(LEDGER_PAGE)
    {
        let _ = writeln!(
            page,
            "<tr><td><span title=\"{}\">{}</span></td><td>{} &euro;</td><td>{}</td></tr>",
            booking.time.strftime("%d.%m.%Y %H:%M:%S"),
            booking.time.strftime("%d.%m.%Y"),
            amount(booking.cents),
            escape(&booking.text)
        );
    }
    page.push_str("</tbody></table>\n<ul class=\"pagination\">\n");
    for n in 1..=pages {
        let _ = writeln!(page, "<li><a href=\"?page={n}#orders\">{n}</a></li>");
    }
    if number < pages {
        let _ = writeln!(
            page,
            "<li><a href=\"?page={}#orders\" aria-label=\"Next\">&raquo;</a></li>",
            number + 1
        );
    }
    page.push_str("</ul>\n");
    Some(page)
}

pub fn invoices() -> String {
    let mut page = String::from(
        "<table class=\"table invoices\">\n<thead><tr><th>Rechnung</th><th>Datum</th><th>Betrag</th></tr></thead>\n<tbody>\n",
    );
    for (name, day, cents) in INVOICES {
        let _ = writeln!(
            page,
            "<tr><td><a href=\"/kunden/rechnungen/{name}\">Rechnung {}</a></td><td>{}</td><td>{} &euro;</td></tr>",
            day.strftime("%m/%Y"),
            day.strftime("%d.%m.%Y"),
            amount(cents)
        );
    }
    page.push_str("</tbody></table>\n");
    page
}

pub fn children() -> String {
    let mut page = String::from(
        "<div class=\"panel panel-default\"><div class=\"panel-heading\">Teilnehmer</div></div>\n",
    );
    for child in &CHILDREN {
        let _ = write!(
            page,
            "<div class=\"panel panel-default\">\n<div class=\"panel-heading\">{} <a class=\"btn\" href=\"/kunden/kinder/edit/{}/\">Bearbeiten</a></div>\n<table class=\"table\">\n\
<tr><td>Aktiv ab:</td><td>{}</td></tr>\n<tr><td>Geburtstag:</td><td>{}</td></tr>\n\
<tr><td>Einrichtung:</td><td>{}, {}</td></tr>\n<tr><td>Ermäßigung:</td><td>keine</td></tr>\n\
<tr><td>Allergene:</td><td>{}</td></tr>\n</table>\n</div>\n",
            escape(&child.name()),
            child.id,
            child.active_since.strftime("%d.%m.%Y"),
            child.birthday.strftime("%d.%m.%Y"),
            escape(child.facility),
            escape(child.group),
            escape(child.allergies.unwrap_or("keine"))
        );
    }
    page
}

pub fn subscription() -> String {
    let mut page = String::new();
    for child in &CHILDREN {
        let _ = write!(
            page,
            "<div class=\"panel panel-default\">\n<div class=\"panel-heading\">{} - {} &gt; {} - ab {} <a href=\"/kunden/abo/edit/{}/\">Bearbeiten</a></div>\n<table class=\"table days\">\n<tr><th></th><th>Mo</th><th>Di</th><th>Mi</th><th>Do</th><th>Fr</th></tr>\n",
            escape(&child.name()),
            escape(child.facility),
            escape(child.group),
            child.subscription_since.strftime("%d.%m.%Y"),
            child.id
        );
        let lines = child
            .subscription
            .iter()
            .filter_map(|(code, days)| Some((child.line(*code)?, *code, days)));
        for (line, code, days) in lines {
            let _ = write!(page, "<tr><td>{}</td>", escape(line.name));
            for day in 1..=5 {
                let checked = if days.contains(&day) {
                    " checked=\"checked\""
                } else {
                    ""
                };
                let _ = write!(
                    page,
                    "<td><input type=\"checkbox\" disabled=\"disabled\" name=\"mealtime_{code}\" class=\"mealtimecb{}_{code}\" value=\"{day}\"{checked} /></td>",
                    child.id
                );
            }
            page.push_str("</tr>\n");
        }
        page.push_str("</table>\n</div>\n");
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_amounts() {
        assert_eq!(amount(6300), "63,00");
        assert_eq!(amount(-350), "-3,50");
        assert_eq!(amount(5), "0,05");
    }

    #[test]
    fn escapes() {
        assert_eq!(
            escape(r#"<a href="x">&</a>"#),
            "&lt;a href=&quot;x&quot;&gt;&amp;&lt;/a&gt;"
        );
    }

    #[test]
    fn knows_weeks_only() {
        assert_eq!(
            week(
                Some((2026, 60)),
                jiff::civil::DateTime::default(),
                &Orders::new()
            ),
            None
        );
        assert_eq!(ledger(&[], 0), None);
        assert_eq!(ledger(&[], 2), None);
        assert!(ledger(&[], 1).is_some());
    }
}
