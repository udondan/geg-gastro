//! The login page.

use scraper::Html;

use super::selector;

/// The CSRF token of the login form. The page has two forms with the same
/// token; the one with a `next` field comes first.
pub fn csrf_token(document: &Html) -> Option<String> {
    let token = selector("input[name=csrfmiddlewaretoken]");
    let forms = selector("form");
    let next = selector("input[name=next]");
    let mut candidates: Vec<_> = document.select(&forms).collect();
    candidates.sort_by_key(|form| form.select(&next).next().is_none());
    candidates
        .into_iter()
        .find_map(|form| form.select(&token).next())
        .and_then(|input| input.value().attr("value"))
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Whether the page asks for a login: it has a password field.
pub fn is_login_page(document: &Html) -> bool {
    document
        .select(&selector("form input[name=password]"))
        .next()
        .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"
        <form id="login_form" action="/login/" method="post">
          <input type="hidden" name="csrfmiddlewaretoken" value="first">
          <input id="email" name="username"><input id="pass" name="password" type="password">
        </form>
        <form method="post" action="/login/">
          <input type="hidden" name="csrfmiddlewaretoken" value="second">
          <input type="hidden" name="next" value="">
          <input id="id_username" name="username"><input id="id_password" name="password">
        </form>"#;

    #[test]
    fn takes_the_token_of_the_form_with_next() {
        let document = Html::parse_document(PAGE);
        assert_eq!(csrf_token(&document).as_deref(), Some("second"));
        assert!(is_login_page(&document));
    }

    #[test]
    fn falls_back_to_any_form() {
        let document =
            Html::parse_document(r#"<form><input name="csrfmiddlewaretoken" value="only"></form>"#);
        assert_eq!(csrf_token(&document).as_deref(), Some("only"));
        assert!(!is_login_page(&document));
    }

    #[test]
    fn needs_a_token() {
        for page in [
            "<p>no form</p>",
            r#"<form><input name="csrfmiddlewaretoken" value=""></form>"#,
            r#"<form><input name="csrfmiddlewaretoken"></form>"#,
        ] {
            assert_eq!(csrf_token(&Html::parse_document(page)), None, "{page}");
        }
    }
}
