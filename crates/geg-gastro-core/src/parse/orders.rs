//! The overview of the orders, `/kunden/bestelluebersicht/`: a table of the
//! ordered meals for each child.

use scraper::Html;

use super::{collapse, description, selector, text, trailing_date};
use crate::model::{ChildOrders, Order};

pub fn parse(document: &Html) -> Result<Vec<ChildOrders>, String> {
    if document
        .select(&selector("input[name=date_from]"))
        .next()
        .is_none()
    {
        return Err("no period".into());
    }
    let cell = selector("td");
    let mut children = Vec::new();
    for panel in document.select(&selector("div.panel-mealplan")) {
        let child = panel
            .select(&selector("span.childname"))
            .next()
            .map(text)
            .filter(|name| !name.is_empty())
            .ok_or("orders without a child")?;
        // The link to the PDF of the overview names the child.
        let child_id = panel
            .select(&selector("a[href*=\"child_id=\"]"))
            .next()
            .and_then(|a| {
                let query = a.value().attr("href")?.split_once('?')?.1;
                query
                    .split('&')
                    .find_map(|pair| pair.strip_prefix("child_id="))?
                    .parse()
                    .ok()
            });
        let mut orders = Vec::new();
        for row in panel.select(&selector("table.food-order tbody > tr")) {
            let cells: Vec<_> = row.select(&cell).collect();
            let [day, line, menu, quantity] = cells[..] else {
                return Err(format!("{} cells instead of 4 in an order", cells.len()));
            };
            orders.push(Order {
                date: trailing_date(&text(day))
                    .ok_or_else(|| format!("no date in {:?}", text(day)))?,
                line: text(line),
                description: description(&collapse(menu.text())),
                quantity: text(quantity)
                    .parse()
                    .map_err(|_| format!("no quantity in {:?}", text(quantity)))?,
            });
        }
        orders.sort_by_key(|order| order.date);
        children.push(ChildOrders {
            child_id,
            child,
            orders,
        });
    }
    Ok(children)
}
