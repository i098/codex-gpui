//! Rail `Space` opens `/space` and lists the account's Spaces from `GET /spaces/v2`.

use crate::common;

use anyhow::{Context, Result, bail, ensure};
use app::Route;
use app::host::{Host, ReplayHost, Request};
use common::{Fx, RAIL_SPACE};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use ui::screens::space::{PageRetry, Pages, Retry, Spaces, View};

const RECORDING: &str = include_str!("../../../fixtures/space-sites.json");

fn names(fx: &Fx) -> Option<Vec<String>> {
    fx.read(|root, cx| {
        let page = root.space_page()?.read(cx);
        let Spaces::Ready(_) = &page.spaces else {
            return None;
        };
        Some(
            page.visible(cx)
                .into_iter()
                .map(|space| space.name)
                .collect(),
        )
    })
}

fn page_titles(fx: &Fx) -> Option<Vec<String>> {
    fx.read(|root, cx| {
        let page = root.space_page()?.read(cx);
        let Pages::Ready(pages) = &page.pages else {
            return None;
        };
        Some(pages.iter().map(|page| page.label().to_owned()).collect())
    })
}

#[test]
fn rail_space_lists_spaces_from_every_page() -> Result<()> {
    let mut fx = Fx::new()?;
    fx.capture_evidence("CGX_SPACE_EVIDENCE", "before-rail-space")?;
    let host = Arc::new(ReplayHost::from_recording(RECORDING)?);
    fx.root
        .update(&mut fx.cx, |root, cx| root.set_host(host, cx));
    fx.click(RAIL_SPACE)?;
    ensure!(fx.route() == Route::Space, "route {:?}", fx.route());
    ensure!(fx.shell(|s| s.selected_rail == Some("space") && s.can_go_back));
    fx.wait("the Spaces list", |fx| names(fx).is_some())?;
    // Newest `updated_at` first, across both `next_cursor` pages.
    ensure!(names(&fx) == Some(vec!["Launch notes".into(), "Demo space".into()]));
    fx.wait("the Pages list", |fx| page_titles(fx).is_some())?;
    // Newest `last_used_at` first: the second `next_cursor` page holds the older Page.
    ensure!(
        page_titles(&fx) == Some(vec!["Launch notes page".into(), "Older page".into()]),
        "pages {:?}",
        page_titles(&fx)
    );
    fx.capture_evidence("CGX_SPACE_EVIDENCE", "after-rail-space")?;

    // The tab bar between the Spaces and the Pages: `Pages` switches the list, and a
    // tab whose source has not loaded does not.
    let view = |fx: &Fx| fx.read(|root, cx| root.space_page().map(|page| page.read(cx).view));
    for tab in [
        "space-tab-suggested",
        "space-tab-all",
        "space-tab-pages",
        "space-tab-pinned",
        "space-tab-files",
        "space-tab-sites",
    ] {
        ensure!(
            fx.cx.debug_bounds(fx.window, tab)?.is_some(),
            "missing debug_selector {tab}"
        );
    }
    fx.click_id("space-tab-pages")?;
    ensure!(view(&fx) == Some(View::Pages), "view {:?}", view(&fx));
    fx.click_id("space-tab-sites")?;
    ensure!(
        view(&fx) == Some(View::Pages),
        "a tab without a source switched the view"
    );
    // Hovering a Page row records it, which hides its divider and the one above it.
    let hovered = |fx: &Fx| fx.read(|root, cx| root.space_page().unwrap().read(cx).hovered);
    for (id, row) in [
        ("page-page-00000000000000000000000003", 0),
        ("page-page-00000000000000000000000004", 1),
    ] {
        fx.hover_id(id)?;
        fx.advance(ui::motion::BASIC)?;
        ensure!(hovered(&fx) == Some(row), "hover {id}: {:?}", hovered(&fx));
    }
    // `reference_shot` parks the pointer, so this one keeps it on the second Page.
    if let Some(dir) = std::env::var_os("CGX_SPACE_EVIDENCE") {
        std::fs::create_dir_all(&dir)?;
        fx.shot()?
            .save(std::path::Path::new(&dir).join("hover-rail-space.png"))?;
    }
    fx.hover_id("space-search")?;
    fx.advance(ui::motion::BASIC)?;
    ensure!(hovered(&fx).is_none(), "leave: {:?}", hovered(&fx));

    let query = fx.read(|root, cx| root.space_page().unwrap().read(cx).query.clone());
    fx.cx
        .update(|cx| query.update(cx, |q, cx| q.set_text("  DEMO ", cx)));
    ensure!(names(&fx) == Some(vec!["Demo space".into()]));
    fx.cx
        .update(|cx| query.update(cx, |q, cx| q.set_text("zzz", cx)));
    ensure!(
        names(&fx) == Some(Vec::new()),
        "no-match state keeps an empty list"
    );

    fx.click_id("back")?;
    ensure!(fx.route() == Route::Home, "Back: {:?}", fx.route());
    Ok(())
}

/// Answers the landing reads and records every request, so the test sees `POST /pages`.
struct CreateHost(Mutex<Vec<Value>>);

impl Host for CreateHost {
    fn fetch(&self, request: &Request) -> Result<Value> {
        let Request::Http(http) = request else {
            bail!("unexpected local request");
        };
        self.0.lock().unwrap().push(http.clone());
        let url = http["url"].as_str().unwrap_or_default();
        if http["method"] == "POST" && url == "/pages" {
            return Ok(json!({
                "status": 200,
                "body": r#"{"metadata":{"page_id":"created-page","document_type":"page"}}"#,
            }));
        }
        if url.starts_with("/pages?") {
            return Ok(json!({
                "status": 200,
                "body": r#"{"items":[{"page_id":"old-page","title":"Old page","document_type":"page","last_used_at":"2026-12-27T20:00:00Z"}],"next_cursor":null}"#,
            }));
        }
        if url.starts_with("/spaces/v2?") {
            return Ok(json!({
                "status": 200,
                "body": r#"{"items":[],"next_cursor":null}"#,
            }));
        }
        bail!("unexpected {http}")
    }
}

#[test]
fn rail_space_new_page_posts_the_create_and_prepends_the_row() -> Result<()> {
    let mut fx = Fx::new()?;
    let host = Arc::new(CreateHost(Mutex::default()));
    fx.root
        .update(&mut fx.cx, |root, cx| root.set_host(host.clone(), cx));
    fx.cx.update_window(fx.window, |_, window, cx| {
        window.dispatch_action(Box::new(ui::OpenSpace), cx);
    })?;
    fx.wait("the initial Pages list", |fx| {
        page_titles(fx) == Some(vec!["Old page".into()])
    })?;

    fx.click_id("space-new-page")?;

    fx.wait("the created Page row", |fx| {
        page_titles(fx) == Some(vec!["Untitled".into(), "Old page".into()])
    })?;
    let sent = host.0.lock().unwrap();
    let posts: Vec<&Value> = sent
        .iter()
        .filter(|http| http["method"] == "POST" && http["url"] == "/pages")
        .collect();
    ensure!(posts.len() == 1, "expected one POST /pages, got {posts:?}");
    let body: Value = serde_json::from_str(posts[0]["body"].as_str().context("POST /pages body")?)?;
    let key = body["idempotency_key"]
        .as_str()
        .context("idempotency_key")?;
    uuid::Uuid::parse_str(key)?;
    let mut without_key = body.clone();
    without_key["idempotency_key"] = json!("<uuid>");
    ensure!(
        without_key
            == json!({
                "destination": "personal_file_drive",
                "idempotency_key": "<uuid>",
                "initial_blocks": [],
                "title": "",
            }),
        "body {body}"
    );
    let ids = fx.read(|root, cx| {
        let page = root.space_page()?.read(cx);
        let Pages::Ready(pages) = &page.pages else {
            return None;
        };
        Some(pages.iter().map(|page| page.id.clone()).collect::<Vec<_>>())
    });
    ensure!(
        ids == Some(vec!["created-page".into(), "old-page".into()]),
        "ids {ids:?}"
    );
    Ok(())
}

/// Fails the first `/spaces/v2` read, then answers an empty list.
struct FlakyHost(AtomicBool);

impl Host for FlakyHost {
    fn fetch(&self, request: &Request) -> Result<Value> {
        let Request::Http(http) = request else {
            bail!("unexpected local request");
        };
        ensure!(http["url"] == "/spaces/v2?limit=100", "unexpected {http}");
        if !self.0.swap(true, Ordering::SeqCst) {
            return Ok(
                json!({"value": {"responseType": "error", "status": 403, "error": "Forbidden"}}),
            );
        }
        Ok(json!({"status": 200, "body": r#"{"items":[],"next_cursor":null}"#}))
    }
}

#[test]
fn rail_space_load_error_retries_to_empty_state() -> Result<()> {
    let mut fx = Fx::new()?;
    let host = Arc::new(FlakyHost(AtomicBool::new(false)));
    fx.root
        .update(&mut fx.cx, |root, cx| root.set_host(host, cx));
    fx.cx.update_window(fx.window, |_, window, cx| {
        window.dispatch_action(Box::new(ui::OpenSpace), cx);
    })?;
    let spaces = |fx: &Fx| fx.read(|root, cx| root.space_page().map(|p| p.read(cx).spaces.clone()));
    fx.wait("the load error", |fx| spaces(fx) == Some(Spaces::Failed))?;
    fx.capture_evidence("CGX_SPACE_EVIDENCE", "after-rail-space-error")?;
    let page = fx.read(|root, _| root.space_page().cloned()).unwrap();
    fx.cx.update(|cx| page.update(cx, |_, cx| cx.emit(Retry)));
    fx.wait("the empty list", |fx| {
        spaces(fx) == Some(Spaces::Ready(Vec::new()))
    })?;
    Ok(())
}

/// Fails the first `/pages` read, then answers an empty page list.
struct PagesFlakyHost(AtomicBool);

impl Host for PagesFlakyHost {
    fn fetch(&self, request: &Request) -> Result<Value> {
        let Request::Http(http) = request else {
            bail!("unexpected local request");
        };
        ensure!(
            http["url"]
                .as_str()
                .is_some_and(|url| url.starts_with("/pages?")),
            "unexpected {http}"
        );
        if !self.0.swap(true, Ordering::SeqCst) {
            return Ok(
                json!({"value": {"responseType": "error", "status": 500, "error": "Server Error"}}),
            );
        }
        Ok(json!({"status": 200, "body": r#"{"items":[],"next_cursor":null}"#}))
    }
}

#[test]
fn rail_space_pages_error_retries_to_empty_state() -> Result<()> {
    let mut fx = Fx::new()?;
    let host = Arc::new(PagesFlakyHost(AtomicBool::new(false)));
    fx.root
        .update(&mut fx.cx, |root, cx| root.set_host(host, cx));
    fx.cx.update_window(fx.window, |_, window, cx| {
        window.dispatch_action(Box::new(ui::OpenSpace), cx);
    })?;
    let pages = |fx: &Fx| fx.read(|root, cx| root.space_page().map(|p| p.read(cx).pages.clone()));
    fx.wait("the pages load error", |fx| {
        pages(fx) == Some(Pages::Failed)
    })?;
    let page = fx.read(|root, _| root.space_page().cloned()).unwrap();
    fx.cx
        .update(|cx| page.update(cx, |_, cx| cx.emit(PageRetry)));
    fx.wait("the empty page list", |fx| {
        pages(fx) == Some(Pages::Ready(Vec::new()))
    })?;
    Ok(())
}
