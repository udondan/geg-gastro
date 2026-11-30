//! The parsers of the portal's pages: pure functions from HTML to the model.
//! An `Err` names what is missing, for [`crate::Error::UnexpectedPage`].

pub mod children;
pub mod invoices;
pub mod ledger;
pub mod login;
pub mod order;
pub mod orders;
pub mod subscription;
pub mod week;

use jiff::civil::{Date, DateTime};
use scraper::{ElementRef, Html, Selector};

use crate::model::Amount;

/// A selector from a constant.
pub(crate) fn selector(css: &str) -> Selector {
    Selector::parse(css).unwrap_or_else(|error| panic!("invalid selector {css}: {error}"))
}

/// The text of an element, with whitespace collapsed to single spaces.
pub(crate) fn text(element: ElementRef<'_>) -> String {
    collapse(element.text())
}

/// The text directly in an element, without that of its children, like a
/// heading without the text of a link in it.
pub(crate) fn own_text(element: ElementRef<'_>) -> String {
    collapse(
        element
            .children()
            .filter_map(|node| node.value().as_text())
            .map(|text| &**text),
    )
}

/// Text pieces joined, with whitespace collapsed to single spaces.
pub(crate) fn collapse<'a>(pieces: impl Iterator<Item = &'a str>) -> String {
    pieces
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

/// A description of a menu: the courses, which the portal separates by
/// `***`, joined by ` / `.
pub(crate) fn description(text: &str) -> String {
    text.split("***")
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" / ")
}

/// The balance in the header of every page after the login.
pub fn balance(document: &Html) -> Option<Amount> {
    document
        .select(&selector("#header_account_balance_value"))
        .next()
        .and_then(|element| Amount::parse(&text(element)))
}

/// A date like `30.11.2026` or `30.11.26`.
pub(crate) fn date(text: &str) -> Option<Date> {
    let mut parts = text.trim().split('.');
    let day: i8 = parts.next()?.trim().parse().ok()?;
    let month: i8 = parts.next()?.trim().parse().ok()?;
    let year = parts.next()?.trim();
    if parts.next().is_some() {
        return None;
    }
    let year: i16 = match year.len() {
        2 => 2000 + year.parse::<i16>().ok()?,
        4 => year.parse().ok()?,
        _ => return None,
    };
    Date::new(year, month, day).ok()
}

/// A time like `01.12.26 08:30` or `28.11.2026 12:28:14`.
pub(crate) fn datetime(text: &str) -> Option<DateTime> {
    let (day, time) = text.trim().split_once(' ')?;
    let mut parts = time.trim().split(':');
    let hour: i8 = parts.next()?.parse().ok()?;
    let minute: i8 = parts.next()?.parse().ok()?;
    let second: i8 = parts.next().map_or(Some(0), |s| s.parse().ok())?;
    if parts.next().is_some() {
        return None;
    }
    let time = jiff::civil::Time::new(hour, minute, second, 0).ok()?;
    Some(date(day)?.to_datetime(time))
}

/// A date at the end of a text, like in `Montag, 30.11.26`.
pub(crate) fn trailing_date(text: &str) -> Option<Date> {
    date(text.rsplit(' ').next()?)
}

/// "Name, facility and group": the heading `Muster, Max` with
/// `(Grundschule, Igel)`, split at the last comma.
pub(crate) fn facility_group(text: &str) -> (Option<String>, Option<String>) {
    let text = text.trim();
    let text = text
        .strip_prefix('(')
        .and_then(|t| t.strip_suffix(')'))
        .unwrap_or(text)
        .trim();
    if text.is_empty() {
        return (None, None);
    }
    match text.rsplit_once(", ") {
        Some((facility, group)) => (some(facility), some(group)),
        None => (some(text), None),
    }
}

/// A text, `None` if empty.
pub(crate) fn some(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date as d;

    #[test]
    fn parses_dates() {
        assert_eq!(date("30.11.2026"), Some(d(2026, 11, 30)));
        assert_eq!(date(" 04.12.26 "), Some(d(2026, 12, 4)));
        for text in [
            "",
            "30.11",
            "30.11.026",
            "31.02.2026",
            "a.11.2026",
            "1.2.2026.1",
            "30.x.26",
        ] {
            assert_eq!(date(text), None, "{text}");
        }
        assert_eq!(trailing_date("Montag, 30.11.26"), Some(d(2026, 11, 30)));
    }

    #[test]
    fn parses_times() {
        assert_eq!(
            datetime("01.12.26 08:30"),
            Some(d(2026, 12, 1).at(8, 30, 0, 0))
        );
        assert_eq!(
            datetime("28.11.2026 12:28:14"),
            Some(d(2026, 11, 28).at(12, 28, 14, 0))
        );
        for text in [
            "",
            "01.12.26",
            "01.12.26 08",
            "01.12.26 x:30",
            "01.12.26 08:x",
            "01.12.26 08:30:x",
            "01.12.26 08:30:00:00",
            "01.12.26 25:30",
            "40.12.26 08:30",
        ] {
            assert_eq!(datetime(text), None, "{text}");
        }
    }

    #[test]
    fn splits_facility_and_group() {
        assert_eq!(
            facility_group("(Grundschule Am Park, Igel)"),
            (Some("Grundschule Am Park".into()), Some("Igel".into()))
        );
        assert_eq!(
            facility_group("Schule, Nord, 6b"),
            (Some("Schule, Nord".into()), Some("6b".into()))
        );
        assert_eq!(facility_group("Schule"), (Some("Schule".into()), None));
        assert_eq!(facility_group(" () "), (None, None));
    }

    #[test]
    fn joins_courses() {
        assert_eq!(
            description("Suppe *** Nudeln mit Soße *** "),
            "Suppe / Nudeln mit Soße"
        );
        assert_eq!(collapse(["a \n b", " ", "c"].into_iter()), "a b c");
    }

    #[test]
    fn reads_the_balance() {
        let html = Html::parse_document(
            r#"<p>Guthaben: <span id="header_account_balance_value">63,00</span> &euro;</p>"#,
        );
        assert_eq!(balance(&html), Some(Amount { cents: 6300 }));
        assert_eq!(balance(&Html::parse_document("<p></p>")), None);
    }
}
