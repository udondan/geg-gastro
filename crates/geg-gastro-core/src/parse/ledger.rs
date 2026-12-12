//! A page of the bookings, `/kunden/guthaben/?page=N`, newest first.

use scraper::Html;

use super::{date, datetime, selector, text};
use crate::model::{Amount, EntryKind, LedgerEntry, LedgerMeal};

/// The bookings of a page and the number of the next page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub entries: Vec<LedgerEntry>,
    pub next: Option<u32>,
}

pub fn parse(document: &Html) -> Result<Page, String> {
    let header = selector("th");
    let table = document
        .select(&selector("table"))
        .find(|table| table.select(&header).any(|th| text(th) == "Betrag"))
        .ok_or("no bookings")?;
    let cell = selector("td");
    let mut entries = Vec::new();
    for row in table.select(&selector("tr")) {
        let cells: Vec<_> = row.select(&cell).collect();
        let [time, amount, description] = cells[..] else {
            continue;
        };
        let time = time
            .select(&selector("span[title]"))
            .next()
            .and_then(|span| datetime(span.value().attr("title")?))
            .or_else(|| Some(date(&text(time))?.to_datetime(jiff::civil::Time::midnight())))
            .ok_or_else(|| format!("no time in {:?}", text(time)))?;
        let amount = Amount::parse(&text(amount))
            .ok_or_else(|| format!("no amount in {:?}", text(amount)))?;
        let label = text(description);
        let meal = meal(&label);
        let kind = match (&meal, amount.cents > 0) {
            (Some(_), _) => EntryKind::Meal,
            (None, true) => EntryKind::Payment,
            (None, false) => EntryKind::Other,
        };
        entries.push(LedgerEntry {
            time,
            amount,
            kind,
            text: label,
            meal,
        });
    }
    let next = document
        .select(&selector("ul.pagination a[aria-label=Next]"))
        .next()
        .and_then(|link| {
            let href = link.value().attr("href")?;
            let query = href.split_once('?')?.1.split('#').next()?;
            form_page(query)
        });
    Ok(Page { entries, next })
}

/// The `page` of a query like `page=2`.
fn form_page(query: &str) -> Option<u32> {
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix("page="))
        .and_then(|page| page.parse().ok())
}

/// A meal booking: `Veggie, 04.12.2026, Max Muster`.
fn meal(text: &str) -> Option<LedgerMeal> {
    let mut parts = text.rsplitn(3, ", ");
    let child = parts.next()?.trim();
    let day = date(parts.next()?)?;
    let line = parts.next()?.trim();
    (!child.is_empty() && !line.is_empty()).then(|| LedgerMeal {
        line: line.to_owned(),
        date: day,
        child: child.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_meals() {
        let meal = meal("Salatteller mit Brot, 04.12.2026, Max Muster").unwrap();
        assert_eq!(meal.line, "Salatteller mit Brot");
        assert_eq!(meal.date, jiff::civil::date(2026, 12, 4));
        assert_eq!(meal.child, "Max Muster");
        for text in [
            "Überweisungseingang vom 20.02.2031",
            "a, b, c",
            ", 04.12.2026, Max",
            "Veggie, 04.12.2026, ",
            "04.12.2026, Max",
        ] {
            assert_eq!(super::meal(text), None, "{text}");
        }
    }

    #[test]
    fn reads_the_page_number() {
        assert_eq!(form_page("page=3"), Some(3));
        assert_eq!(form_page("x=1&page=12"), Some(12));
        assert_eq!(form_page("x=1"), None);
        assert_eq!(form_page("page=x"), None);
    }
}
