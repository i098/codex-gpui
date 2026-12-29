//! PANEL-20: the side panel's `New tab` button opens the `New tab` page, and a pick
//! replaces that tab with the tab it opens, as the original's `thread-side-panel-new-tab`.
use crate::common;

use anyhow::{Context as _, Result, bail, ensure};
use app::{Route, SidePanel};
use common::*;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use ui::screens::diff::panel::OpenFile;

#[test]
fn proxy() {
    proxy_child();
}

#[test]
fn new_tab_page_opens_a_picked_tab() -> Result<()> {
    common::skip_unless_macos!("new_tab");
    let mut fx = Fx::captured("dark", (1280., 832.), script(None, |_| {})?)?;
    fx.click(fx.at("home", "Add a subtract")?)?;
    fx.wait_thread(SUBTRACT)?;
    // The titlebar's `New tab` button, shown while no side panel is open.
    fx.click((1258., 22.))?;
    fx.wait("new tab", |fx| {
        fx.read(|r, _| r.side_tabs() == [SidePanel::NewTab])
    })?;
    let proof = Path::new(env!("CARGO_TARGET_TMPDIR"));
    fx.shot()?.save(proof.join("new-tab.png"))?;
    // `Browser` replaces the `New tab` tab.
    fx.click_id("new-tab-browser")?;
    fx.wait("browser tab", |fx| {
        fx.read(|r, _| matches!(r.side_tabs(), [SidePanel::Browser(_)]))
    })?;
    // The strip's `New tab` button opens the page after the other tabs.
    fx.click((928., 21.))?;
    fx.wait("strip new tab", |fx| {
        fx.read(|r, _| matches!(r.side_tabs(), [SidePanel::Browser(_), SidePanel::NewTab]))
    })?;
    // From a `File` tab, which draws no animation frames, open another `New tab`.
    fx.action(Box::new(OpenFile {
        path: concat!(env!("CARGO_MANIFEST_DIR"), "/tests/new_tab.rs").into(),
        line: None,
    }))?;
    fx.wait("file tab", |fx| {
        fx.read(|r, _| matches!(r.side_panel(), Some(SidePanel::File(_))))
    })?;
    // The strip's `New tab` button opens a fresh page in the existing `New tab` tab.
    fx.click((1183., 22.))?;
    fx.wait("new tab after file", |fx| {
        fx.read(|r, _| r.side_panel() == Some(SidePanel::NewTab))
    })?;
    // The page measures its width in paint: its first frames must already show the two columns
    // that clicks hit, not keep one column until something else redraws the window.
    let shot = fx.shot()?;
    fx.cx
        .update_window(fx.window, |_, window, _| window.refresh())?;
    assert!(
        shot == fx.shot()?,
        "the New tab page changed its columns on a redraw"
    );
    Ok(())
}

/// `Files` opens the workspace's `Open file` tab with its tree; a second `Files` selects
/// that tab, and a file picked in the tree replaces it.
#[test]
fn files_opens_the_workspace_tree_tab() -> Result<()> {
    let workspace = tempfile::tempdir()?;
    let root = workspace.path().to_string_lossy().into_owned();
    std::fs::create_dir(workspace.path().join("src"))?;
    std::fs::write(
        workspace.path().join("src/math.py"),
        "def add(a, b):\n    return a + b\n",
    )?;
    let script = script(None, |_| {})?
        .into_iter()
        // The recording also carries the canonical macOS form `/private{CWD}`.
        .map(|line| {
            let line = line.to_string().replace(&format!("/private{CWD}"), &root);
            serde_json::from_str(&line.replace(CWD, &root))
        })
        .collect::<serde_json::Result<Vec<_>>>()?;
    let mut fx = Fx::scripted(script)?;
    fx.action(Box::new(app::GoToRecentChat(1)))?;
    fx.wait_thread(SUBTRACT)?;
    // `CGX_FILES_TAB_EVIDENCE=<dir>` saves the page, the `Open file` tab and the picked file.
    let evidence = "CGX_FILES_TAB_EVIDENCE";
    let open_files = |fx: &mut Fx| -> Result<()> {
        fx.action(Box::new(ui::screens::diff::panel::OpenNewSideTab))?;
        // The page measures its width while painting and reflows between one and two
        // columns, so the row's center moves; its left edge does not.
        fx.advance(std::time::Duration::ZERO)?;
        fx.capture_evidence(evidence, "files-new-tab")?;
        let row = fx
            .cx
            .debug_bounds(fx.window, "new-tab-files")?
            .context("no Files row")?;
        fx.click((f32::from(row.origin.x) + 20., f32::from(row.center().y)))
    };
    open_files(&mut fx)?;
    fx.wait("the workspace tree", |fx| {
        fx.read(|r, cx| {
            r.file_view().is_some_and(|file| {
                let file = file.read(cx);
                file.path.is_empty() && file.visible_file_paths().any(|path| path == "src")
            })
        })
    })?;
    let tabs = fx.read(|r, _| r.side_tabs().to_vec());
    let [SidePanel::File(browser)] = tabs[..] else {
        anyhow::bail!("tabs after Files: {tabs:?}");
    };
    fx.capture_evidence(evidence, "files-open-file")?;
    open_files(&mut fx)?;
    assert_eq!(fx.read(|r, _| r.side_tabs().to_vec()), tabs);
    let tree = fx.read(|r, _| r.file_view().cloned()).unwrap();
    tree.update(&mut fx.cx, |_, cx| {
        cx.emit(ui::screens::diff::panel::FileTreeRequest::Open(
            "src/math.py".into(),
        ));
    });
    fx.wait("the picked file", |fx| {
        fx.read(|r, cx| {
            r.file_view()
                .is_some_and(|file| file.read(cx).contents.as_ref().is_some_and(Result::is_ok))
        })
    })?;
    let tabs = fx.read(|r, _| r.side_tabs().to_vec());
    assert!(
        matches!(tabs[..], [SidePanel::File(key)] if key != browser),
        "{tabs:?}"
    );
    let path = fx.read(|r, cx| r.file_view().unwrap().read(cx).path.clone());
    assert!(path.ends_with("src/math.py"), "{path}");
    assert!(fx.read(|r, cx| r.file_view().unwrap().read(cx).file_tree_open()));
    fx.capture_evidence(evidence, "files-picked")?;
    Ok(())
}

struct NewPageHost {
    pages_gate: bool,
    bootstrap_calls: AtomicUsize,
    page_posts: Mutex<Vec<Value>>,
    post_status: u16,
    post_entered: Option<mpsc::Sender<()>>,
    post_release: Option<Mutex<mpsc::Receiver<()>>>,
}

impl NewPageHost {
    fn new(pages_gate: bool, post_status: u16) -> Arc<Self> {
        Arc::new(Self {
            pages_gate,
            bootstrap_calls: AtomicUsize::new(0),
            page_posts: Mutex::new(Vec::new()),
            post_status,
            post_entered: None,
            post_release: None,
        })
    }
}

impl app::host::Host for NewPageHost {
    fn fetch(&self, request: &app::host::Request) -> Result<Value> {
        let app::host::Request::Http(http) = request else {
            return Ok(json!({"status": 404, "body": "{}"}));
        };
        let url = http["url"].as_str().unwrap_or_default();
        if url == "/wham/statsig/bootstrap" {
            self.bootstrap_calls.fetch_add(1, Ordering::SeqCst);
            let gates = json!({"2200939124": {"value": self.pages_gate}});
            let body = json!({"statsigPayload": json!({"feature_gates": gates}).to_string()});
            return Ok(json!({"status": 200, "body": body.to_string()}));
        }
        if http["method"] == "POST" && url == "/pages" {
            self.page_posts.lock().unwrap().push(http.clone());
            if let Some(entered) = &self.post_entered {
                let _ = entered.send(());
            }
            if let Some(release) = &self.post_release {
                let _ = release.lock().unwrap().recv();
            }
            let body = if self.post_status == 200 {
                r#"{"metadata":{"page_id":"new-page-1","document_type":"page"}}"#
            } else {
                r#"{"error":"failed"}"#
            };
            return Ok(json!({"status": self.post_status, "body": body}));
        }
        if url.starts_with("/pages?") || url.starts_with("/spaces/v2?") {
            return Ok(json!({"status": 200, "body": r#"{"items":[],"next_cursor":null}"#}));
        }
        if url.starts_with("/pages/") && url.ends_with("/realtime-token") {
            return Ok(json!({"status": 500, "body": "{}"}));
        }
        bail!("unexpected {http}")
    }

    fn identity(&self) -> Option<app::host::Identity> {
        Some(app::host::Identity {
            account_id: "00000000-0000-4000-8000-000000000000".into(),
            user_id: "user-000000000000000000000000".into(),
            device_id: "new-page-fixture".into(),
        })
    }

    fn projects(&self) -> Result<Vec<ui::screens::sidebar::Project>> {
        Ok(Vec::new())
    }
}

fn new_page_fx(host: Arc<NewPageHost>) -> Result<Fx> {
    let mut fx = Fx::scripted(script(None, |_| {})?)?;
    fx.root
        .update(&mut fx.cx, |root, cx| root.set_host(host, cx));
    fx.action(Box::new(app::GoToRecentChat(1)))?;
    fx.wait_thread(SUBTRACT)?;
    Ok(fx)
}

fn open_new_page_tab(fx: &mut Fx) -> Result<()> {
    fx.action(Box::new(ui::screens::diff::panel::OpenNewSideTab))?;
    fx.advance(Duration::ZERO)
}

fn click_left(fx: &mut Fx, id: &str) -> Result<()> {
    let row = fx.require_bounds_id(id)?;
    fx.click((f32::from(row.origin.x) + 20., f32::from(row.center().y)))
}

#[test]
fn new_page_is_hidden_when_pages_gate_is_off() -> Result<()> {
    let host = NewPageHost::new(false, 200);
    let mut fx = new_page_fx(host.clone())?;
    open_new_page_tab(&mut fx)?;
    fx.wait("pages bootstrap", |_| {
        host.bootstrap_calls.load(Ordering::SeqCst) > 0
    })?;
    fx.advance(Duration::ZERO)?;
    fx.advance(Duration::ZERO)?;
    ensure!(fx.visible_id("new-tab-browser"));
    ensure!(!fx.visible_id("new-tab-new-page"));
    Ok(())
}

#[test]
fn new_page_is_shown_when_gate_is_on_and_posts_exact_body() -> Result<()> {
    let host = NewPageHost::new(true, 200);
    let mut fx = new_page_fx(host.clone())?;
    open_new_page_tab(&mut fx)?;
    fx.wait("New page entry", |fx| {
        fx.advance(Duration::ZERO).is_ok() && fx.visible_id("new-tab-new-page")
    })?;
    click_left(&mut fx, "new-tab-new-page")?;
    fx.wait("created Space page", |fx| {
        fx.route() == Route::Space
            && !fx.read(|r, _| r.side_tabs().contains(&SidePanel::NewTab))
            && host.page_posts.lock().unwrap().len() == 1
    })?;
    let posts = host.page_posts.lock().unwrap();
    ensure!(posts.len() == 1, "expected one POST /pages, got {posts:?}");
    let request = &posts[0];
    ensure!(request["method"] == "POST");
    ensure!(request["url"] == "/pages");
    ensure!(request["headers"]["Content-Type"] == "application/json");
    let body: Value = serde_json::from_str(request["body"].as_str().context("POST /pages body")?)?;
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
    let opened = fx.read(|r, cx| {
        r.space_page()
            .and_then(|page| page.read(cx).document.as_ref().map(|doc| doc.id.clone()))
    });
    ensure!(opened.as_deref() == Some("new-page-1"), "opened {opened:?}");
    Ok(())
}

#[test]
fn new_page_double_click_creates_only_one_page() -> Result<()> {
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let host = Arc::new(NewPageHost {
        pages_gate: true,
        bootstrap_calls: AtomicUsize::new(0),
        page_posts: Mutex::new(Vec::new()),
        post_status: 200,
        post_entered: Some(entered_tx),
        post_release: Some(Mutex::new(release_rx)),
    });
    let mut fx = new_page_fx(host.clone())?;
    open_new_page_tab(&mut fx)?;
    fx.wait("New page entry", |fx| {
        fx.advance(Duration::ZERO).is_ok() && fx.visible_id("new-tab-new-page")
    })?;
    click_left(&mut fx, "new-tab-new-page")?;
    entered_rx
        .recv_timeout(Duration::from_secs(30))
        .context("first POST /pages never started")?;

    open_new_page_tab(&mut fx)?;
    fx.wait("second New page entry", |fx| {
        fx.advance(Duration::ZERO).is_ok() && fx.visible_id("new-tab-new-page")
    })?;
    click_left(&mut fx, "new-tab-new-page")?;
    fx.cx.run_until_parked();
    let _ = release_tx.send(());

    fx.wait("created Space page", |fx| fx.route() == Route::Space)?;
    fx.cx.run_until_parked();
    ensure!(
        host.page_posts.lock().unwrap().len() == 1,
        "expected one POST /pages"
    );
    Ok(())
}

#[test]
fn new_page_shows_error_toast_on_failure() -> Result<()> {
    let host = NewPageHost::new(true, 500);
    let mut fx = new_page_fx(host.clone())?;
    open_new_page_tab(&mut fx)?;
    fx.wait("New page entry", |fx| {
        fx.advance(Duration::ZERO).is_ok() && fx.visible_id("new-tab-new-page")
    })?;
    click_left(&mut fx, "new-tab-new-page")?;
    fx.wait("Could not create page toast", |fx| {
        fx.read(|r, cx| r.toasts(cx).iter().any(|t| t == "Could not create page"))
    })?;
    ensure!(fx.route() == Route::Thread(SUBTRACT.into()));
    ensure!(host.page_posts.lock().unwrap().len() == 1);

    open_new_page_tab(&mut fx)?;
    fx.wait("New page retry entry", |fx| {
        fx.advance(Duration::ZERO).is_ok() && fx.visible_id("new-tab-new-page")
    })?;
    click_left(&mut fx, "new-tab-new-page")?;
    fx.wait("second failed POST /pages", |_| {
        host.page_posts.lock().unwrap().len() == 2
    })?;
    Ok(())
}
