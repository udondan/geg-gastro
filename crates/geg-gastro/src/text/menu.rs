//! The menu of a week.

use std::io::Write;

use geg_gastro_core::model::{Meal, Week};

use super::{Result, Text, clean, day, place, time};

/// What can be done with a meal, like `ordered, cancel until …`.
fn state(meal: &Meal) -> String {
    let mut parts = Vec::new();
    if !meal.orderable {
        parts.push("comes with the meal".to_owned());
    }
    if meal.ordered > 0 {
        parts.push(match meal.ordered {
            1 => "ordered".to_owned(),
            n => format!("ordered {n}"),
        });
    }
    match (meal.can_order, meal.order_until) {
        (true, Some(until)) => parts.push(format!("order until {}", time(until))),
        (true, None) => parts.push("can be ordered".to_owned()),
        (false, _) => {}
    }
    if meal.can_cancel {
        let until = meal
            .cancel_until
            .map(|until| format!(" until {}", time(until)))
            .unwrap_or_default();
        parts.push(format!("cancel{until}"));
    }
    if let Some(note) = &meal.note {
        parts.push(clean(note));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" [{}]", parts.join(", "))
    }
}

pub(crate) fn menu(week: &Week, out: &mut impl Write) -> Result {
    let mut t = Text::default();
    t.line(format_args!("Week {}, from {}", week.id, day(week.monday)));
    if let Some(note) = &week.note {
        t.line(format_args!("{}", clean(note)));
    }
    for child in &week.children {
        t.line("");
        let place = place(child.facility.as_ref(), child.group.as_ref());
        t.line(format_args!("{}{place}", clean(&child.child)));
        for date in &child.days {
            t.line(format_args!("  {}", day(date.date)));
            if let Some(reason) = &date.closed {
                t.line(format_args!("    closed: {}", clean(reason)));
            }
            for meal in &date.meals {
                let marker = if meal.ordered > 0 { '*' } else { '-' };
                t.line(format_args!(
                    "    {marker} {}: {}{}",
                    clean(&meal.line),
                    clean(&meal.description),
                    state(meal)
                ));
            }
        }
    }
    let weeks: Vec<&str> = week.weeks.iter().map(|w| w.id.as_str()).collect();
    if !weeks.is_empty() {
        t.line("");
        t.line(format_args!("Weeks: {}", weeks.join(", ")));
    }
    t.write(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_meals() {
        let meal = Meal {
            line: "Veggie".to_owned(),
            description: "Suppe".to_owned(),
            allergens: Vec::new(),
            orderable: true,
            ordered: 2,
            can_order: true,
            can_cancel: true,
            order_until: None,
            cancel_until: None,
            can_reorder: true,
            note: Some("Hinweis".to_owned()),
            order_key: None,
        };
        assert_eq!(
            state(&meal),
            " [ordered 2, can be ordered, cancel, Hinweis]"
        );
        let side = Meal {
            orderable: false,
            ordered: 0,
            can_order: false,
            can_cancel: false,
            note: None,
            ..meal
        };
        assert_eq!(state(&side), " [comes with the meal]");
        assert_eq!(
            state(&Meal {
                orderable: true,
                ..side
            }),
            ""
        );
    }
}
