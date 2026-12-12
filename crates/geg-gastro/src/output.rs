//! How commands print their results: as text, JSON or YAML.
//!
//! JSON and YAML quote the strings from the portal, like menu descriptions,
//! so that they cannot change the structure of the document.

use std::io::Write;

use geg_gastro_core::model::ErrorBody;
use serde::Serialize;

/// How to print the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Format {
    Text,
    Json,
    Yaml,
}

impl Format {
    /// Text for a terminal, else JSON.
    pub(crate) fn for_terminal(terminal: bool) -> Self {
        if terminal { Self::Text } else { Self::Json }
    }
}

/// Prints `value` as JSON or YAML, or as text with `text`. Commands print
/// their results with this, so that every format works for all of them.
pub(crate) fn show<T, W>(
    value: &T,
    format: Format,
    out: &mut W,
    text: impl FnOnce(&T, &mut W) -> anyhow::Result<()>,
) -> anyhow::Result<()>
where
    T: Serialize + ?Sized,
    W: Write,
{
    match format {
        Format::Text => text(value, out),
        Format::Json => json(value, out),
        Format::Yaml => yaml(value, out),
    }
}

pub(crate) fn json(value: &(impl Serialize + ?Sized), out: &mut impl Write) -> anyhow::Result<()> {
    serde_json::to_writer_pretty(&mut *out, value)?;
    writeln!(out)?;
    Ok(())
}

pub(crate) fn yaml(value: &(impl Serialize + ?Sized), out: &mut impl Write) -> anyhow::Result<()> {
    serde_saphyr::to_io_writer(out, &value)?;
    Ok(())
}

/// What `login`, `logout` and `invoices download` did.
#[derive(Debug, Serialize)]
pub(crate) struct Done {
    pub(crate) username: Option<String>,
    pub(crate) file: Option<String>,
    pub(crate) message: String,
}

impl Done {
    pub(crate) fn text(&self, out: &mut impl Write) -> anyhow::Result<()> {
        writeln!(out, "{}", self.message)?;
        Ok(())
    }
}

/// An error for machines: its message, a stable status like
/// `login_failed`, and the children that fit an ambiguous name.
pub(crate) fn failure(error: &anyhow::Error) -> ErrorBody {
    let core = error
        .chain()
        .find_map(|e| e.downcast_ref::<geg_gastro_core::Error>());
    match core {
        Some(core) => ErrorBody {
            error: format!("{error:#}"),
            ..core.body()
        },
        None => ErrorBody {
            error: format!("{error:#}"),
            status: "error".to_owned(),
            candidates: Vec::new(),
        },
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// What `write` prints.
    pub(crate) fn text(write: impl FnOnce(&mut Vec<u8>) -> anyhow::Result<()>) -> String {
        let mut out = Vec::new();
        write(&mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn prints_text_only_to_terminals() {
        assert_eq!(Format::for_terminal(true), Format::Text);
        assert_eq!(Format::for_terminal(false), Format::Json);
    }

    /// Texts that would change the structure of a YAML document if they
    /// were not quoted.
    const TRICKY: [&str; 12] = [
        "a: b",
        "line\nbreak",
        "# comment",
        "- item",
        "[list]",
        "{map}",
        "&anchor",
        "*alias",
        "!tag",
        "---",
        "null",
        "no",
    ];

    #[test]
    fn quotes_strings_in_yaml() {
        for description in TRICKY {
            let value = json!({ "meals": [{ "description": description }] });
            let yaml = text(|out| yaml(&value, out));
            let back: Value =
                serde_saphyr::from_str(&yaml).unwrap_or_else(|e| panic!("{e}: {yaml}"));
            assert_eq!(back, value, "{description:?}");
        }
    }

    #[test]
    fn prints_the_formats() {
        let value = json!({ "line": "Veggie" });
        let print = |format| {
            text(|out| {
                show(&value, format, out, |v, out| {
                    Ok(writeln!(out, "{}", v["line"].as_str().unwrap())?)
                })
            })
        };
        assert_eq!(print(Format::Text), "Veggie\n");
        assert_eq!(print(Format::Json), "{\n  \"line\": \"Veggie\"\n}\n");
        assert_eq!(print(Format::Yaml), "line: Veggie\n");
    }

    #[test]
    fn describes_errors_for_machines() {
        let error = anyhow::anyhow!("cannot write").context("cannot save the invoice");
        let body = failure(&error);
        assert_eq!(body.status, "error");
        assert_eq!(body.error, "cannot save the invoice: cannot write");
        let ambiguous = geg_gastro_core::Error::AmbiguousChild {
            query: "Muster".to_owned(),
            candidates: vec!["Muster, Max".to_owned(), "Muster, Mia".to_owned()],
        };
        let body = failure(&anyhow::Error::new(ambiguous).context("cannot pick the child"));
        assert_eq!(body.status, "ambiguous_child");
        assert_eq!(body.candidates.len(), 2);
        assert!(
            body.error.starts_with("cannot pick the child: "),
            "{}",
            body.error
        );
    }
}
