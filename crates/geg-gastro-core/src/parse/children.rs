//! The participants, `/kunden/kinder/`: a panel with a table for each child.

use scraper::Html;

use super::{date, facility_group, own_text, selector, some, text};
use crate::model::Child;

pub fn parse(document: &Html) -> Result<Vec<Child>, String> {
    let link = selector("a[href*=\"/kunden/kinder/edit/\"]");
    let heading = selector("div.panel-heading");
    let row = selector("tr");
    let cell = selector("td");
    let mut children = Vec::new();
    for panel in document.select(&selector("div.panel")) {
        let Some(edit) = panel.select(&link).next() else {
            continue;
        };
        let id = edit
            .value()
            .attr("href")
            .and_then(|href| href.trim_end_matches('/').rsplit('/').next()?.parse().ok())
            .ok_or("a child without a number")?;
        // The heading without the text of the link.
        let name = panel
            .select(&heading)
            .next()
            .map(own_text)
            .filter(|name| !name.is_empty())
            .ok_or("a child without a name")?;
        let mut child = Child {
            id,
            name,
            facility: None,
            group: None,
            active_since: None,
            birthday: None,
            discount: None,
            allergies: None,
        };
        for row in panel.select(&row) {
            let cells: Vec<String> = row.select(&cell).map(text).collect();
            let [label, value] = &cells[..] else {
                continue;
            };
            let value = some(value).filter(|v| !v.eq_ignore_ascii_case("keine"));
            match label.trim_end_matches(':') {
                "Aktiv ab" => child.active_since = value.as_deref().and_then(date),
                "Geburtstag" => child.birthday = value.as_deref().and_then(date),
                "Einrichtung" => {
                    (child.facility, child.group) =
                        value.as_deref().map_or((None, None), facility_group);
                }
                "Ermäßigung" => child.discount = value,
                "Allergene" => child.allergies = value,
                _ => {}
            }
        }
        children.push(child);
    }
    if children.is_empty() {
        return Err("no children".into());
    }
    Ok(children)
}
