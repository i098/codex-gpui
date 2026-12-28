#[path = "common/mod.rs"]
mod common;

use anyhow::{Context as _, Result, bail, ensure};
use app::Route;
use app::host::{Host, Identity, Request};
use common::Fx;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use ui::motion::BASIC;
use ui::screens::dots::Load;

#[test]
fn proxy() {
    common::proxy_child();
}

const ACCOUNT: &str = "00000000-0000-4000-8000-000000000000";
const USER: &str = "user";
const DOT_USER: &str = "dot-user";
const ROOM: &str = "room-fixture-1";
const THREAD: &str = "thread-dot-1";

struct Backend {
    available: bool,
    reads: AtomicUsize,
    requests: Mutex<Vec<(String, String, Option<String>)>>,
    messages: Mutex<Vec<Value>>,
    fail_send: AtomicBool,
    fail_primary: AtomicBool,
}

impl Backend {
    fn requests(&self) -> Vec<(String, String, Option<String>)> {
        self.requests.lock().unwrap().clone()
    }

    fn push_message(&self, message: Value) {
        self.messages.lock().unwrap().push(message);
    }
}

impl Host for Backend {
    fn fetch(&self, request: &Request) -> Result<Value> {
        let Request::Http(request) = request else {
            bail!("not an HTTP request");
        };
        let method = request["method"].as_str().unwrap_or_default().to_owned();
        let url = request["url"].as_str().context("url")?.to_owned();
        let body = request["body"].as_str().map(str::to_owned);
        self.requests
            .lock()
            .unwrap()
            .push((method.clone(), url.clone(), body.clone()));
        let room_path = format!("/messaging/rooms/{ROOM}");
        let read_path = format!("{room_path}/read");
        let messages_path = format!("{room_path}/messages");
        let messages_query = format!("{messages_path}?");
        let (status, response) = match (method.as_str(), url.as_str()) {
            ("GET", "/accounts/check/v4-2023-04-27") => {
                self.reads.fetch_add(1, Ordering::SeqCst);
                let account = json!({"structure": "personal", "plan_type": "plus",
                    "tbo_config": {"tbo_available": self.available, "plan_eligible": self.available}});
                (200, json!({"accounts": {ACCOUNT: {"account": account}}}))
            }
            ("GET", "/tbo/primary") => {
                if self.fail_primary.load(Ordering::SeqCst) {
                    (500, json!({"detail": "temporary failure"}))
                } else if !self.available {
                    (403, json!({"detail": "unavailable"}))
                } else {
                    (
                        200,
                        json!({
                            "dot_id": "dot-1",
                            "selection": {
                                "thread_id": THREAD,
                                "messaging_room_id": ROOM,
                                "account_user_id": USER
                            }
                        }),
                    )
                }
            }
            ("GET", url) if url == room_path.as_str() => (200, json!({"id": ROOM})),
            ("GET", url)
                if url == messages_path.as_str() || url.starts_with(messages_query.as_str()) =>
            {
                (200, json!({"items": self.messages.lock().unwrap().clone()}))
            }
            ("POST", url) if url == read_path.as_str() => (200, json!({"ok": true})),
            ("POST", url) if url == messages_path.as_str() => {
                if self.fail_send.load(Ordering::SeqCst) {
                    (500, json!({"detail": "send failed"}))
                } else {
                    let payload: Value = body
                        .as_deref()
                        .and_then(|body| serde_json::from_str(body).ok())
                        .unwrap_or(Value::Null);
                    let text = payload["content"]["text"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned();
                    let request_id = payload["request_id"].as_str().map(str::to_owned);
                    let next = self.messages.lock().unwrap().len() + 1;
                    self.push_message(json!({
                        "id": format!("m-sent-{next}"),
                        "created_at": format!("2026-12-28T10:00:0{next}Z"),
                        "role": "user",
                        "account_user_id": USER,
                        "request_id": request_id,
                        "content": {"text": text}
                    }));
                    self.push_message(json!({
                        "id": format!("m-reply-{next}"),
                        "created_at": format!("2026-12-28T10:00:1{next}Z"),
                        "role": "user",
                        "account_user_id": DOT_USER,
                        "content": {"text": format!("Reply to {text}")}
                    }));
                    (200, json!({"id": format!("m-sent-{next}")}))
                }
            }
            _ => (404, json!({"detail": "not found"})),
        };
        Ok(json!({"status": status, "bodyJsonString": response.to_string()}))
    }

    fn identity(&self) -> Option<Identity> {
        Some(Identity {
            account_id: ACCOUNT.into(),
            user_id: USER.into(),
            device_id: "device".into(),
        })
    }
}

fn visible(fx: &mut Fx, selector: &str) -> bool {
    fx.cx
        .debug_bounds(fx.window, selector)
        .is_ok_and(|bounds| bounds.is_some())
}

fn click(fx: &mut Fx, selector: &str) -> Result<()> {
    let bounds = fx
        .cx
        .debug_bounds(fx.window, selector)?
        .with_context(|| format!("{selector} is not on screen"))?;
    let center = bounds.center();
    fx.click((f32::from(center.x), f32::from(center.y)))
}

fn backend(available: bool) -> Arc<Backend> {
    Arc::new(Backend {
        available,
        reads: AtomicUsize::new(0),
        requests: Mutex::new(Vec::new()),
        messages: Mutex::new(Vec::new()),
        fail_send: AtomicBool::new(false),
        fail_primary: AtomicBool::new(false),
    })
}

fn click_your_dot(backend: Option<Arc<Backend>>) -> Result<Fx> {
    let mut fx = Fx::new()?;
    if let Some(backend) = backend {
        fx.root
            .update(&mut fx.cx, |root, cx| root.set_host(backend, cx));
    }
    click(&mut fx, "your-dot")?;
    Ok(fx)
}

fn wait_ready(fx: &mut Fx) -> Result<()> {
    ensure!(fx.route() == Route::Dots, "route {:?}", fx.route());
    fx.wait("the dot to load", |fx| {
        fx.read(|root, cx| {
            root.dots_page()
                .is_some_and(|page| matches!(page.read(cx).load, Load::Ready(_)))
        })
    })
}

#[test]
fn unreadable_account_offers_try_again() -> Result<()> {
    let mut fx = click_your_dot(None)?;
    ensure!(fx.route() == Route::Dots, "route {:?}", fx.route());
    fx.wait("the error", |fx| visible(fx, "dots-retry"))?;
    fx.capture_evidence("CGX_DOTS_EVIDENCE", "dots-error")?;
    ensure!(fx.cx.take_opened_url().is_none(), "a URL opened");
    ensure!(visible(&mut fx, "your-dot"), "the row went away");
    Ok(())
}

#[test]
fn unavailable_dot_shows_the_error_and_drops_the_row() -> Result<()> {
    let backend = backend(false);
    let mut fx = click_your_dot(Some(backend.clone()))?;
    ensure!(fx.route() == Route::Dots, "route {:?}", fx.route());
    fx.wait("the error", |fx| visible(fx, "dots-retry"))?;
    fx.wait("the row to hide", |fx| !visible(fx, "your-dot"))?;
    fx.capture_evidence("CGX_DOTS_EVIDENCE", "dots-unavailable")?;
    click(&mut fx, "dots-retry")?;
    fx.wait("a second read", |_| {
        backend.reads.load(Ordering::SeqCst) == 2
    })?;
    fx.wait("the error again", |fx| visible(fx, "dots-retry"))?;
    ensure!(fx.cx.take_opened_url().is_none(), "a URL opened");
    Ok(())
}

#[test]
fn available_dot_loads_native_thread_without_opening_a_url() -> Result<()> {
    let backend = backend(true);
    backend.push_message(json!({
        "id": "m-1",
        "created_at": "2026-12-28T09:00:00Z",
        "role": "user",
        "account_user_id": USER,
        "content": {"text": "Hello dot"}
    }));
    backend.push_message(json!({
        "id": "m-2",
        "created_at": "2026-12-28T09:00:01Z",
        "role": "user",
        "account_user_id": DOT_USER,
        "content": {"text": "Hello! What can I do for you?"}
    }));
    let mut fx = click_your_dot(Some(backend.clone()))?;
    wait_ready(&mut fx)?;
    ensure!(fx.cx.take_opened_url().is_none(), "a URL opened");
    ensure!(visible(&mut fx, "your-dot"), "the row went away");
    ensure!(visible(&mut fx, "dots-page"), "the page is missing");
    ensure!(visible(&mut fx, "dots-orb"), "the orb is missing");
    ensure!(
        visible(&mut fx, "dots-msg-m-1") && visible(&mut fx, "dots-msg-m-2"),
        "messages are missing"
    );
    ensure!(
        !visible(&mut fx, "dots-onboarding"),
        "onboarding showed for a thread with messages"
    );
    let (profile, messages) = fx.read(|root, cx| {
        let conversation = root
            .dots_page()
            .unwrap()
            .read(cx)
            .conversation()
            .unwrap()
            .clone();
        (conversation.profile, conversation.messages)
    });
    ensure!(profile.room_id == ROOM, "room {}", profile.room_id);
    ensure!(profile.dot_id == "dot-1", "dot {}", profile.dot_id);
    ensure!(profile.thread_id.as_deref() == Some(THREAD), "thread");
    ensure!(profile.user_id == USER, "user {}", profile.user_id);
    ensure!(messages.len() == 2, "messages {}", messages.len());
    ensure!(
        messages[0].own && messages[0].text == "Hello dot",
        "first message"
    );
    ensure!(
        !messages[1].own && messages[1].text == "Hello! What can I do for you?",
        "second message"
    );
    let requests = backend.requests();
    ensure!(
        requests
            .iter()
            .any(|(method, url, _)| method == "GET" && url == "/tbo/primary"),
        "primary dot not read"
    );
    ensure!(
        requests
            .iter()
            .any(|(method, url, _)| method == "GET" && url == &format!("/messaging/rooms/{ROOM}")),
        "room not read"
    );
    ensure!(
        requests.iter().any(|(method, url, _)| method == "GET"
            && url.starts_with(&format!("/messaging/rooms/{ROOM}/messages"))),
        "messages not read"
    );
    ensure!(
        requests
            .iter()
            .any(|(method, url, _)| method == "POST"
                && url == &format!("/messaging/rooms/{ROOM}/read")),
        "room not marked read"
    );
    ensure!(fx.composer_text()?.is_empty(), "composer not empty");
    fx.advance(BASIC)?;
    fx.capture_evidence("CGX_DOTS_EVIDENCE", "dots-thread")?;
    Ok(())
}

#[test]
fn onboarding_focuses_composer_and_sends_a_message() -> Result<()> {
    let backend = backend(true);
    let mut fx = click_your_dot(Some(backend.clone()))?;
    wait_ready(&mut fx)?;
    fx.advance(BASIC)?;
    ensure!(visible(&mut fx, "dots-onboarding"), "onboarding is missing");
    ensure!(visible(&mut fx, "dots-message"), "Message is missing");
    ensure!(visible(&mut fx, "dots-voice-call"), "Voice call is missing");
    ensure!(
        visible(&mut fx, "dots-connect-phone"),
        "Connect phone is missing"
    );
    ensure!(fx.cx.take_opened_url().is_none(), "a URL opened");
    fx.capture_evidence("CGX_DOTS_EVIDENCE", "dots-onboarding")?;
    click(&mut fx, "dots-message")?;
    fx.wait("composer focus", |fx| {
        fx.composer_focused().unwrap_or(false)
    })?;
    fx.advance(BASIC)?;
    ensure!(
        !visible(&mut fx, "dots-onboarding"),
        "onboarding did not dismiss"
    );
    fx.type_text("Plan my week")?;
    let draft = fx.composer_text()?;
    ensure!(draft == "Plan my week", "composer {draft:?}");
    fx.keys("enter")?;
    fx.wait("the sent reply", |fx| {
        fx.read(|root, cx| {
            root.dots_page().is_some_and(|page| {
                page.read(cx).conversation().is_some_and(|conversation| {
                    conversation
                        .messages
                        .iter()
                        .any(|message| message.own && message.text == "Plan my week")
                        && conversation
                            .messages
                            .iter()
                            .any(|message| !message.own && message.text == "Reply to Plan my week")
                })
            })
        })
    })?;
    let requests = backend.requests();
    let send = requests
        .iter()
        .find(|(method, url, _)| {
            method == "POST" && url == &format!("/messaging/rooms/{ROOM}/messages")
        })
        .context("no message was sent")?;
    let payload: Value = serde_json::from_str(send.2.as_deref().context("no send body")?)?;
    ensure!(
        payload["content"]["text"] == "Plan my week",
        "send payload {payload}"
    );
    ensure!(
        payload["request_id"]
            .as_str()
            .is_some_and(|id| !id.is_empty()),
        "send payload lacks request_id"
    );
    fx.wait("the composer to clear", |fx| {
        fx.composer_text().is_ok_and(|text| text.is_empty())
    })?;
    fx.advance(BASIC)?;
    ensure!(
        visible(&mut fx, "dots-msg-m-sent-1") && visible(&mut fx, "dots-msg-m-reply-1"),
        "sent bubbles are missing"
    );
    fx.capture_evidence("CGX_DOTS_EVIDENCE", "dots-sent")?;
    Ok(())
}

#[test]
fn failed_send_shows_notice_and_removes_the_pending_message() -> Result<()> {
    let backend = backend(true);
    backend.fail_send.store(true, Ordering::SeqCst);
    let mut fx = click_your_dot(Some(backend))?;
    wait_ready(&mut fx)?;
    fx.advance(BASIC)?;
    click(&mut fx, "dots-message")?;
    fx.wait("composer focus", |fx| {
        fx.composer_focused().unwrap_or(false)
    })?;
    fx.type_text("Will fail")?;
    fx.keys("enter")?;
    fx.wait("the send error", |fx| {
        fx.read(|root, cx| {
            root.dots_page().is_some_and(|page| {
                page.read(cx)
                    .notice
                    .as_ref()
                    .is_some_and(|notice| notice.text.contains("Couldn't send message"))
            })
        })
    })?;
    let messages = fx.read(|root, cx| {
        root.dots_page()
            .and_then(|page| page.read(cx).conversation().map(|c| c.messages.clone()))
            .unwrap_or_default()
    });
    ensure!(messages.is_empty(), "pending message stayed: {messages:?}");
    fx.advance(BASIC)?;
    ensure!(visible(&mut fx, "dots-notice"), "notice is missing");
    fx.capture_evidence("CGX_DOTS_EVIDENCE", "dots-send-error")?;
    click(&mut fx, "dots-notice-dismiss")?;
    fx.advance(BASIC)?;
    ensure!(!visible(&mut fx, "dots-notice"), "notice did not dismiss");
    Ok(())
}

#[test]
fn thread_load_failure_offers_retry_and_recovers() -> Result<()> {
    let backend = backend(true);
    backend.fail_primary.store(true, Ordering::SeqCst);
    let mut fx = click_your_dot(Some(backend.clone()))?;
    ensure!(fx.route() == Route::Dots, "route {:?}", fx.route());
    fx.wait("the error", |fx| visible(fx, "dots-retry"))?;
    ensure!(visible(&mut fx, "your-dot"), "a capable row went away");
    backend.fail_primary.store(false, Ordering::SeqCst);
    click(&mut fx, "dots-retry")?;
    wait_ready(&mut fx)?;
    fx.advance(BASIC)?;
    ensure!(visible(&mut fx, "dots-onboarding"), "onboarding is missing");
    ensure!(fx.cx.take_opened_url().is_none(), "a URL opened");
    Ok(())
}

#[test]
fn voice_call_opens_the_call_card_and_ends_it() -> Result<()> {
    let backend = backend(true);
    let mut fx = click_your_dot(Some(backend))?;
    wait_ready(&mut fx)?;
    fx.advance(BASIC)?;
    click(&mut fx, "dots-voice-call")?;
    fx.wait("the call card", |fx| visible(fx, "dots-call-card"))?;
    fx.advance(BASIC)?;
    ensure!(visible(&mut fx, "dots-call-card"), "call card is missing");
    ensure!(visible(&mut fx, "dots-call-end"), "end call is missing");
    ensure!(
        !visible(&mut fx, "dots-onboarding"),
        "onboarding stayed during the call"
    );
    fx.capture_evidence("CGX_DOTS_EVIDENCE", "dots-voice-call")?;
    click(&mut fx, "dots-call-end")?;
    fx.advance(BASIC)?;
    ensure!(!visible(&mut fx, "dots-call-card"), "call card stayed");
    Ok(())
}

#[test]
fn connect_phone_opens_mobile_setup() -> Result<()> {
    let backend = backend(true);
    let mut fx = click_your_dot(Some(backend))?;
    wait_ready(&mut fx)?;
    fx.advance(BASIC)?;
    click(&mut fx, "dots-connect-phone")?;
    fx.wait("mobile setup", |fx| fx.route() == Route::Mobile)?;
    ensure!(fx.cx.take_opened_url().is_none(), "a URL opened");
    Ok(())
}
