//! The text output for people.
//!
//! Texts from the portal, like menu descriptions and names, go through
//! [`clean`], so that they cannot send control sequences to the terminal.

use std::io::Write;

use geg_gastro_core::model::{
    Account, ErrorBody, Invoices, Ledger, Meal, Orders, Subscriptions, Week,
};
use jiff::civil::{Date, DateTime};

type Result = anyhow::Result<()>;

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
    writeln!(out, "Balance: {}", account.balance)?;
    for child in &account.children {
        writeln!(out)?;
        writeln!(out, "{} (number {})", clean(&child.name), child.id)?;
        let place = place(child.facility.as_ref(), child.group.as_ref());
        if let Some(place) = place.strip_prefix(", ") {
            writeln!(out, "  {place}")?;
        }
        let rows = [
            ("active since", child.active_since.map(|d| d.to_string())),
            ("birthday", child.birthday.map(|d| d.to_string())),
            ("discount", child.discount.as_deref().map(clean)),
            ("allergies", child.allergies.as_deref().map(clean)),
        ];
        for (label, value) in rows {
            if let Some(value) = value {
                writeln!(out, "  {label}: {value}")?;
            }
        }
    }
    Ok(())
}

/// What can be done with a meal, like `ordered, cancel until …`.
fn state(meal: &Meal) -> String {
    let mut parts = Vec::new();
    if !meal.orderable {
        parts.push("comes with the meal".to_owned());
    }
    if meal.ordered > 0 {
        parts.push(match meal.ordered {
            1 => "ordered".to_owned(),
            n => format!("ordered {n}"),
        });
    }
    match (meal.can_order, meal.order_until) {
        (true, Some(until)) => parts.push(format!("order until {}", time(until))),
        (true, None) => parts.push("can be ordered".to_owned()),
        (false, _) => {}
    }
    if meal.can_cancel {
        let until = meal
            .cancel_until
            .map(|until| format!(" until {}", time(until)))
            .unwrap_or_default();
        parts.push(format!("cancel{until}"));
    }
    if let Some(note) = &meal.note {
        parts.push(clean(note));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" [{}]", parts.join(", "))
    }
}

pub(crate) fn menu(week: &Week, out: &mut impl Write) -> Result {
    writeln!(out, "Week {}, from {}", week.id, day(week.monday))?;
    if let Some(note) = &week.note {
        writeln!(out, "{}", clean(note))?;
    }
    for child in &week.children {
        writeln!(out)?;
        let place = place(child.facility.as_ref(), child.group.as_ref());
        writeln!(out, "{}{place}", clean(&child.child))?;
        for date in &child.days {
            writeln!(out, "  {}", day(date.date))?;
            if let Some(reason) = &date.closed {
                writeln!(out, "    closed: {}", clean(reason))?;
            }
            for meal in &date.meals {
                let marker = if meal.ordered > 0 { '*' } else { '-' };
                writeln!(
                    out,
                    "    {marker} {}: {}{}",
                    clean(&meal.line),
                    clean(&meal.description),
                    state(meal)
                )?;
            }
        }
    }
    let weeks: Vec<&str> = week.weeks.iter().map(|w| w.id.as_str()).collect();
    if !weeks.is_empty() {
        writeln!(out)?;
        writeln!(out, "Weeks: {}", weeks.join(", "))?;
    }
    Ok(())
}

pub(crate) fn orders(orders: &Orders, out: &mut impl Write) -> Result {
    writeln!(out, "Orders from {} to {}", orders.from, orders.to)?;
    for child in &orders.children {
        writeln!(out)?;
        writeln!(out, "{}", clean(&child.child))?;
        if child.orders.is_empty() {
            writeln!(out, "  none")?;
        }
        for order in &child.orders {
            let quantity = match order.quantity {
                1 => String::new(),
                n => format!(" x{n}"),
            };
            writeln!(
                out,
                "  {}  {}{quantity}: {}",
                day(order.date),
                clean(&order.line),
                clean(&order.description)
            )?;
        }
    }
    Ok(())
}

pub(crate) fn ledger(ledger: &Ledger, out: &mut impl Write) -> Result {
    writeln!(out, "Balance: {}", ledger.balance)?;
    writeln!(out, "Bookings from {} to {}", ledger.from, ledger.to)?;
    if ledger.entries.is_empty() {
        writeln!(out, "  none")?;
    }
    for entry in &ledger.entries {
        writeln!(
            out,
            "  {}  {:>12}  {}",
            time(entry.time),
            entry.amount.to_string(),
            clean(&entry.text)
        )?;
    }
    Ok(())
}

pub(crate) fn invoices(invoices: &Invoices, out: &mut impl Write) -> Result {
    if invoices.invoices.is_empty() {
        writeln!(out, "No invoices.")?;
    }
    for invoice in &invoices.invoices {
        writeln!(
            out,
            "{}  {:>12}  {}",
            invoice.date,
            invoice.amount.to_string(),
            clean(&invoice.name)
        )?;
    }
    Ok(())
}

pub(crate) fn subscription(subscriptions: &Subscriptions, out: &mut impl Write) -> Result {
    for (index, child) in subscriptions.children.iter().enumerate() {
        if index > 0 {
            writeln!(out)?;
        }
        let place = place(child.facility.as_ref(), child.group.as_ref());
        let since = child
            .since
            .map(|since| format!(", since {since}"))
            .unwrap_or_default();
        writeln!(out, "{}{place}{since}", clean(&child.child))?;
        for line in &child.lines {
            let days = if line.days.is_empty() {
                "none".to_owned()
            } else {
                line.days.join(", ")
            };
            writeln!(out, "  {}: {days}", clean(&line.line))?;
        }
    }
    Ok(())
}

pub(crate) fn error(body: &ErrorBody, out: &mut impl Write) -> Result {
    writeln!(out, "Error: {}", clean(&body.error))?;
    if !body.candidates.is_empty() {
        writeln!(out, "Candidates:")?;
    }
    for candidate in &body.candidates {
        writeln!(out, "  {}", clean(candidate))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::tests::text;

    #[test]
    fn cleans_control_characters() {
        assert_eq!(clean("a\nb\tc\u{1b}[31md"), "a b c[31md");
    }

    #[test]
    fn describes_meals() {
        let meal = Meal {
            line: "Veggie".to_owned(),
            description: "Suppe".to_owned(),
            allergens: Vec::new(),
            orderable: true,
            ordered: 2,
            can_order: true,
            can_cancel: true,
            order_until: None,
            cancel_until: None,
            can_reorder: true,
            note: Some("Hinweis".to_owned()),
        };
        assert_eq!(
            state(&meal),
            " [ordered 2, can be ordered, cancel, Hinweis]"
        );
        let side = Meal {
            orderable: false,
            ordered: 0,
            can_order: false,
            can_cancel: false,
            note: None,
            ..meal
        };
        assert_eq!(state(&side), " [comes with the meal]");
        assert_eq!(
            state(&Meal {
                orderable: true,
                ..side
            }),
            ""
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
