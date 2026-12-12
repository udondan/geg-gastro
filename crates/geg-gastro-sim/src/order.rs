//! Orders and cancellations: the request the order buttons of a week send,
//! and its JSON answer.

use jiff::civil::{Date, Weekday};

use crate::data::{self, CHILDREN, Child, MENU_WEEKS};
use crate::pages::{Orders, amount};

/// What an order or a cancellation changes.
pub struct Account<'a> {
    pub now: jiff::civil::DateTime,
    pub balance: &'a mut i64,
    pub orders: &'a mut Orders,
}

/// Sets the quantity the query asks for, on the page of `week`, and answers
/// like the portal: the new quantity and balance, or an error.
pub fn order(week: (i16, i8), query: &[(String, String)], account: &mut Account<'_>) -> String {
    match change(week, query, account) {
        Ok((quantity, id)) => format!(
            r#"{{"error": false, "quantity": {quantity}, "order_possible": true, "id": "{id}", "account_balance": "{}", "order_brief_html": "", "change": {{}}}}"#,
            amount(*account.balance)
        ),
        Err(message) => refusal(message, *account.balance),
    }
}

/// The answer to a refused order.
pub fn refusal(message: &str, balance: i64) -> String {
    let message: String = message
        .chars()
        .map(|c| match c {
            '"' | '\\' => format!("\\{c}"),
            c if c < ' ' => format!("\\u{:04x}", u32::from(c)),
            c => c.to_string(),
        })
        .collect();
    format!(
        r#"{{"error": true, "message": "{message}", "account_balance": "{}"}}"#,
        amount(balance)
    )
}

const UNKNOWN: &str = "Unbekanntes Menü.";

/// The meal an order key names.
struct Meal {
    child: &'static Child,
    day: Date,
    code: i64,
    menu: i64,
}

fn change(
    week: (i16, i8),
    query: &[(String, String)],
    account: &mut Account<'_>,
) -> Result<(u32, String), &'static str> {
    let quantity: u32 = crate::field(query, "quantity")
        .and_then(|q| q.parse().ok())
        .filter(|&q| q <= 1)
        .ok_or("Bestellmenge darf nicht höher sein als 1")?;
    let meal = crate::field(query, "order")
        .and_then(meal)
        .filter(|meal| meal.offered(week))
        .ok_or(UNKNOWN)?;
    if quantity == 1 {
        book(&meal, account)?;
    } else {
        unbook(&meal, account)?;
    }
    Ok((quantity, format!("{}-{}", meal.child.id, meal.menu)))
}

/// The meal of a key like `11111-40021-1`.
fn meal(key: &str) -> Option<Meal> {
    let mut parts = key.split('-');
    let child: u64 = parts.next()?.parse().ok()?;
    let menu: i64 = parts.next()?.parse().ok()?;
    let child = CHILDREN.iter().find(|c| c.id == child)?;
    let (day, code) = data::menu_of(menu)?;
    child.line(code).filter(|line| line.orderable)?;
    Some(Meal {
        child,
        day,
        code,
        menu,
    })
}

impl Meal {
    /// Whether the page of `week` offers the meal.
    fn offered(&self, week: (i16, i8)) -> bool {
        let iso = self.day.iso_week_date();
        let in_week = (iso.year(), iso.week()) == week && MENU_WEEKS.contains(&week);
        let weekday = !matches!(self.day.weekday(), Weekday::Saturday | Weekday::Sunday);
        in_week && weekday && self.child.closed(self.day).is_none()
    }
}

fn book(meal: &Meal, account: &mut Account<'_>) -> Result<(), &'static str> {
    let slot = (meal.child.id, meal.day);
    let refusal = if account.orders.contains_key(&slot) {
        Some("Nur ein Mittagessen pro Tag kann bestellt werden.")
    } else if account.now > data::order_until(meal.day) {
        Some("Die Bestellfrist ist abgelaufen.")
    } else if *account.balance < meal.child.price_cents {
        Some("Ihr Guthaben reicht für diese Bestellung nicht aus.")
    } else {
        None
    };
    refusal.map_or(Ok(()), Err)?;
    account.orders.insert(slot, meal.code);
    *account.balance -= meal.child.price_cents;
    Ok(())
}

fn unbook(meal: &Meal, account: &mut Account<'_>) -> Result<(), &'static str> {
    let slot = (meal.child.id, meal.day);
    let refusal = if account.orders.get(&slot) != Some(&meal.code) {
        Some("Dieses Menü ist nicht bestellt.")
    } else if account.now > data::cancel_until(meal.day) {
        Some("Die Abbestellfrist ist abgelaufen.")
    } else {
        None
    };
    refusal.map_or(Ok(()), Err)?;
    account.orders.remove(&slot);
    *account.balance += meal.child.price_cents;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NOW;

    const WEEK: (i16, i8) = (2026, 49);

    /// Sends `query` to the week 2026-W49 and returns the answer and the
    /// balance.
    fn send(query: &str, balance: i64, now: jiff::civil::DateTime) -> (String, i64) {
        let query: Vec<(String, String)> = form_urlencoded::parse(query.as_bytes())
            .into_owned()
            .collect();
        let mut balance = balance;
        let mut orders = Orders::new();
        orders.insert((22222, jiff::civil::date(2026, 12, 1)), 1);
        let answer = order(
            WEEK,
            &query,
            &mut Account {
                now,
                balance: &mut balance,
                orders: &mut orders,
            },
        );
        (answer, balance)
    }

    fn message(answer: &str) -> &str {
        answer
            .split_once(r#""message": ""#)
            .and_then(|(_, rest)| rest.split_once('"'))
            .map_or("", |(message, _)| message)
    }

    #[test]
    fn orders_and_cancels() {
        let (answer, balance) = send("order=11111-40011-1&quantity=1", 6300, NOW);
        assert!(answer.contains(r#""quantity": 1"#), "{answer}");
        assert!(answer.contains(r#""account_balance": "59,50""#), "{answer}");
        assert_eq!(balance, 5950);
        let (answer, balance) = send("order=22222-40011-0&quantity=0", 6300, NOW);
        assert!(answer.contains(r#""quantity": 0"#), "{answer}");
        assert_eq!(balance, 6720);
    }

    #[test]
    fn refuses_what_the_portal_refuses() {
        let late = jiff::civil::date(2026, 12, 1).at(9, 0, 0, 0);
        let cases = [
            (
                "order=11111-40011-1",
                NOW,
                "Bestellmenge darf nicht höher sein als 1",
            ),
            (
                "order=11111-40011-1&quantity=2",
                NOW,
                "Bestellmenge darf nicht höher sein als 1",
            ),
            ("quantity=1", NOW, "Unbekanntes Menü."),
            ("order=x-40011-1&quantity=1", NOW, "Unbekanntes Menü."),
            ("order=11111-x-1&quantity=1", NOW, "Unbekanntes Menü."),
            ("order=33333-40011-1&quantity=1", NOW, "Unbekanntes Menü."),
            ("order=11111-39999-1&quantity=1", NOW, "Unbekanntes Menü."),
            ("order=11111-40013-1&quantity=1", NOW, "Unbekanntes Menü."),
            ("order=11111-40014-1&quantity=1", NOW, "Unbekanntes Menü."),
            ("order=11111-40071-1&quantity=1", NOW, "Unbekanntes Menü."),
            ("order=11111-40051-1&quantity=1", NOW, "Unbekanntes Menü."),
            ("order=11111-40231-1&quantity=1", NOW, "Unbekanntes Menü."),
            (
                "order=22222-40012-1&quantity=1",
                NOW,
                "Nur ein Mittagessen pro Tag kann bestellt werden.",
            ),
            (
                "order=11111-40011-1&quantity=1",
                late,
                "Die Bestellfrist ist abgelaufen.",
            ),
            (
                "order=11111-40011-0&quantity=0",
                NOW,
                "Dieses Menü ist nicht bestellt.",
            ),
            (
                "order=22222-40012-0&quantity=0",
                NOW,
                "Dieses Menü ist nicht bestellt.",
            ),
            (
                "order=22222-40011-0&quantity=0",
                late,
                "Die Abbestellfrist ist abgelaufen.",
            ),
        ];
        for (query, now, expected) in cases {
            let (answer, balance) = send(query, 6300, now);
            assert_eq!(message(&answer), expected, "{query}");
            assert_eq!(balance, 6300, "{query}");
        }
        let (answer, _) = send("order=11111-40011-1&quantity=1", 100, NOW);
        assert_eq!(
            message(&answer),
            "Ihr Guthaben reicht für diese Bestellung nicht aus."
        );
    }

    #[test]
    fn escapes_messages() {
        assert_eq!(
            refusal("a \"b\" \\c\nd\te", 100),
            r#"{"error": true, "message": "a \"b\" \\c\u000ad\u0009e", "account_balance": "1,00"}"#
        );
    }
}
