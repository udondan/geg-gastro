//! The standing orders, `/kunden/abo/`: a panel for each child, with a
//! checkbox for each menu line and weekday.

use scraper::{ElementRef, Html};

use super::{date, own_text, selector, text};
use crate::model::{Subscription, SubscriptionLine};

const WEEKDAYS: [&str; 5] = ["monday", "tuesday", "wednesday", "thursday", "friday"];

pub fn parse(document: &Html) -> Result<Vec<Subscription>, String> {
    let link = selector("a[href*=\"/kunden/abo/edit/\"]");
    let mut children = Vec::new();
    for panel in document.select(&selector("div.panel")) {
        if panel.select(&link).next().is_none() {
            continue;
        }
        children.push(child(panel)?);
    }
    if children.is_empty() {
        return Err("no standing orders".into());
    }
    Ok(children)
}

fn child(panel: ElementRef<'_>) -> Result<Subscription, String> {
    // `Muster, Max - Grundschule > Igel - ab 01.09.2026`, without the link.
    let heading = panel
        .select(&selector("div.panel-heading"))
        .next()
        .map(own_text)
        .unwrap_or_default();
    let mut parts: Vec<&str> = heading.split(" - ").collect();
    let since = parts
        .last()
        .and_then(|last| last.strip_prefix("ab "))
        .and_then(date);
    if since.is_some() {
        parts.pop();
    }
    let child = parts
        .first()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .ok_or("a standing order without a child")?;
    let place = parts
        .get(1..)
        .map(|rest| rest.join(" - "))
        .unwrap_or_default();
    let (facility, group) = match place.rsplit_once(" > ") {
        Some((facility, group)) => (super::some(facility), super::some(group)),
        None => (super::some(&place), None),
    };
    let checkbox = selector("input[type=checkbox]");
    let mut child_id = None;
    let mut lines = Vec::new();
    for row in panel.select(&selector("table.days tr")) {
        let Some(name) = row.select(&selector("td")).next().map(text) else {
            continue;
        };
        let mut days = Vec::new();
        for input in row.select(&checkbox) {
            let element = input.value();
            child_id = child_id.or_else(|| {
                element.classes().find_map(|c| {
                    c.strip_prefix("mealtimecb")?
                        .split('_')
                        .next()?
                        .parse()
                        .ok()
                })
            });
            let day = element
                .attr("value")
                .and_then(|v| v.parse::<usize>().ok())
                .and_then(|v| WEEKDAYS.get(v.checked_sub(1)?));
            if let (Some(day), true) = (day, element.attr("checked").is_some()) {
                days.push((*day).to_owned());
            }
        }
        lines.push(SubscriptionLine { line: name, days });
    }
    Ok(Subscription {
        child_id,
        child,
        facility,
        group,
        since,
        lines,
    })
}
