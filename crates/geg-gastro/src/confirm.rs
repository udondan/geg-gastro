//! Asking before an order or a cancellation, which change the balance.

use std::io::{self, BufRead, IsTerminal as _, Write};

use geg_gastro_core::Error;

/// Asks `question` on the terminal. Without one, nothing can ask, and the
/// command needs `--yes`.
pub(crate) fn ask(question: &str) -> anyhow::Result<()> {
    let stdin = io::stdin();
    confirm(
        question,
        stdin.is_terminal(),
        &mut stdin.lock(),
        &mut io::stderr(),
    )
}

fn confirm(
    question: &str,
    terminal: bool,
    input: &mut impl BufRead,
    prompt: &mut impl Write,
) -> anyhow::Result<()> {
    if !terminal {
        return Err(Error::InvalidInput(format!(
            "{question} Confirm with --yes, as there is no terminal to ask"
        ))
        .into());
    }
    write!(prompt, "{question} [y/N] ")?;
    prompt.flush()?;
    let mut line = String::new();
    input.read_line(&mut line)?;
    let answer = line.trim().to_lowercase();
    if matches!(answer.as_str(), "y" | "yes" | "j" | "ja") {
        Ok(())
    } else {
        Err(Error::InvalidInput("not confirmed, so nothing changed".into()).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(input: &str, terminal: bool) -> (anyhow::Result<()>, String) {
        let mut prompt = Vec::new();
        let result = confirm("Order?", terminal, &mut input.as_bytes(), &mut prompt);
        (result, String::from_utf8(prompt).unwrap())
    }

    #[test]
    fn asks_on_a_terminal() {
        for yes in ["y\n", " Ja\r\n", "YES"] {
            let (result, prompt) = answer(yes, true);
            assert!(result.is_ok(), "{yes}");
            assert_eq!(prompt, "Order? [y/N] ");
        }
        for no in ["\n", "n\n", "", "nein"] {
            let error = answer(no, true).0.unwrap_err();
            assert_eq!(
                error.to_string(),
                "not confirmed, so nothing changed",
                "{no}"
            );
        }
    }

    #[test]
    fn needs_yes_without_a_terminal() {
        let (result, prompt) = answer("y\n", false);
        assert_eq!(
            result.unwrap_err().to_string(),
            "Order? Confirm with --yes, as there is no terminal to ask"
        );
        assert_eq!(prompt, "");
    }
}
