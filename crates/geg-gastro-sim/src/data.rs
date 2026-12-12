//! The synthetic account: two children, their menus, orders, bookings and
//! invoices.

use jiff::ToSpan;
use jiff::civil::{Date, DateTime, Time, date};

/// A menu line of a facility.
#[derive(Debug)]
pub struct Line {
    pub name: &'static str,
    /// A number of its own, part of the numbers of its menus.
    pub code: i64,
    /// Whether it can be ordered, or comes with the meal.
    pub orderable: bool,
    /// The dish of each weekday, courses separated by `***`.
    pub dishes: [&'static str; 5],
    pub allergens: &'static str,
}

pub const VEGGIE: Line = Line {
    name: "Veggie",
    code: 1,
    orderable: true,
    dishes: [
        "Gemüsesuppe *** Spaghetti mit Tomatensoße *** Apfel",
        "Linsencurry mit Reis *** Joghurt",
        "Kartoffelpuffer mit Apfelmus",
        "Gemüselasagne *** Obstsalat",
        "Milchreis mit Zimt und Kirschen",
    ],
    allergens: "A, C, G",
};

pub const CERTIFIED: Line = Line {
    name: "Zertifiziert",
    code: 2,
    orderable: true,
    dishes: [
        "Hähnchenbrust mit Reis und Möhren",
        "Seelachs mit Kartoffeln und Dillsoße",
        "Rindergulasch mit Nudeln",
        "Putengeschnetzeltes mit Spätzle",
        "Fischstäbchen mit Kartoffelpüree",
    ],
    allergens: "A, D, G, I",
};

pub const SALAD: Line = Line {
    name: "Salatteller",
    code: 3,
    orderable: true,
    dishes: [
        "Bunter Salat mit Ei und Brot",
        "Nudelsalat mit Brot",
        "Griechischer Salat mit Fladenbrot",
        "Kartoffelsalat mit Brot",
        "Couscoussalat mit Brot",
    ],
    allergens: "A, C",
};

pub const SIDE_SALAD: Line = Line {
    name: "Beilagensalat",
    code: 4,
    orderable: false,
    dishes: [
        "Gurkensalat",
        "Möhrensalat",
        "Blattsalat",
        "Tomatensalat",
        "Krautsalat",
    ],
    allergens: "",
};

pub const DESSERT: Line = Line {
    name: "Dessert",
    code: 5,
    orderable: false,
    dishes: [
        "Vanillepudding",
        "Obst",
        "Schokoladenpudding",
        "Quarkspeise",
        "Obst",
    ],
    allergens: "G",
};

/// A child of the account.
#[derive(Debug)]
pub struct Child {
    pub id: u64,
    pub first: &'static str,
    pub last: &'static str,
    pub facility: &'static str,
    pub group: &'static str,
    pub active_since: Date,
    pub birthday: Date,
    pub allergies: Option<&'static str>,
    pub price_cents: i64,
    pub lines: &'static [Line],
    /// Days the facility is closed, and why.
    pub closed: &'static [(Date, &'static str)],
    /// The standing order: the code of a line and its weekdays, 1 for
    /// Monday.
    pub subscription: &'static [(i64, &'static [i8])],
    pub subscription_since: Date,
}

impl Child {
    /// `Muster, Max`
    pub fn name(&self) -> String {
        format!("{}, {}", self.last, self.first)
    }

    /// `Max Muster`
    pub fn full_name(&self) -> String {
        format!("{} {}", self.first, self.last)
    }

    pub fn closed(&self, day: Date) -> Option<&'static str> {
        self.closed
            .iter()
            .find(|(closed, _)| *closed == day)
            .map(|(_, reason)| *reason)
    }

    pub fn line(&self, code: i64) -> Option<&'static Line> {
        self.lines.iter().find(|line| line.code == code)
    }
}

const HOLIDAYS: &str = "Weihnachtsferien";

pub const CHILDREN: [Child; 2] = [
    Child {
        id: 11111,
        first: "Max",
        last: "Muster",
        facility: "Grundschule Am Park",
        group: "Igel",
        active_since: date(2024, 8, 1),
        birthday: date(2018, 3, 14),
        allergies: None,
        price_cents: 350,
        lines: &[VEGGIE, CERTIFIED, SIDE_SALAD],
        closed: &[
            (date(2026, 12, 23), HOLIDAYS),
            (date(2026, 12, 24), HOLIDAYS),
            (date(2026, 12, 25), HOLIDAYS),
        ],
        subscription: &[(1, &[1, 3]), (2, &[])],
        subscription_since: date(2026, 9, 1),
    },
    Child {
        id: 22222,
        first: "Mia",
        last: "Muster",
        facility: "Gesamtschule Nord",
        group: "6b",
        active_since: date(2023, 8, 1),
        birthday: date(2014, 9, 2),
        allergies: Some("Erdnüsse"),
        price_cents: 420,
        lines: &[VEGGIE, CERTIFIED, SALAD, DESSERT],
        closed: &[
            (date(2026, 12, 22), HOLIDAYS),
            (date(2026, 12, 23), HOLIDAYS),
            (date(2026, 12, 24), HOLIDAYS),
            (date(2026, 12, 25), HOLIDAYS),
        ],
        subscription: &[(1, &[]), (2, &[]), (3, &[])],
        subscription_since: date(2026, 9, 1),
    },
];

/// The weeks with a menu.
pub const MENU_WEEKS: [(i16, i8); 4] = [(2026, 49), (2026, 50), (2026, 51), (2026, 52)];
/// The week the portal offers without a menu.
pub const HOLIDAY_WEEK: (i16, i8) = (2026, 53);
pub const HOLIDAY_NOTE: &str = "In dieser Woche ist keine Bestellung möglich.";
pub const NO_MENU_NOTE: &str = "Für diese Woche liegt noch kein Speiseplan vor.";

/// The first day of the menus, which numbers them.
const FIRST_DAY: Date = date(2026, 11, 30);

/// The number of a menu: of a line on a day.
pub fn menu_id(day: Date, line: &Line) -> i64 {
    40_000 + i64::from((day - FIRST_DAY).get_days()) * 10 + line.code
}

/// The day and the line code of a menu number.
pub fn menu_of(menu: i64) -> Option<(Date, i64)> {
    let offset = menu.checked_sub(40_000).filter(|&offset| offset >= 0)?;
    let day = FIRST_DAY.checked_add((offset / 10).days()).ok()?;
    Some((day, offset % 10))
}

/// Until when a meal can be ordered: noon the day before.
pub fn order_until(day: Date) -> DateTime {
    day.saturating_sub(1.day())
        .to_datetime(Time::constant(12, 0, 0, 0))
}

/// Until when a meal can be cancelled: 8 o'clock that day.
pub fn cancel_until(day: Date) -> DateTime {
    day.to_datetime(Time::constant(8, 0, 0, 0))
}

/// The orders the account starts with: child, day, line code.
pub const ORDERS: [(u64, Date, i64); 7] = [
    (11111, date(2026, 12, 1), 1),
    (11111, date(2026, 12, 3), 2),
    (11111, date(2026, 12, 7), 1),
    (22222, date(2026, 11, 30), 3),
    (22222, date(2026, 12, 2), 1),
    (22222, date(2026, 12, 4), 2),
    (22222, date(2026, 12, 9), 3),
];

pub const BALANCE_CENTS: i64 = 6300;

/// A booking of the account.
#[derive(Debug, Clone)]
pub struct Booking {
    pub time: DateTime,
    pub cents: i64,
    pub text: String,
}

/// 45 bookings, newest first: meals and every tenth a payment.
pub fn bookings() -> Vec<Booking> {
    let newest = date(2026, 11, 27);
    (0..45)
        .map(|index: i32| {
            let day = newest.saturating_sub(index.days());
            if index % 10 == 4 {
                return Booking {
                    time: day.to_datetime(Time::constant(12, 28, 14, 0)),
                    cents: 6000,
                    text: format!("Überweisung vom {}", day.strftime("%d.%m.%Y")),
                };
            }
            let child = &CHILDREN[usize::from(index % 2 == 1)];
            let line = &child.lines[0];
            Booking {
                time: day.to_datetime(Time::constant(8, 15, 0, 0)),
                cents: -child.price_cents,
                text: format!(
                    "{}, {}, {}",
                    line.name,
                    day.strftime("%d.%m.%Y"),
                    child.full_name()
                ),
            }
        })
        .collect()
}

/// An invoice: its file, date and amount.
pub const INVOICES: [(&str, Date, i64); 3] = [
    ("Rechnung_2026_08_0950.pdf", date(2026, 9, 4), 1260),
    ("Rechnung_2026_10_1001.pdf", date(2026, 11, 5), 8470),
    ("Rechnung_2026_09_0987.pdf", date(2026, 10, 5), 9240),
];

/// A small PDF document of an invoice.
pub fn invoice_pdf(name: &str) -> Vec<u8> {
    format!(
        "%PDF-1.4\n1 0 obj << /Type /Catalog /Title ({name}) >> endobj\ntrailer << /Root 1 0 R >>\n%%EOF\n"
    )
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_bookings() {
        let bookings = bookings();
        assert_eq!(bookings.len(), 45);
        assert_eq!(bookings.iter().filter(|b| b.cents > 0).count(), 5);
    }
}
