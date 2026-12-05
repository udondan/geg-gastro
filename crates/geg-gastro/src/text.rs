//! The text output for people.
//!
//! Texts from the portal, like menu descriptions and names, go through
//! [`clean`], so that they cannot send control sequences to the terminal.

use std::io::Write;

use geg_gastro_core::model::{
    Account, ErrorBody, Invoices, Ledger, OrderChange, Orders, Subscriptions,
};
use jiff::civil::{Date, DateTime};

mod menu;

pub(crate) use menu::menu;

type Result = anyhow::Result<()>;

/// The lines of an output, written at once.
#[derive(Default)]
struct Text(String);

impl Text {
    fn line(&mut self, line: impl std::fmt::Display) {
        self.0.push_str(&line.to_string());
        self.0.push('\n');
    }

    fn write(self, out: &mut impl Write) -> Result {
        Ok(out.write_all(self.0.as_bytes())?)
    }
}

/// `text` without control characters: line breaks and tabs become spaces,
/// others are left out.
pub(crate) fn clean(text: &str) -> String {
    text.chars()
        .filter_map(|c| match c {
            '\n' | '\r' | '\t' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect()
}

/// Like `Mon 2026-11-30`.
fn day(date: Date) -> String {
    date.strftime("%a %Y-%m-%d").to_string()
}

/// Like `2026-11-29 12:00`.
fn time(time: DateTime) -> String {
    time.strftime("%Y-%m-%d %H:%M").to_string()
}

/// `, Facility, Group` of what is known.
fn place(facility: Option<&String>, group: Option<&String>) -> String {
    facility
        .into_iter()
        .chain(group)
        .flat_map(|part| [", ".to_owned(), clean(part)])
        .collect()
}

pub(crate) fn account(account: &Account, out: &mut impl Write) -> Result {
    let mut t = Text::default();
    t.line(format_args!("Balance: {}", account.balance));
    for child in &account.children {
        t.line("");
        t.line(format_args!("{} (number {})", clean(&child.name), child.id));
        let place = place(child.facility.as_ref(), child.group.as_ref());
        if let Some(place) = place.strip_prefix(", ") {
            t.line(format_args!("  {place}"));
        }
        let rows = [
            ("active since", child.active_since.map(|d| d.to_string())),
            ("birthday", child.birthday.map(|d| d.to_string())),
            ("discount", child.discount.as_deref().map(clean)),
            ("allergies", child.allergies.as_deref().map(clean)),
        ];
        for (label, value) in rows {
            if let Some(value) = value {
                t.line(format_args!("  {label}: {value}"));
            }
        }
    }
    t.write(out)
}

pub(crate) fn orders(orders: &Orders, out: &mut impl Write) -> Result {
    let mut t = Text::default();
    t.line(format_args!("Orders from {} to {}", orders.from, orders.to));
    for child in &orders.children {
        t.line("");
        t.line(format_args!("{}", clean(&child.child)));
        if child.orders.is_empty() {
            t.line(format_args!("  none"));
        }
        for order in &child.orders {
            let quantity = match order.quantity {
                1 => String::new(),
                n => format!(" x{n}"),
            };
            t.line(format_args!(
                "  {}  {}{quantity}: {}",
                day(order.date),
                clean(&order.line),
                clean(&order.description)
            ));
        }
    }
    t.write(out)
}

/// What an order or a cancellation changed.
pub(crate) fn change(change: &OrderChange, out: &mut impl Write) -> Result {
    let mut t = Text::default();
    let done = if change.ordered > 0 {
        "Ordered"
    } else {
        "Cancelled"
    };
    t.line(format_args!(
        "{done} {} for {} on {}: {}",
        clean(&change.line),
        clean(&change.child),
        day(change.date),
        clean(&change.description)
    ));
    t.line(format_args!(
        "Balance: {} ({}{})",
        change.balance,
        if change.change.cents > 0 { "+" } else { "" },
        change.change
    ));
    t.write(out)
}

pub(crate) fn ledger(ledger: &Ledger, out: &mut impl Write) -> Result {
    let mut t = Text::default();
    t.line(format_args!("Balance: {}", ledger.balance));
    t.line(format_args!(
        "Bookings from {} to {}",
        ledger.from, ledger.to
    ));
    if ledger.entries.is_empty() {
        t.line(format_args!("  none"));
    }
    for entry in &ledger.entries {
        t.line(format_args!(
            "  {}  {:>12}  {}",
            time(entry.time),
            entry.amount.to_string(),
            clean(&entry.text)
        ));
    }
    t.write(out)
}

pub(crate) fn invoices(invoices: &Invoices, out: &mut impl Write) -> Result {
    let mut t = Text::default();
    if invoices.invoices.is_empty() {
        t.line(format_args!("No invoices."));
    }
    for invoice in &invoices.invoices {
        t.line(format_args!(
            "{}  {:>12}  {}",
            invoice.date,
            invoice.amount.to_string(),
            clean(&invoice.name)
        ));
    }
    t.write(out)
}

pub(crate) fn subscription(subscriptions: &Subscriptions, out: &mut impl Write) -> Result {
    let mut t = Text::default();
    for (index, child) in subscriptions.children.iter().enumerate() {
        if index > 0 {
            t.line("");
        }
        let place = place(child.facility.as_ref(), child.group.as_ref());
        let since = child
            .since
            .map(|since| format!(", since {since}"))
            .unwrap_or_default();
        t.line(format_args!("{}{place}{since}", clean(&child.child)));
        for line in &child.lines {
            let days = if line.days.is_empty() {
                "none".to_owned()
            } else {
                line.days.join(", ")
            };
            t.line(format_args!("  {}: {days}", clean(&line.line)));
        }
    }
    t.write(out)
}

pub(crate) fn error(body: &ErrorBody, out: &mut impl Write) -> Result {
    let mut t = Text::default();
    t.line(format_args!("Error: {}", clean(&body.error)));
    if !body.candidates.is_empty() {
        t.line(format_args!("Candidates:"));
    }
    for candidate in &body.candidates {
        t.line(format_args!("  {}", clean(candidate)));
    }
    t.write(out)
}

#[cfg(test)]
mod tests {
    use geg_gastro_core::model::{Amount, Child, ChildOrders, Order, Week};

    use super::*;
    use crate::output::tests::text;

    #[test]
    fn cleans_control_characters() {
        assert_eq!(clean("a\nb\tc\u{1b}[31md"), "a b c[31md");
    }

    fn date(text: &str) -> Date {
        text.parse().unwrap()
    }

    #[test]
    fn prints_what_is_missing() {
        let account = Account {
            balance: Amount { cents: -150 },
            children: vec![Child {
                id: 1,
                name: "Muster, Max".to_owned(),
                facility: None,
                group: None,
                active_since: None,
                birthday: None,
                discount: Some("Bildungspaket".to_owned()),
                allergies: None,
            }],
        };
        assert_eq!(
            text(|out| super::account(&account, out)),
            "Balance: -1.50 EUR\n\nMuster, Max (number 1)\n  discount: Bildungspaket\n"
        );
        let week = Week {
            id: "2026-W53".to_owned(),
            monday: date("2026-12-28"),
            note: Some("Ferien".to_owned()),
            children: Vec::new(),
            weeks: Vec::new(),
        };
        assert_eq!(
            text(|out| menu(&week, out)),
            "Week 2026-W53, from Mon 2026-12-28\nFerien\n"
        );
        assert_eq!(
            text(|out| invoices(
                &Invoices {
                    invoices: Vec::new()
                },
                out
            )),
            "No invoices.\n"
        );
    }

    #[test]
    fn counts_orders() {
        let orders = Orders {
            from: date("2026-12-01"),
            to: date("2026-12-02"),
            children: vec![
                ChildOrders {
                    child_id: None,
                    child: "Muster, Max".to_owned(),
                    orders: vec![Order {
                        date: date("2026-12-01"),
                        line: "Veggie".to_owned(),
                        description: "Suppe".to_owned(),
                        quantity: 2,
                    }],
                },
                ChildOrders {
                    child_id: None,
                    child: "Muster, Mia".to_owned(),
                    orders: Vec::new(),
                },
            ],
        };
        assert_eq!(
            text(|out| super::orders(&orders, out)),
            "Orders from 2026-12-01 to 2026-12-02\n\nMuster, Max\n  Tue 2026-12-01  Veggie x2: Suppe\n\nMuster, Mia\n  none\n"
        );
    }

    #[test]
    fn lists_candidates() {
        let body = ErrorBody {
            error: "\"Muster\" fits several children".to_owned(),
            status: "ambiguous_child".to_owned(),
            candidates: vec!["Muster, Max".to_owned(), "Muster, Mia".to_owned()],
        };
        assert_eq!(
            text(|out| error(&body, out)),
            "Error: \"Muster\" fits several children\nCandidates:\n  Muster, Max\n  Muster, Mia\n"
        );
    }
}
