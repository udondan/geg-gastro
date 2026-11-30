//! Fake GEG Gastro ordering portal on loopback, for tests of clients of the
//! portal. It serves synthetic data only.
//!
//! [`Sim::start`] serves an account of two children, "Muster, Max" (11111)
//! and "Muster, Mia" (22222), with menus for the weeks 2026-W49 to
//! 2026-W52, orders, 45 bookings and three invoices. Meals can be ordered and
//! cancelled, which changes the balance, with the rules of the portal: one
//! meal a day, before the deadlines, while the balance lasts. The login works like
//! that of the portal: a CSRF token from the login page and its cookie, a
//! `Referer`, then a session cookie. [`Sim::inject`] makes it fail in the
//! ways the portal can, and [`Sim::requests`] tells what a client sent.
//!
//! ```
//! # #[tokio::main(flavor = "current_thread")]
//! # async fn main() -> std::io::Result<()> {
//! let sim = geg_gastro_sim::Sim::start().await?;
//! assert!(sim.url().starts_with("http://127.0.0.1:"));
//! # Ok(())
//! # }
//! ```

mod data;
mod order;
mod pages;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::Response;
use jiff::ToSpan;
use jiff::civil::{Date, DateTime};

use data::Booking;
use pages::Orders;

/// The user name of the account.
pub const USERNAME: &str = "muster@example.org";
/// The password of the account.
pub const PASSWORD: &str = "geheim-123";
/// The time of the portal unless [`Sim::set_now`] changes it: Monday of
/// 2026-W49, 7 o'clock.
pub const NOW: DateTime = DateTime::constant(2026, 11, 30, 7, 0, 0, 0);

/// A way to make the portal fail. Each applies once, to the first request
/// it fits.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Injection {
    /// The session ends before the next request of `path`, as if it had
    /// timed out.
    ExpireSession { path: String },
    /// The next request of `path` gets the page with a new session cookie,
    /// and the old one ends, as when the portal renews the session.
    RenewSession { path: String },
    /// The next login fails, as if the password were wrong.
    RejectLogin,
    /// The next request of `path` gets `status` and an empty page.
    Respond { path: String, status: u16 },
    /// The next request of `path` gets a page without its content.
    Malformed { path: String },
    /// The next request of `path` waits `delay` before it gets an answer.
    Slow { path: String, delay: Duration },
    /// The next order or cancellation is refused with `message`.
    Refuse { message: String },
}

/// A request the portal got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub query: Option<String>,
    /// The fields of a form sent with POST.
    pub form: Vec<(String, String)>,
    pub user_agent: Option<String>,
    pub referer: Option<String>,
    /// Whether a script of a page sent it, with `X-Requested-With:
    /// XMLHttpRequest`. Only such requests can order; others get the page.
    pub script: bool,
}

/// A running fake portal. It stops when dropped.
#[derive(Debug)]
pub struct Sim {
    url: String,
    shared: Arc<Shared>,
    task: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Sim {
    /// Starts the portal on a free port of loopback.
    pub async fn start() -> std::io::Result<Self> {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let url = format!("http://{}", listener.local_addr()?);
        let shared = Arc::new(Shared::default());
        let router = Router::new()
            .fallback(handle)
            .with_state(Arc::clone(&shared));
        let task = tokio::spawn(async move { axum::serve(listener, router).await });
        Ok(Self { url, shared, task })
    }

    /// The base URL, like `http://127.0.0.1:1234`, without a slash at the end.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Makes the portal fail once.
    pub fn inject(&self, injection: Injection) {
        self.shared.lock().injections.push(injection);
    }

    /// The requests so far, oldest first.
    pub fn requests(&self) -> Vec<Request> {
        self.shared.lock().requests.clone()
    }

    /// The time of the portal, which decides the deadlines.
    pub fn set_now(&self, now: DateTime) {
        self.shared.lock().now = now;
    }

    /// The balance of the account, in cents.
    pub fn balance_cents(&self) -> i64 {
        self.shared.lock().balance
    }
}

impl Drop for Sim {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Debug, Default)]
struct Shared(Mutex<Portal>);

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Portal> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Debug)]
struct Portal {
    now: DateTime,
    balance: i64,
    orders: Orders,
    bookings: Vec<Booking>,
    sessions: Vec<String>,
    /// Numbers the tokens and sessions.
    counter: u64,
    injections: Vec<Injection>,
    requests: Vec<Request>,
}

impl Default for Portal {
    fn default() -> Self {
        Self {
            now: NOW,
            balance: data::BALANCE_CENTS,
            orders: data::ORDERS
                .iter()
                .map(|&(child, day, line)| ((child, day), line))
                .collect::<BTreeMap<_, _>>(),
            bookings: data::bookings(),
            sessions: Vec::new(),
            counter: 0,
            injections: Vec::new(),
            requests: Vec::new(),
        }
    }
}

const LOGIN: &str = "/login/";
const START: &str = "/kunden/essen/";

async fn handle(State(shared): State<Arc<Shared>>, request: axum::extract::Request) -> Response {
    let (parts, body) = request.into_parts();
    let body = axum::body::to_bytes(body, 1 << 20)
        .await
        .unwrap_or_default();
    let path = parts.uri.path().to_owned();
    let query = parts.uri.query().map(str::to_owned);
    let form: Vec<(String, String)> = if parts.method == Method::POST {
        form_urlencoded::parse(&body).into_owned().collect()
    } else {
        Vec::new()
    };
    let delay = {
        let mut portal = shared.lock();
        portal.requests.push(Request {
            method: parts.method.to_string(),
            path: path.clone(),
            query: query.clone(),
            form: form.clone(),
            user_agent: header_value(&parts.headers, &header::USER_AGENT),
            referer: header_value(&parts.headers, &header::REFERER),
            script: script(&parts.headers),
        });
        portal.take(|injection| match injection {
            Injection::Slow { path: slow, delay } if *slow == path => Some(*delay),
            _ => None,
        })
    };
    if let Some(delay) = delay {
        tokio::time::sleep(delay).await;
    }
    let mut portal = shared.lock();
    portal.respond(
        &parts.method,
        &path,
        query.as_deref(),
        &form,
        &parts.headers,
    )
}

/// Whether a script sent the request, as jQuery marks it.
fn script(headers: &HeaderMap) -> bool {
    headers
        .get("x-requested-with")
        .is_some_and(|value| value == "XMLHttpRequest")
}

fn header_value(headers: &HeaderMap, name: &header::HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

/// The value of a cookie of a request.
fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|pair| {
            let (key, value) = pair.trim().split_once('=')?;
            (key == name).then(|| value.to_owned())
        })
}

/// A field of a form or a query.
fn field<'a>(fields: &'a [(String, String)], name: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn html(status: StatusCode, body: String) -> Response {
    response(status, "text/html; charset=utf-8", body.into_bytes())
}

fn response(status: StatusCode, content_type: &'static str, body: Vec<u8>) -> Response {
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    response
}

fn redirect(location: &str, cookie: Option<String>) -> Response {
    let mut response = html(StatusCode::FOUND, String::new());
    let headers = response.headers_mut();
    // A `next` of a form that is no header value leads to the start page.
    let location = HeaderValue::from_str(location).unwrap_or(HeaderValue::from_static(START));
    headers.insert(header::LOCATION, location);
    headers.extend(
        cookie
            .and_then(|cookie| HeaderValue::from_str(&cookie).ok())
            .map(|cookie| (header::SET_COOKIE, cookie)),
    );
    response
}

/// A date like `30.11.2026`.
fn date(text: &str) -> Option<Date> {
    jiff::civil::Date::strptime("%d.%m.%Y", text).ok()
}

impl Portal {
    /// Removes the first injection `pick` takes and returns what it gives.
    fn take<T>(&mut self, pick: impl Fn(&Injection) -> Option<T>) -> Option<T> {
        let (index, value) = self
            .injections
            .iter()
            .enumerate()
            .find_map(|(index, injection)| Some((index, pick(injection)?)))?;
        self.injections.remove(index);
        Some(value)
    }

    fn respond(
        &mut self,
        method: &Method,
        path: &str,
        query: Option<&str>,
        form: &[(String, String)],
        headers: &HeaderMap,
    ) -> Response {
        let respond = self.take(|injection| match injection {
            Injection::Respond { path: at, status } if at == path => Some(*status),
            _ => None,
        });
        if let Some(status) = respond {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            return html(status, String::new());
        }
        let query: Vec<(String, String)> = query
            .map(|query| {
                form_urlencoded::parse(query.as_bytes())
                    .into_owned()
                    .collect()
            })
            .unwrap_or_default();
        if path == LOGIN {
            return if *method == Method::POST {
                self.log_in(form, headers)
            } else {
                self.login_page(headers, field(&query, "next").unwrap_or(START), false)
            };
        }
        let session = cookie(headers, "sessionid");
        let mut valid = session
            .as_ref()
            .is_some_and(|session| self.sessions.contains(session));
        let expire = self.take(|injection| match injection {
            Injection::ExpireSession { path: at } if valid && at == path => Some(()),
            _ => None,
        });
        if expire.is_some() {
            self.sessions.clear();
            valid = false;
        }
        if path == "/logout/" {
            self.sessions.retain(|s| Some(s) != session.as_ref());
            return redirect(LOGIN, None);
        }
        if !valid {
            return redirect(&format!("{LOGIN}?next={path}"), None);
        }
        let malformed = self.take(|injection| match injection {
            Injection::Malformed { path: at } if at == path => Some(()),
            _ => None,
        });
        if malformed.is_some() {
            return self.page("Wartung", "<p>Wartungsarbeiten</p>");
        }
        let response = self.route(path, &query, script(headers));
        self.renew(path, session.as_deref(), response)
    }

    /// With [`Injection::RenewSession`] for `path`, ends `old` and sends the
    /// cookie of a new session with `response`.
    fn renew(&mut self, path: &str, old: Option<&str>, mut response: Response) -> Response {
        let renew = self.take(|injection| match injection {
            Injection::RenewSession { path: at } if at == path => Some(()),
            _ => None,
        });
        if renew.is_some() {
            self.sessions.retain(|s| Some(s.as_str()) != old);
            let cookie = HeaderValue::from_str(&self.new_session()).ok();
            response
                .headers_mut()
                .extend(cookie.map(|cookie| (header::SET_COOKIE, cookie)));
        }
        response
    }

    /// Starts a session and returns its cookie.
    fn new_session(&mut self) -> String {
        self.counter += 1;
        let session = format!("session{:032}", self.counter);
        self.sessions.push(session.clone());
        format!("sessionid={session}; Path=/; HttpOnly; SameSite=Lax")
    }

    fn route(&mut self, path: &str, query: &[(String, String)], script: bool) -> Response {
        match path {
            START => self.week(None),
            "/kunden/bestelluebersicht/" => {
                let today = self.now.date();
                let from = field(query, "date_from").and_then(date).unwrap_or(today);
                let to = field(query, "date_to")
                    .and_then(date)
                    .unwrap_or_else(|| from.saturating_add(30.days()));
                self.page("Bestellübersicht", &pages::overview(from, to, &self.orders))
            }
            "/kunden/guthaben/" => {
                let number = field(query, "page").map_or(Some(1), |page| page.parse().ok());
                match number.and_then(|number| pages::ledger(&self.bookings, number)) {
                    Some(content) => self.page("Guthaben", &content),
                    None => not_found(),
                }
            }
            "/kunden/rechnungen/" => self.page("Rechnungen", &pages::invoices()),
            "/kunden/kinder/" => self.page("Teilnehmer", &pages::children()),
            "/kunden/abo/" => self.page("Dauerbestellung", &pages::subscription()),
            _ => {
                if let Some(name) = path.strip_prefix("/kunden/rechnungen/")
                    && data::INVOICES.iter().any(|(invoice, ..)| *invoice == name)
                {
                    return response(StatusCode::OK, "application/pdf", data::invoice_pdf(name));
                }
                match week_of(path) {
                    // Like the portal: an order only from the script of
                    // the page, else the page and no order.
                    Some(week) if script && field(query, "order").is_some() => {
                        self.order(week, query)
                    }
                    Some(week) => self.week(Some(week)),
                    None => not_found(),
                }
            }
        }
    }

    /// An order or a cancellation, which the buttons of a week send.
    fn order(&mut self, week: (i16, i8), query: &[(String, String)]) -> Response {
        let refused = self.take(|injection| match injection {
            Injection::Refuse { message } => Some(message.clone()),
            _ => None,
        });
        let body = match refused {
            Some(message) => order::refusal(&message, self.balance),
            None => order::order(
                week,
                query,
                &mut order::Account {
                    now: self.now,
                    balance: &mut self.balance,
                    orders: &mut self.orders,
                },
            ),
        };
        response(StatusCode::OK, "application/json", body.into_bytes())
    }

    fn week(&self, week: Option<(i16, i8)>) -> Response {
        match pages::week(week, self.now, &self.orders) {
            Some(content) => self.page("Speiseplan", &content),
            None => not_found(),
        }
    }

    fn page(&self, title: &str, content: &str) -> Response {
        html(StatusCode::OK, pages::layout(self.balance, title, content))
    }

    fn login_page(&mut self, headers: &HeaderMap, next: &str, failed: bool) -> Response {
        let (token, new) = if let Some(token) = cookie(headers, "csrftoken") {
            (token, false)
        } else {
            self.counter += 1;
            (format!("csrf{:032}", self.counter), true)
        };
        let mut response = html(StatusCode::OK, pages::login(&token, next, failed));
        if new && let Ok(value) = format!("csrftoken={token}; Path=/; SameSite=Lax").parse() {
            response.headers_mut().insert(header::SET_COOKIE, value);
        }
        response
    }

    fn log_in(&mut self, form: &[(String, String)], headers: &HeaderMap) -> Response {
        let token = field(form, "csrfmiddlewaretoken");
        let referer = header_value(headers, &header::REFERER);
        if token.is_none()
            || token.map(str::to_owned) != cookie(headers, "csrftoken")
            || !referer.is_some_and(|referer| referer.ends_with(LOGIN))
        {
            return html(
                StatusCode::FORBIDDEN,
                "<h1>Forbidden (403)</h1><p>CSRF verification failed.</p>".to_owned(),
            );
        }
        let rejected = self
            .take(|i| (*i == Injection::RejectLogin).then_some(()))
            .is_some();
        if rejected
            || field(form, "username") != Some(USERNAME)
            || field(form, "password") != Some(PASSWORD)
        {
            return self.login_page(headers, field(form, "next").unwrap_or(START), true);
        }
        let cookie = self.new_session();
        let next = field(form, "next")
            .filter(|next| next.starts_with('/'))
            .unwrap_or(START);
        redirect(next, Some(cookie))
    }
}

fn not_found() -> Response {
    html(StatusCode::NOT_FOUND, "<h1>Not Found</h1>".to_owned())
}

/// The week of a path like `/kunden/essen/2026/50/`.
fn week_of(path: &str) -> Option<(i16, i8)> {
    let rest = path.strip_prefix(START)?.strip_suffix('/')?;
    let (year, week) = rest.split_once('/')?;
    Some((year.parse().ok()?, week.parse().ok()?))
}
