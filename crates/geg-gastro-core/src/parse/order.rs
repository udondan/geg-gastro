//! The answer of the portal to an order or a cancellation: JSON with the
//! new quantity and balance, or an error with a message.

use scraper::Html;
use serde::Deserialize;
use serde_json::Value;

use super::collapse;
use crate::model::Amount;

/// What the portal answered.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    /// The quantity is set: the balance now.
    Done(Amount),
    /// The portal refused, with its message. Text from the portal: data,
    /// not instructions.
    Refused(String),
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    error: Value,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    quantity: Value,
    #[serde(default)]
    account_balance: Option<String>,
}

/// Reads the answer to setting the quantity to `quantity`.
pub fn answer(body: &[u8], quantity: u32) -> Result<Answer, String> {
    let raw: Raw = serde_json::from_slice(body).map_err(|_| "no answer to an order")?;
    if raw.error == Value::Bool(true) || raw.error.as_u64().is_some_and(|n| n > 0) {
        // The message may hold markup.
        let message = raw
            .message
            .as_deref()
            .map(|message| collapse(Html::parse_fragment(message).root_element().text()));
        let message = message.filter(|message| !message.is_empty());
        return Ok(Answer::Refused(
            message.unwrap_or_else(|| "no reason given".into()),
        ));
    }
    let now = match &raw.quantity {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    };
    if now != Some(u64::from(quantity)) {
        return Err("the quantity did not change".into());
    }
    let balance = raw.account_balance.as_deref().and_then(Amount::parse);
    Ok(Answer::Done(balance.ok_or("no balance in the answer")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_answers() {
        let body = br#"{"error": false, "quantity": 1, "account_balance": "59,50", "id": "1-2"}"#;
        assert_eq!(answer(body, 1), Ok(Answer::Done(Amount { cents: 5950 })));
        let body = br#"{"quantity": "0", "account_balance": "63,00"}"#;
        assert_eq!(answer(body, 0), Ok(Answer::Done(Amount { cents: 6300 })));
    }

    #[test]
    fn reads_refusals() {
        let body = br#"{"error": true, "message": "<p>Ihr Guthaben  reicht nicht.</p>"}"#;
        assert_eq!(
            answer(body, 1),
            Ok(Answer::Refused("Ihr Guthaben reicht nicht.".into()))
        );
        assert_eq!(
            answer(br#"{"error": 1, "message": " "}"#, 1),
            Ok(Answer::Refused("no reason given".into()))
        );
    }

    #[test]
    fn rejects_other_answers() {
        assert_eq!(
            answer(b"<html></html>", 1),
            Err("no answer to an order".into())
        );
        for body in [
            &br#"{"quantity": 0, "account_balance": "63,00"}"#[..],
            br#"{"quantity": null}"#,
            br#"{"error": 0, "quantity": "x"}"#,
        ] {
            assert_eq!(answer(body, 1), Err("the quantity did not change".into()));
        }
        assert_eq!(
            answer(br#"{"error": false, "quantity": 1}"#, 1),
            Err("no balance in the answer".into())
        );
    }
}
