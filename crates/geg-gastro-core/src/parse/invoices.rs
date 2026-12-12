//! The invoices, `/kunden/rechnungen/`.

use scraper::Html;

use super::{date, selector, text};
use crate::model::{Amount, Invoice};

/// Whether a name is that of an invoice, like `Rechnung_2026_10_1234.pdf`.
/// Only such names go into a path.
pub fn is_name(name: &str) -> bool {
    let Some(rest) = name
        .strip_prefix("Rechnung_")
        .and_then(|rest| rest.strip_suffix(".pdf"))
    else {
        return false;
    };
    let parts: Vec<&str> = rest.split('_').collect();
    matches!(parts[..], [year, month, number]
        if year.len() == 4 && month.len() == 2 && !number.is_empty()
            && parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit())))
}

pub fn parse(document: &Html) -> Result<Vec<Invoice>, String> {
    let table = document
        .select(&selector("table.invoices"))
        .next()
        .ok_or("no invoices")?;
    let cell = selector("td");
    let mut invoices = Vec::new();
    for row in table.select(&selector("tr")) {
        let cells: Vec<_> = row.select(&cell).collect();
        let [link, day, amount] = cells[..] else {
            continue;
        };
        let name = link
            .select(&selector("a[href]"))
            .next()
            .and_then(|a| a.value().attr("href")?.rsplit('/').next())
            .filter(|name| is_name(name))
            .ok_or_else(|| format!("no invoice in {:?}", text(link)))?;
        invoices.push(Invoice {
            name: name.to_owned(),
            date: date(&text(day)).ok_or_else(|| format!("no date in {:?}", text(day)))?,
            amount: Amount::parse(&text(amount))
                .ok_or_else(|| format!("no amount in {:?}", text(amount)))?,
        });
    }
    invoices.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| b.name.cmp(&a.name)));
    Ok(invoices)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_invoice_names() {
        assert!(is_name("Rechnung_2026_10_1234.pdf"));
        for name in [
            "Rechnung_2026_10_.pdf",
            "Rechnung_2026_1_1.pdf",
            "Rechnung_26_10_1.pdf",
            "Rechnung_2026_10_1",
            "Rechnung_2026_10_1_2.pdf",
            "Rechnung_2026_10_../x.pdf",
            "../Rechnung_2026_10_1.pdf",
            "Rechnung_2026_1a_1.pdf",
        ] {
            assert!(!is_name(name), "{name}");
        }
    }
}
