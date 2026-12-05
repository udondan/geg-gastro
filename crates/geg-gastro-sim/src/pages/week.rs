//! The page of a week, with the menu and the order buttons of each child.

use std::fmt::Write as _;

use jiff::ToSpan;
use jiff::civil::{Date, DateTime, ISOWeekDate, Weekday};

use super::{Orders, amount, escape};
use crate::data::{
    CHILDREN, Child, HOLIDAY_NOTE, HOLIDAY_WEEK, Line, MENU_WEEKS, NO_MENU_NOTE, cancel_until,
    menu_id, order_until,
};

const WEEKDAYS: [&str; 5] = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag"];

fn monday((year, week): (i16, i8)) -> Option<Date> {
    ISOWeekDate::new(year, week, Weekday::Monday)
        .ok()
        .map(ISOWeekDate::date)
}

/// The page of a week: `None` is the first week with a menu.
pub fn week(requested: Option<(i16, i8)>, now: DateTime, orders: &Orders) -> Option<String> {
    let id = requested.unwrap_or(MENU_WEEKS[0]);
    let first = monday(id)?;
    let mut page = String::from("<div class=\"big_view\">\n<ul class=\"nav nav-pills\">\n");
    for (index, tab) in MENU_WEEKS.iter().chain([&HOLIDAY_WEEK]).enumerate() {
        let start = monday(*tab)?;
        let active = if *tab == id { " class=\"active\"" } else { "" };
        let _ = writeln!(
            page,
            "<li{active}><a class=\"tabnav-menu-tab-{index}\" href=\"/kunden/essen/{}/{}/\">KW {}<br>{} - {}</a></li>",
            tab.0,
            tab.1,
            tab.1,
            start.strftime("%d.%m."),
            start.saturating_add(4.days()).strftime("%d.%m.")
        );
    }
    page.push_str("</ul>\n");
    if MENU_WEEKS.contains(&id) {
        for child in &CHILDREN {
            panel(&mut page, child, first, now, orders);
        }
    } else {
        let note = if id == HOLIDAY_WEEK {
            HOLIDAY_NOTE
        } else {
            NO_MENU_NOTE
        };
        let _ = writeln!(page, "<div>{note}</div>");
    }
    // The view for small screens, which a client ignores.
    page.push_str(
        "</div>\n<div class=\"small_view\"><div class=\"panel-mealplan\"><span class=\"childname\">-</span></div></div>\n",
    );
    Some(page)
}

fn panel(page: &mut String, child: &Child, monday: Date, now: DateTime, orders: &Orders) {
    let days: Vec<Date> = (0..5).map(|n| monday.saturating_add(n.days())).collect();
    let _ = write!(
        page,
        "<div class=\"panel panel-default panel-mealplan\">\n<div class=\"panel-heading\"><span class=\"childname\">{}</span> <span>({}, {})</span></div>\n<table class=\"table food-order\">\n<thead><tr><th class=\"menu-meal head\"></th>",
        escape(&child.name()),
        escape(child.facility),
        escape(child.group)
    );
    for (name, day) in WEEKDAYS.iter().zip(&days) {
        let _ = write!(page, "<th>{name}, {}</th>", day.strftime("%d.%m.%y"));
    }
    page.push_str("</tr></thead>\n<tbody>\n");
    for line in child.lines {
        let _ = write!(
            page,
            "<tr><td rowspan=\"4\" class=\"head menu-meal\">{}</td>",
            escape(line.name)
        );
        for (index, day) in days.iter().enumerate() {
            match child.closed(*day) {
                Some(reason) => {
                    let _ = write!(
                        page,
                        "<td class=\"menu-cell day-closed\">{}</td>",
                        escape(reason)
                    );
                }
                None => {
                    let _ = write!(
                        page,
                        "<td class=\"menu-cell day-usual\">{}</td>",
                        escape(line.dishes[index])
                    );
                }
            }
        }
        page.push_str("</tr>\n<tr>");
        for day in &days {
            let (class, allergens) = match child.closed(*day) {
                Some(_) => ("day-closed", ""),
                None => ("day-usual", line.allergens),
            };
            let _ = write!(
                page,
                "<td class=\"menu-allergens {class} pdf-allergens\">{allergens}</td>"
            );
        }
        page.push_str("</tr>\n<tr>");
        for &day in &days {
            price(page, &Slot { child, line, day }, orders);
        }
        page.push_str("</tr>\n<tr>");
        for &day in &days {
            buttons(page, &Slot { child, line, day }, now, orders);
        }
        page.push_str("</tr>\n");
    }
    page.push_str("</tbody></table>\n</div>\n");
}

/// A menu line of a child on a day.
struct Slot<'a> {
    child: &'a Child,
    line: &'a Line,
    day: Date,
}

fn price(page: &mut String, slot: &Slot<'_>, orders: &Orders) {
    let Slot { child, line, day } = *slot;
    if child.closed(day).is_some() || !line.orderable {
        page.push_str("<td class=\"menu-price  day-closed\"></td>");
        return;
    }
    let quantity = u32::from(orders.get(&(child.id, day)) == Some(&line.code));
    let _ = write!(
        page,
        "<td class=\"menu-price  day-usual\">{} &euro;",
        amount(child.price_cents)
    );
    if quantity > 0 {
        let _ = write!(
            page,
            "<div class=\"order-quantity\">Bestellt: {quantity}</div>"
        );
    }
    page.push_str("</td>");
}

fn buttons(page: &mut String, slot: &Slot<'_>, now: DateTime, orders: &Orders) {
    let Slot { child, line, day } = *slot;
    if child.closed(day).is_some() || !line.orderable {
        page.push_str("<td class=\"order-button-cell day-closed\"></td>");
        return;
    }
    let menu = menu_id(day, line);
    let ordered = orders.get(&(child.id, day));
    let quantity = u32::from(ordered == Some(&line.code));
    let order_until = order_until(day);
    let expired = now > order_until;
    let (plus_disabled, plus_tip) = if ordered.is_some() {
        (
            " disabled",
            "Pro Tag ist nur ein Menü bestellbar.".to_owned(),
        )
    } else if expired {
        (" disabled", "Die Bestellfrist ist abgelaufen.".to_owned())
    } else {
        (
            "",
            format!("Bestellbar bis: {}", order_until.strftime("%d.%m.%y %H:%M")),
        )
    };
    let minus_disabled = if quantity == 0 { " disabled" } else { "" };
    let _ = write!(
        page,
        "<td class=\"order-button-cell day-usual\" id=\"mo-{id}-{menu}\">\
<form id=\"mof-{id}-{menu}\" class=\"order-form\" data-order-status=\"{quantity}\" data-can-reorder=\"{reorder}\" data-order-timelimit-expired=\"{expired}\">\
<input type=\"hidden\" name=\"order\" value=\"{id}-{menu}-{flag}\">\
<input type=\"hidden\" name=\"current-quantity\" value=\"{quantity}\">\
<button type=\"button\" class=\"btn btn-minus{minus_disabled}\" data-method=\"minus\" data-toggle=\"tooltip\" data-original-title=\"Abbestellbar bis: {cancel}\">&minus;</button>\
<button type=\"button\" class=\"btn btn-plus{plus_disabled}\" data-method=\"plus\" data-toggle=\"tooltip\" data-original-title=\"{tip}\">+</button>\
</form></td>",
        id = child.id,
        flag = 1 - quantity,
        reorder = u8::from(!expired),
        expired = u8::from(expired),
        cancel = cancel_until(day).strftime("%d.%m.%y %H:%M"),
        tip = escape(&plus_tip),
    );
}
