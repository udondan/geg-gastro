//! What the CLI and the MCP server do: read the pages of the portal and
//! answer with the model.

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use scraper::Html;

use crate::client::Client;
use crate::credentials::Keychain;
use crate::model::{
    Account, Amount, ChildOrders, Day, Invoice, Invoices, Ledger, LedgerEntry, Meal, OrderChange,
    Orders, Subscriptions, Week,
};
use crate::parse::{self, week::WeekId};
use crate::{Config, Error};

/// The time zone of the portal.
pub const TIME_ZONE: &str = "Europe/Berlin";
/// The longest period of `orders` and `ledger`.
pub const MAX_DAYS: i32 = 366;
/// The most pages of bookings `ledger` reads.
const MAX_LEDGER_PAGES: u32 = 50;

const CHILDREN: &str = "/kunden/kinder/";
const MENU: &str = "/kunden/essen/";
const ORDERS: &str = "/kunden/bestelluebersicht/";
const LEDGER: &str = "/kunden/guthaben/";
const INVOICES: &str = "/kunden/rechnungen/";
const SUBSCRIPTION: &str = "/kunden/abo/";

/// The menu of a week, or of the week of a day.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MenuQuery {
    /// The ISO week, like `2026-W50`. Without it and without `date`, the
    /// first week the portal offers.
    pub week: Option<WeekId>,
    /// Only this day.
    pub date: Option<Date>,
    /// Only this child: a part of the name or the number.
    pub child: Option<String>,
}

/// A period, each end optional.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Period {
    pub from: Option<Date>,
    pub to: Option<Date>,
}

/// The portal for one account.
#[derive(Debug)]
pub struct GegGastro {
    client: Client,
    /// Held from reading the menu to the answer of an order or a
    /// cancellation, so that the change of the balance is that of one meal.
    changing: tokio::sync::Mutex<()>,
    now: Option<Timestamp>,
}

impl GegGastro {
    pub fn new(config: Config, keychain: Keychain) -> Result<Self, Error> {
        let now = config.now;
        Ok(Self {
            client: Client::new(config, keychain)?,
            changing: tokio::sync::Mutex::new(()),
            now,
        })
    }

    /// Starts with the session stored in `file`, if it is of the same
    /// account, and stores the session there, so that the next process need
    /// not log in. `None` keeps the session in memory. See [`crate::session`].
    #[must_use]
    pub fn with_session_file(mut self, file: Option<std::path::PathBuf>) -> Self {
        self.client = self.client.with_session_file(file);
        self
    }

    /// The local time of the portal.
    pub fn now(&self) -> DateTime {
        time_zone().to_datetime(self.now.unwrap_or_else(Timestamp::now))
    }

    pub fn today(&self) -> Date {
        self.now().date()
    }

    /// Logs in, to check the login.
    pub async fn login(&self) -> Result<(), Error> {
        self.client.login().await
    }

    /// The balance and the children.
    pub async fn account(&self) -> Result<Account, Error> {
        let page = self.client.page(CHILDREN).await?;
        let document = Html::parse_document(&page);
        Ok(Account {
            balance: balance(&document, CHILDREN)?,
            children: parse::children::parse(&document)
                .map_err(|reason| Error::unexpected(CHILDREN, reason))?,
        })
    }

    pub async fn menu(&self, query: &MenuQuery) -> Result<Week, Error> {
        let week = query.week.or(query.date.map(WeekId::of));
        let path = week.map_or_else(|| MENU.to_owned(), WeekId::path);
        let page = self.client.page(&path).await?;
        let mut menu = parse::week::parse(&Html::parse_document(&page), week, self.now())
            .map_err(|reason| Error::unexpected(&path, reason))?;
        // A week without a menu has no children, only its note: keep that.
        if let Some(query) = query.child.as_ref().filter(|_| !menu.children.is_empty()) {
            let names: Vec<(Option<u64>, &str)> = menu
                .children
                .iter()
                .map(|child| (child.child_id, child.child.as_str()))
                .collect();
            let index = choose_child(query, &names)?;
            let child = menu.children.swap_remove(index);
            menu.children = vec![child];
        }
        if let Some(date) = query.date {
            for child in &mut menu.children {
                child.days.retain(|day| day.date == date);
            }
        }
        Ok(menu)
    }

    /// The ordered meals, from today for 30 days unless given.
    pub async fn orders(&self, period: &Period, child: Option<&str>) -> Result<Orders, Error> {
        let from = period.from.unwrap_or_else(|| self.today());
        let to = period.to.unwrap_or_else(|| from.saturating_add(30.days()));
        check_period(from, to)?;
        let path = format!(
            "{ORDERS}?date_from={}&date_to={}",
            from.strftime("%d.%m.%Y"),
            to.strftime("%d.%m.%Y")
        );
        let page = self.client.page(&path).await?;
        let mut children = parse::orders::parse(&Html::parse_document(&page))
            .map_err(|reason| Error::unexpected(ORDERS, reason))?;
        for child in &mut children {
            child
                .orders
                .retain(|order| from <= order.date && order.date <= to);
        }
        if let Some(query) = child {
            children = vec![pick(children, query)?];
        }
        Ok(Orders { from, to, children })
    }

    /// The bookings, of the last 30 days unless given, newest first.
    pub async fn ledger(&self, period: &Period) -> Result<Ledger, Error> {
        self.ledger_within(period, MAX_LEDGER_PAGES).await
    }

    /// The bookings, reading at most `max_pages` pages. Fails rather than
    /// returning part of the period.
    async fn ledger_within(&self, period: &Period, max_pages: u32) -> Result<Ledger, Error> {
        let to = period.to.unwrap_or_else(|| self.today());
        let from = period.from.unwrap_or_else(|| to.saturating_sub(30.days()));
        check_period(from, to)?;
        let (balance_now, mut page) = self.ledger_page(1).await?;
        let mut entries: Vec<LedgerEntry> = Vec::new();
        let mut page_number = 1;
        loop {
            let older = page.entries.iter().any(|entry| entry.time.date() < from);
            entries.extend(page.entries);
            let Some(next) = page.next.filter(|&next| !older && next > page_number) else {
                break;
            };
            if page_number >= max_pages {
                return Err(Error::InvalidInput(format!(
                    "the bookings from {from} are older than the newest {max_pages} pages; choose a later start"
                )));
            }
            page_number = next;
            page = self.ledger_page(page_number).await?.1;
        }
        entries.retain(|entry| from <= entry.time.date() && entry.time.date() <= to);
        Ok(Ledger {
            balance: balance_now,
            from,
            to,
            entries,
        })
    }

    async fn ledger_page(&self, number: u32) -> Result<(Amount, parse::ledger::Page), Error> {
        let page = self.client.page(&format!("{LEDGER}?page={number}")).await?;
        let document = Html::parse_document(&page);
        Ok((
            balance(&document, LEDGER)?,
            parse::ledger::parse(&document).map_err(|reason| Error::unexpected(LEDGER, reason))?,
        ))
    }

    pub async fn invoices(&self) -> Result<Invoices, Error> {
        let page = self.client.page(INVOICES).await?;
        let invoices: Vec<Invoice> = parse::invoices::parse(&Html::parse_document(&page))
            .map_err(|reason| Error::unexpected(INVOICES, reason))?;
        Ok(Invoices { invoices })
    }

    /// The PDF document of an invoice, by its name.
    pub async fn invoice_pdf(&self, name: &str) -> Result<Vec<u8>, Error> {
        if !parse::invoices::is_name(name) {
            return Err(Error::InvalidInput(format!(
                "{name:?} is not the name of an invoice, like Rechnung_2026_10_1234.pdf"
            )));
        }
        let path = format!("{INVOICES}{name}");
        let response = self.client.get(&path).await?;
        if !response.body.starts_with(b"%PDF") {
            return Err(Error::unexpected(&path, "not a PDF document"));
        }
        Ok(response.body)
    }

    /// The standing orders.
    pub async fn subscription(&self) -> Result<Subscriptions, Error> {
        let page = self.client.page(SUBSCRIPTION).await?;
        let children = parse::subscription::parse(&Html::parse_document(&page))
            .map_err(|reason| Error::unexpected(SUBSCRIPTION, reason))?;
        Ok(Subscriptions { children })
    }

    /// Orders the meal of a menu line for a child on a day, which costs
    /// money. Reads the menu first and sends nothing unless the portal
    /// offers the order: one meal a day, before the deadline.
    pub async fn order(&self, child: &str, date: Date, line: &str) -> Result<OrderChange, Error> {
        let _changing = self.changing.lock().await;
        let target = self.target(child, date).await?;
        if let Some(ordered) = target.day.meals.iter().find(|meal| meal.ordered > 0) {
            return Err(Error::DayAlreadyOrdered {
                date,
                line: ordered.line.clone(),
            });
        }
        let meal = choose_line(line, &target.day)?;
        if !meal.can_order {
            let passed = meal.order_until.is_some_and(|until| self.now() > until);
            return Err(if passed {
                Error::DeadlinePassed {
                    action: "order",
                    date,
                    until: meal.order_until,
                }
            } else {
                Error::Refused(meal.note.clone().unwrap_or_else(|| "no order now".into()))
            });
        }
        self.change(&target, meal, 1).await
    }

    /// Cancels the meal of a child on a day. A meal that cannot be ordered
    /// again once cancelled is only cancelled with `allow_final`.
    pub async fn cancel(
        &self,
        child: &str,
        date: Date,
        allow_final: bool,
    ) -> Result<OrderChange, Error> {
        let _changing = self.changing.lock().await;
        let target = self.target(child, date).await?;
        let meal = target
            .day
            .meals
            .iter()
            .find(|meal| meal.orderable && meal.ordered > 0)
            .ok_or(Error::NotOrdered { date })?;
        if !meal.can_cancel {
            return Err(Error::DeadlinePassed {
                action: "cancel",
                date,
                until: meal.cancel_until,
            });
        }
        let now = self.now();
        let last = !meal.can_reorder || meal.order_until.is_some_and(|until| now > until);
        if last && !allow_final {
            return Err(Error::FinalCancel {
                date,
                line: meal.line.clone(),
            });
        }
        self.change(&target, meal, 0).await
    }

    /// The menu of a child on a day, read fresh, and the balance.
    async fn target(&self, child: &str, date: Date) -> Result<Target, Error> {
        let week = WeekId::of(date);
        let path = week.path();
        let page = match self.client.page(&path).await {
            Err(Error::NotFound(_)) => {
                return Err(Error::NoMenu {
                    date,
                    reason: format!("the portal offers no menu for {week}"),
                });
            }
            page => page?,
        };
        let document = Html::parse_document(&page);
        let balance = balance(&document, &path)?;
        let mut menu = parse::week::parse(&document, Some(week), self.now())
            .map_err(|reason| Error::unexpected(&path, reason))?;
        if let Some(note) = menu.note.filter(|_| menu.children.is_empty()) {
            return Err(Error::NoMenu { date, reason: note });
        }
        let names: Vec<(Option<u64>, &str)> = menu
            .children
            .iter()
            .map(|child| (child.child_id, child.child.as_str()))
            .collect();
        let index = choose_child(child, &names)?;
        let child = menu.children.swap_remove(index);
        let day = child.days.into_iter().find(|day| day.date == date);
        let day = day.ok_or_else(|| Error::NoMenu {
            date,
            reason: "the menu has no such day".into(),
        })?;
        if let Some(reason) = day.closed.clone() {
            return Err(Error::NoMenu { date, reason });
        }
        Ok(Target {
            path,
            child_id: child.child_id,
            child: child.child,
            day,
            balance,
        })
    }

    /// Sets the quantity of a meal: 1 orders it, 0 cancels it.
    async fn change(
        &self,
        target: &Target,
        meal: &Meal,
        quantity: u32,
    ) -> Result<OrderChange, Error> {
        let path = &target.path;
        let key = meal
            .order_key
            .as_deref()
            .filter(|key| !key.is_empty() && key.bytes().all(|b| b.is_ascii_digit() || b == b'-'));
        let key = key.ok_or_else(|| Error::unexpected(path, "a meal without an order key"))?;
        tracing::info!(date = %target.day.date, line = meal.line, quantity, "changing an order");
        let request = format!("{path}?order={key}&quantity={quantity}&switch-order=0");
        let response = self.client.script(&request).await?;
        let answer = parse::order::answer(&response.body, quantity);
        let answer = answer.map_err(|reason| Error::unexpected(path, reason))?;
        let balance = match answer {
            parse::order::Answer::Done(balance) => balance,
            parse::order::Answer::Refused(message) => return Err(Error::Refused(message)),
        };
        Ok(OrderChange {
            child_id: target.child_id,
            child: target.child.clone(),
            date: target.day.date,
            line: meal.line.clone(),
            description: meal.description.clone(),
            ordered: quantity,
            change: Amount {
                cents: balance.cents - target.balance.cents,
            },
            balance,
        })
    }
}

/// A child on a day, from a fresh menu.
struct Target {
    /// The page of the week, which takes the orders too.
    path: String,
    child_id: Option<u64>,
    child: String,
    day: Day,
    balance: Amount,
}

/// The orderable meal of a day whose line a query names: the whole name or
/// a part of it, in any case.
fn choose_line<'a>(query: &str, day: &'a Day) -> Result<&'a Meal, Error> {
    let meals: Vec<&Meal> = day.meals.iter().filter(|meal| meal.orderable).collect();
    let wanted = normalize(query);
    let exact = meals.iter().find(|meal| normalize(&meal.line) == wanted);
    let matching: Vec<&Meal> = meals
        .iter()
        .copied()
        .filter(|meal| !wanted.is_empty() && normalize(&meal.line).contains(&wanted))
        .collect();
    match (exact, &matching[..]) {
        (Some(meal), _) | (None, [meal]) => Ok(meal),
        _ => Err(Error::UnknownMenu {
            date: day.date,
            query: query.to_owned(),
            candidates: meals.iter().map(|meal| meal.line.clone()).collect(),
        }),
    }
}

fn time_zone() -> TimeZone {
    TimeZone::get(TIME_ZONE).expect("the bundled time zone database has Europe/Berlin")
}

fn balance(document: &Html, page: &str) -> Result<Amount, Error> {
    parse::balance(document).ok_or_else(|| Error::unexpected(page, "no balance"))
}

fn check_period(from: Date, to: Date) -> Result<(), Error> {
    if from > to {
        return Err(Error::InvalidInput(format!(
            "the period starts on {from}, after its end on {to}"
        )));
    }
    if (to - from).get_days() > MAX_DAYS {
        return Err(Error::InvalidInput(format!(
            "the period is longer than {MAX_DAYS} days"
        )));
    }
    Ok(())
}

/// The orders of the child a query names.
fn pick(mut children: Vec<ChildOrders>, query: &str) -> Result<ChildOrders, Error> {
    let names: Vec<(Option<u64>, &str)> = children
        .iter()
        .map(|child| (child.child_id, child.child.as_str()))
        .collect();
    let index = choose_child(query, &names)?;
    Ok(children.swap_remove(index))
}

/// The index of the child a query names: its number, its full name, or a
/// part of its name. The name may be given as "first last" too.
pub fn choose_child(query: &str, children: &[(Option<u64>, &str)]) -> Result<usize, Error> {
    let query = query.trim();
    let candidates = || {
        children
            .iter()
            .map(|(_, name)| (*name).to_owned())
            .collect()
    };
    if let Ok(id) = query.parse::<u64>() {
        return children
            .iter()
            .position(|(child, _)| *child == Some(id))
            .ok_or_else(|| Error::UnknownChild {
                query: query.to_owned(),
                candidates: candidates(),
            });
    }
    let wanted = normalize(query);
    let forms = |name: &str| {
        let name = normalize(name);
        let swapped = name
            .split_once(", ")
            .map(|(last, first)| format!("{first} {last}"));
        (name, swapped)
    };
    if let Some(index) = children.iter().position(|(_, name)| {
        let (name, swapped) = forms(name);
        name == wanted || swapped.as_deref() == Some(wanted.as_str())
    }) {
        return Ok(index);
    }
    let matching: Vec<usize> = children
        .iter()
        .enumerate()
        .filter(|(_, (_, name))| {
            let (name, swapped) = forms(name);
            !wanted.is_empty()
                && (name.contains(&wanted) || swapped.is_some_and(|s| s.contains(&wanted)))
        })
        .map(|(index, _)| index)
        .collect();
    match matching[..] {
        [index] => Ok(index),
        [] => Err(Error::UnknownChild {
            query: query.to_owned(),
            candidates: candidates(),
        }),
        _ => Err(Error::AmbiguousChild {
            query: query.to_owned(),
            candidates: matching
                .iter()
                .map(|&index| children[index].1.to_owned())
                .collect(),
        }),
    }
}

fn normalize(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHILDREN: [(Option<u64>, &str); 3] = [
        (Some(11111), "Muster, Max"),
        (Some(22222), "Muster, Mia"),
        (None, "Beispiel, Maxi"),
    ];

    #[test]
    fn chooses_children() {
        assert_eq!(choose_child("22222", &CHILDREN).unwrap(), 1);
        assert_eq!(choose_child("muster, max", &CHILDREN).unwrap(), 0);
        assert_eq!(choose_child("Max  Muster", &CHILDREN).unwrap(), 0);
        assert_eq!(choose_child("mia", &CHILDREN).unwrap(), 1);
        assert_eq!(choose_child("Maxi Beisp", &CHILDREN).unwrap(), 2);
        let ambiguous = choose_child("Muster", &CHILDREN).unwrap_err();
        assert!(matches!(
            &ambiguous,
            Error::AmbiguousChild { candidates, .. } if candidates == &["Muster, Max", "Muster, Mia"]
        ));
        for query in ["33333", "Erika", " "] {
            let unknown = choose_child(query, &CHILDREN).unwrap_err();
            assert!(matches!(
                &unknown,
                Error::UnknownChild { candidates, .. } if candidates.len() == 3
            ));
        }
    }

    #[test]
    fn checks_periods() {
        let day = jiff::civil::date(2026, 11, 30);
        assert!(check_period(day, day).is_ok());
        assert!(check_period(day, day.checked_add(366.days()).unwrap()).is_ok());
        assert!(matches!(
            check_period(day, day.yesterday().unwrap()),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            check_period(day, day.checked_add(367.days()).unwrap()),
            Err(Error::InvalidInput(_))
        ));
    }

    #[tokio::test]
    async fn limits_the_pages_of_the_ledger() {
        let sim = geg_gastro_sim::Sim::start().await.unwrap();
        let config = Config {
            username: Some(geg_gastro_sim::USERNAME.to_owned()),
            password: Some(geg_gastro_sim::PASSWORD.to_owned()),
            base_url: sim.url().to_owned(),
            timeout: std::time::Duration::from_secs(5),
            now: Some("2026-11-30T06:00:00Z".parse().unwrap()),
        };
        let portal = GegGastro::new(config, crate::no_keychain()).unwrap();
        let period = Period {
            from: Some(jiff::civil::date(2026, 1, 1)),
            to: Some(jiff::civil::date(2026, 11, 20)),
        };
        let error = portal.ledger_within(&period, 2).await.unwrap_err();
        assert!(matches!(error, Error::InvalidInput(_)));
    }
}
