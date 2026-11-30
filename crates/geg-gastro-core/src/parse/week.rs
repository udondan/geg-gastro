//! The menu of a week, `/kunden/essen/<year>/<week>/`.
//!
//! The page has a table for each child. Each menu line takes four rows: the
//! descriptions, the allergens, the ordered quantity and the order buttons,
//! with a column for each day. The view for small screens repeats it all and
//! is ignored.

use jiff::civil::{Date, DateTime, ISOWeekDate, Weekday};
use scraper::{ElementRef, Html};

use super::{collapse, datetime, description, facility_group, selector, some, text, trailing_date};
use crate::model::{ChildWeek, Day, Meal, Week, WeekRef};

/// An ISO week.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct WeekId {
    pub year: i16,
    pub week: i8,
}

impl WeekId {
    /// The week of a day.
    pub fn of(date: Date) -> Self {
        let iso = date.iso_week_date();
        Self {
            year: iso.year(),
            week: iso.week(),
        }
    }

    /// Parses `2026-W50`, also in lower case and without the `W`.
    pub fn parse(text: &str) -> Option<Self> {
        let (year, week) = text.trim().split_once('-')?;
        let week = week.strip_prefix(['W', 'w']).unwrap_or(week);
        let id = Self {
            year: year.parse().ok()?,
            week: week.parse().ok()?,
        };
        id.monday().map(|_| id)
    }

    /// The Monday of the week, `None` if the week does not exist.
    pub fn monday(self) -> Option<Date> {
        ISOWeekDate::new(self.year, self.week, Weekday::Monday)
            .ok()
            .map(ISOWeekDate::date)
    }

    /// The path of its page.
    pub fn path(self) -> String {
        format!("/kunden/essen/{}/{}/", self.year, self.week)
    }

    /// The week of a link like `/kunden/essen/2026/50/`.
    fn from_path(path: &str) -> Option<Self> {
        let rest = path.strip_prefix("/kunden/essen/")?.trim_end_matches('/');
        let (year, week) = rest.split_once('/')?;
        let id = Self {
            year: year.parse().ok()?,
            week: week.parse().ok()?,
        };
        id.monday().map(|_| id)
    }
}

impl std::fmt::Display for WeekId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}-W{:02}", self.year, self.week)
    }
}

/// Parses the page of a week. `requested` is the week asked for, `None` for
/// the default page, which shows the first week. `now` decides whether a
/// deadline has passed.
pub fn parse(document: &Html, requested: Option<WeekId>, now: DateTime) -> Result<Week, String> {
    let view = document
        .select(&selector("div.big_view"))
        .next()
        .ok_or("no menu")?;
    let (weeks, active) = tabs(view);
    let id = requested.or(active).ok_or("no week is selected")?;
    let monday = id.monday().ok_or("no such week")?;
    let mut children = Vec::new();
    for panel in view.select(&selector("div.panel-mealplan")) {
        children.push(child(panel, now)?);
    }
    let note = if children.is_empty() {
        let note = view
            .children()
            .filter_map(ElementRef::wrap)
            .filter(|e| e.value().name() == "div" && e.value().attr("class").is_none())
            .map(text)
            .find(|text| !text.is_empty())
            .ok_or("neither a menu nor a note")?;
        Some(note)
    } else {
        None
    };
    Ok(Week {
        id: id.to_string(),
        monday,
        note,
        children,
        weeks,
    })
}

/// The weeks the tabs offer, and the selected one.
fn tabs(view: ElementRef<'_>) -> (Vec<WeekRef>, Option<WeekId>) {
    let mut weeks = Vec::new();
    let mut active = None;
    for item in view.select(&selector("ul.nav-pills > li")) {
        let Some(link) = item.select(&selector("a[class^=tabnav-menu-tab]")).next() else {
            continue;
        };
        let Some(id) = link.value().attr("href").and_then(WeekId::from_path) else {
            continue;
        };
        if has_class(item, "active") {
            active = Some(id);
        }
        weeks.push(WeekRef {
            id: id.to_string(),
            label: text(link),
        });
    }
    (weeks, active)
}

/// What a column of a menu line holds.
#[derive(Debug, Default)]
struct Cell {
    description: String,
    closed: Option<String>,
    allergens: Vec<String>,
    quantity: u32,
    form: Option<Form>,
}

#[derive(Debug)]
struct Form {
    child_id: Option<u64>,
    quantity: u32,
    can_reorder: bool,
    order_blocked: bool,
    cancel_blocked: bool,
    order_until: Option<DateTime>,
    cancel_until: Option<DateTime>,
    note: Option<String>,
    order_key: Option<String>,
}

fn child(panel: ElementRef<'_>, now: DateTime) -> Result<ChildWeek, String> {
    let name = panel
        .select(&selector("span.childname"))
        .next()
        .map(text)
        .filter(|name| !name.is_empty())
        .ok_or("a menu without a child")?;
    let (facility, group) = panel
        .select(&selector("div.panel-heading > span:not(.childname)"))
        .next()
        .map_or((None, None), |span| facility_group(&text(span)));
    let table = panel
        .select(&selector("table.food-order"))
        .next()
        .ok_or("a child without a menu")?;
    let dates = table
        .select(&selector("thead th"))
        .skip(1)
        .map(|th| trailing_date(&text(th)).ok_or_else(|| format!("no date in {:?}", text(th))))
        .collect::<Result<Vec<Date>, String>>()?;
    let lines = lines(table, dates.len());
    let child_id = lines
        .iter()
        .flat_map(|(_, cells)| cells)
        .find_map(|cell| cell.form.as_ref().and_then(|form| form.child_id));
    let days = dates
        .iter()
        .enumerate()
        .map(|(index, &date)| day(date, index, &lines, now))
        .collect();
    Ok(ChildWeek {
        child_id,
        child: name,
        facility,
        group,
        days,
    })
}

/// The menu lines with a cell for each day.
fn lines(table: ElementRef<'_>, days: usize) -> Vec<(String, Vec<Cell>)> {
    let mut lines: Vec<(String, Vec<Cell>)> = Vec::new();
    let cell = selector("td");
    for row in table.select(&selector("tbody > tr")) {
        let mut column = 0;
        for td in row.select(&cell) {
            if has_class(td, "menu-meal") {
                lines.push((text(td), (0..days).map(|_| Cell::default()).collect()));
                continue;
            }
            let Some(target) = lines
                .last_mut()
                .and_then(|(_, cells)| cells.get_mut(column))
            else {
                continue;
            };
            column += 1;
            fill(target, td);
        }
    }
    lines
}

fn has_class(element: ElementRef<'_>, name: &str) -> bool {
    element
        .value()
        .has_class(name, scraper::CaseSensitivity::AsciiCaseInsensitive)
}

/// Takes what the table cell `td` says about a line on a day.
fn fill(target: &mut Cell, td: ElementRef<'_>) {
    if has_class(td, "menu-cell") {
        let content = description(&collapse(td.text()));
        if has_class(td, "day-closed") {
            target.closed = Some(content);
        } else {
            target.description = content;
        }
    } else if has_class(td, "menu-allergens") {
        target.allergens = text(td)
            .split(',')
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .map(str::to_owned)
            .collect();
    } else if has_class(td, "menu-price") {
        target.quantity = td
            .select(&selector("div.order-quantity"))
            .next()
            .and_then(|q| text(q).rsplit(' ').next()?.parse().ok())
            .unwrap_or(0);
    } else if has_class(td, "order-button-cell") {
        target.form = td.select(&selector("form")).next().map(form);
    }
}

fn form(form: ElementRef<'_>) -> Form {
    let child_id = form
        .value()
        .id()
        .and_then(|id| id.strip_prefix("mof-")?.split('-').next()?.parse().ok());
    let button = |method: &str| {
        form.select(&selector(&format!("button[data-method={method}]")))
            .next()
    };
    let blocked = |button: Option<ElementRef<'_>>| button.is_none_or(|b| has_class(b, "disabled"));
    let tooltip = |button: Option<ElementRef<'_>>| {
        button
            .and_then(|b| b.value().attr("data-original-title"))
            .map(|t| collapse(t.split_whitespace()))
    };
    let (plus, minus) = (button("plus"), button("minus"));
    let plus_tip = tooltip(plus);
    let order_until = plus_tip
        .as_deref()
        .and_then(|t| t.strip_prefix("Bestellbar bis:"))
        .and_then(datetime);
    let cancel_until = tooltip(minus)
        .as_deref()
        .and_then(|t| t.strip_prefix("Abbestellbar bis:"))
        .and_then(datetime);
    let input = |name: &str| {
        form.select(&selector(&format!("input[name={name}]")))
            .next()
            .and_then(|input| input.value().attr("value"))
            .map(str::trim)
    };
    let quantity = input("current-quantity")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    Form {
        order_key: input("order").and_then(some),
        child_id,
        quantity,
        can_reorder: form.value().attr("data-can-reorder") == Some("1"),
        order_blocked: blocked(plus),
        cancel_blocked: blocked(minus),
        order_until,
        cancel_until,
        note: plus_tip.filter(|_| order_until.is_none()),
    }
}

fn day(date: Date, index: usize, lines: &[(String, Vec<Cell>)], now: DateTime) -> Day {
    let cells: Vec<(&str, &Cell)> = lines
        .iter()
        .filter_map(|(line, cells)| Some((line.as_str(), cells.get(index)?)))
        .collect();
    let closed =
        (!cells.is_empty() && cells.iter().all(|(_, cell)| cell.closed.is_some())).then(|| {
            cells
                .iter()
                .find_map(|(_, cell)| some(cell.closed.as_deref()?))
                .unwrap_or_else(|| "closed".to_owned())
        });
    let meals = cells
        .into_iter()
        .filter(|(_, cell)| cell.closed.is_none())
        .filter(|(_, cell)| !cell.description.is_empty() || cell.form.is_some())
        .map(|(line, cell)| meal(line, cell, now))
        .collect();
    Day {
        date,
        closed,
        meals,
    }
}

fn meal(line: &str, cell: &Cell, now: DateTime) -> Meal {
    let Some(form) = &cell.form else {
        return Meal {
            line: line.to_owned(),
            description: cell.description.clone(),
            allergens: cell.allergens.clone(),
            orderable: false,
            ordered: cell.quantity,
            can_order: false,
            can_cancel: false,
            order_until: None,
            cancel_until: None,
            can_reorder: false,
            note: None,
            order_key: None,
        };
    };
    let ordered = form.quantity.max(cell.quantity);
    let can_order =
        ordered == 0 && !form.order_blocked && form.order_until.is_none_or(|until| now <= until);
    let can_cancel =
        ordered > 0 && !form.cancel_blocked && form.cancel_until.is_none_or(|until| now <= until);
    Meal {
        line: line.to_owned(),
        description: cell.description.clone(),
        allergens: cell.allergens.clone(),
        orderable: true,
        ordered,
        can_order,
        can_cancel,
        order_until: form.order_until,
        cancel_until: form.cancel_until,
        can_reorder: form.can_reorder,
        note: form.note.clone().filter(|_| ordered == 0 && !can_order),
        order_key: form.order_key.clone(),
    }
}
