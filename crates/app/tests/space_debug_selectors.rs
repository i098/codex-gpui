use crate::common;

use anyhow::{Context as _, Result, bail, ensure};
use app::host::{Host, Request};
use common::Fx;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use ui::screens::space::{
    document::{BlockEntry, Content, Document, Edit, EditorUi, Overlay, visualizations},
    library::{Items, Tab},
};

#[derive(Default)]
struct Backend {
    favorited: Mutex<bool>,
}

impl Host for Backend {
    fn fetch(&self, request: &Request) -> Result<Value> {
        let Request::Http(http) = request else {
            bail!("unexpected local request");
        };
        let method = http["method"].as_str().context("method")?;
        let url = http["url"].as_str().context("url")?;
        let (path, query) = url.split_once('?').unwrap_or((url, ""));
        let param = |key: &str| {
            url::form_urlencoded::parse(query.as_bytes())
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.into_owned())
        };
        let reply = match (method, path) {
            ("GET", "/spaces/v2") => json!({"items": [], "next_cursor": null}),
            ("GET", "/pages") => json!({"items": [], "next_cursor": null}),
            ("GET", "/files/library/nodes") => {
                let mut items = Vec::new();
                if param("parent_directory_id").is_none() {
                    items.push(json!({"id": "dir-1", "kind": "directory", "name": "Docs"}));
                    if param("include_files").as_deref() == Some("true") {
                        items.push(json!({
                            "id": "file-1",
                            "kind": "file",
                            "name": "note.txt",
                            "file_id": "f-file-1",
                            "parent_directory_id": null
                        }));
                    }
                }
                json!({"items": items, "cursor": null})
            }
            ("POST", "/files/library/favorites/status") => {
                let fav = *self.favorited.lock().unwrap();
                json!({
                    "items": [{
                        "target_ref": {"library_file_id": "file-1"},
                        "availability": "available",
                        "favorite": fav.then(|| json!({"favorite_id": "fav-1"}))
                    }]
                })
            }
            ("POST", "/files/library/favorites") => {
                *self.favorited.lock().unwrap() = true;
                json!({"favorite_id": "fav-1"})
            }
            ("GET", "/files/library/favorites") => json!({"items": [], "cursor": null}),
            ("POST", "/files/library") => json!({"items": [], "cursor": null}),
            _ => bail!("unexpected {method} {url}"),
        };
        Ok(json!({"status": 200, "body": reply.to_string()}))
    }
}

fn require_selectors(fx: &mut Fx, selectors: &[&str]) -> Result<()> {
    for selector in selectors {
        ensure!(
            fx.cx.debug_bounds(fx.window, selector)?.is_some(),
            "missing debug_selector {selector}"
        );
    }
    Ok(())
}

fn drain_edits(rx: &async_channel::Receiver<Edit>) -> Vec<Edit> {
    let mut out = Vec::new();
    while let Ok(edit) = rx.try_recv() {
        out.push(edit);
    }
    out
}

#[test]
fn library_controls_are_targetable_by_debug_selector() -> Result<()> {
    let mut fx = Fx::new()?;
    let backend = Arc::new(Backend::default());
    fx.root
        .update(&mut fx.cx, |root, cx| root.set_host(backend.clone(), cx));
    fx.action(Box::new(ui::OpenSpace))?;
    fx.cx.run_until_parked();

    fx.click_id("space-files")?;
    fx.wait("library ready", |fx| {
        fx.read(|root, cx| {
            matches!(
                root.space_page()
                    .and_then(|p| p.read(cx).library.as_ref().map(|l| &l.items)),
                Some(Items::Ready(nodes)) if nodes.len() == 2
            )
        })
    })?;
    require_selectors(
        &mut fx,
        &[
            "library-search",
            "library-filter",
            "library-tabs",
            "library-list",
            "library-row-dir-1",
            "library-row-file-1",
            "library-check-0",
            "library-row-menu-1",
            "library-crumb-0",
            "library-tab-All",
            "library-tab-Suggested",
            "library-tab-Images",
            "library-tab-Folders",
            "library-tab-Favorites",
            "library-trash",
        ],
    )?;

    fx.click_id("library-filter")?;
    fx.advance(ui::motion::BASIC)?;
    require_selectors(&mut fx, &["library-filter-menu"])?;
    fx.click_id("library-filter")?;
    fx.advance(ui::motion::BASIC)?;

    fx.click_id("library-check-0")?;
    fx.advance(ui::motion::BASIC)?;
    require_selectors(&mut fx, &["library-selection-bar"])?;
    fx.click_id("library-check-0")?;
    fx.advance(ui::motion::BASIC)?;

    fx.click_id("library-row-menu-1")?;
    fx.advance(ui::motion::BASIC)?;
    require_selectors(&mut fx, &["library-actions-menu", "library-menu-favorite"])?;
    fx.click_id("library-menu-favorite")?;
    fx.advance(ui::motion::BASIC)?;
    fx.wait("file favorited", |_| *backend.favorited.lock().unwrap())?;

    fx.click_id("library-tab-Folders")?;
    fx.wait("folders tab", |fx| {
        fx.read(|root, cx| {
            root.space_page()
                .and_then(|p| p.read(cx).library.as_ref().map(|l| l.tab))
                == Some(Tab::Folders)
        })
    })?;

    fx.click_id("library-trash")?;
    fx.wait("trash view", |fx| {
        fx.read(|root, cx| {
            root.space_page()
                .and_then(|p| p.read(cx).library.as_ref().map(|l| l.trash))
                == Some(true)
        })
    })?;
    require_selectors(&mut fx, &["library-empty-trash", "library-crumb-1"])?;

    fx.click_id("library-crumb-1")?;
    fx.wait("library root", |fx| {
        fx.read(|root, cx| {
            root.space_page()
                .and_then(|p| p.read(cx).library.as_ref())
                .is_some_and(|l| {
                    !l.trash
                        && l.path.is_empty()
                        && matches!(&l.items, Items::Ready(nodes) if !nodes.is_empty())
                })
        })
    })?;

    fx.click_id("library-row-dir-1")?;
    fx.wait("folder opened", |fx| {
        fx.read(|root, cx| {
            root.space_page()
                .and_then(|p| p.read(cx).library.as_ref().map(|l| l.path.clone()))
                == Some(vec![("dir-1".into(), "Docs".into())])
        })
    })?;

    fx.click_id("library-crumb-0")?;
    fx.wait("library closed", |fx| {
        fx.read(|root, cx| {
            root.space_page()
                .is_some_and(|p| p.read(cx).library.is_none())
        })
    })?;

    Ok(())
}

#[test]
fn document_and_visualization_controls_are_targetable_by_debug_selector() -> Result<()> {
    let mut fx = Fx::new()?;
    let backend = Arc::new(Backend::default());
    fx.root
        .update(&mut fx.cx, |root, cx| root.set_host(backend, cx));
    fx.action(Box::new(ui::OpenSpace))?;
    let page = fx
        .read(|root, _| root.space_page().cloned())
        .context("space page")?;
    let (edit_tx, edit_rx) = async_channel::unbounded();

    fx.cx.update(|cx| {
        page.update(cx, |p, cx| {
            p.document = Some(Document {
                id: "doc-1".into(),
                title: "Welcome".into(),
                content: Content::Ready {
                    title: "Welcome".into(),
                    blocks: vec![
                        BlockEntry {
                            id: "b1".into(),
                            markdown: "Hello world".into(),
                        },
                        BlockEntry {
                            id: "b2".into(),
                            markdown: concat!(
                                "![Savings growth calculator]",
                                "(visualize:page-asset:welcome-savings-v1)"
                            )
                            .into(),
                        },
                        BlockEntry {
                            id: "b3".into(),
                            markdown: concat!(
                                "![Solar system explorer]",
                                "(visualize:page-asset:welcome-solar-v1)"
                            )
                            .into(),
                        },
                        BlockEntry {
                            id: "b4".into(),
                            markdown: "![Mini Piano](visualize:page-asset:welcome-piano-v1)".into(),
                        },
                    ],
                    edit: Some(edit_tx.clone()),
                },
                ui: EditorUi::default(),
                visualizations: visualizations::State::default(),
            });
            cx.notify();
        });
    });
    fx.cx.run_until_parked();

    require_selectors(
        &mut fx,
        &[
            "document-space",
            "document-share",
            "document-template",
            "document-title-input",
            "page-formatting-toolbar",
            "fmt-bold",
            "fmt-italic",
            "fmt-h1",
            "fmt-bullet",
            "fmt-check",
            "toolbar-add-block",
            "page-block-b1",
            "viz-savings",
            "viz-solar",
            "viz-piano",
            "savings-rate-down",
            "savings-rate-up",
            "savings-monthly-down",
            "savings-monthly-up",
            "savings-years-down",
            "savings-years-up",
            "solar-planet-2",
            "piano-white-0",
            "piano-black-0",
        ],
    )?;

    fx.click_id("savings-rate-up")?;
    fx.click_id("savings-monthly-up")?;
    fx.click_id("savings-years-down")?;
    fx.click_id("solar-planet-2")?;
    fx.click_id("piano-white-0")?;
    let white_key = fx.read(|_, cx| {
        page.read(cx)
            .document
            .as_ref()
            .and_then(|d| d.visualizations.active_key)
    });
    ensure!(white_key == Some(0), "piano-white-0: {white_key:?}");

    fx.click_id("piano-black-0")?;
    let viz = fx
        .read(|_, cx| {
            page.read(cx)
                .document
                .as_ref()
                .map(|d| d.visualizations.clone())
        })
        .context("visualizations state")?;
    ensure!(viz.savings.annual_rate_pct == 6, "{viz:?}");
    ensure!(viz.savings.monthly_dollars == 600, "{viz:?}");
    ensure!(viz.savings.years == 5, "{viz:?}");
    ensure!(viz.selected_planet == Some(2), "{viz:?}");
    ensure!(viz.active_key == Some(8), "{viz:?}");

    fx.click_id("page-block-b1")?;
    require_selectors(
        &mut fx,
        &[
            "page-block-edit-b1",
            "block-down-b1",
            "block-add-after-b1",
            "block-delete-b1",
        ],
    )?;

    let assert_block_edit = |fx: &mut Fx, selector: &str, expected: &str| -> Result<()> {
        let edits = drain_edits(&edit_rx);
        let want = Edit::Block {
            id: "b1".into(),
            markdown: expected.into(),
        };
        ensure!(
            edits == vec![want],
            "unexpected {selector} edits: {edits:?}"
        );
        let markdown = fx.read(|_, cx| {
            let doc = page.read(cx).document.as_ref()?;
            let Content::Ready { blocks, .. } = &doc.content else {
                return None;
            };
            blocks
                .iter()
                .find(|b| b.id == "b1")
                .map(|b| b.markdown.clone())
        });
        ensure!(
            markdown.as_deref() == Some(expected),
            "{selector}: {markdown:?}"
        );
        Ok(())
    };

    for (selector, formatted) in [
        ("fmt-bold", "**Hello world**"),
        ("fmt-italic", "*Hello world*"),
        ("fmt-h1", "# Hello world"),
        ("fmt-bullet", "- Hello world"),
        ("fmt-check", "- [ ] Hello world"),
    ] {
        for expected in [formatted, "Hello world"] {
            fx.click_id(selector)?;
            fx.cx.run_until_parked();
            assert_block_edit(&mut fx, selector, expected)?;
        }
    }

    for (selector, expected) in [
        ("insert-block-Text", ""),
        ("insert-block-Heading", "## Heading"),
        ("insert-block-Bullet list", "- Item"),
        ("insert-block-Checklist", "- [ ] Task"),
        ("insert-block-Callout", "> [!CALLOUT] 💡\n> Note"),
        ("insert-block-Code block", "```\n\n```"),
        ("insert-block-Divider", "---"),
    ] {
        fx.cx.update(|cx| {
            page.update(cx, |p, cx| {
                p.set_document(
                    "doc-1",
                    Content::Ready {
                        title: "Welcome".into(),
                        blocks: vec![BlockEntry {
                            id: "b1".into(),
                            markdown: "/".into(),
                        }],
                        edit: Some(edit_tx.clone()),
                    },
                    cx,
                );
            });
        });
        fx.cx.run_until_parked();
        fx.click_id("toolbar-add-block")?;
        fx.advance(ui::motion::BASIC)?;
        require_selectors(&mut fx, &["page-insert-menu-panel", selector])?;
        fx.click_id(selector)?;
        fx.advance(ui::motion::BASIC)?;
        fx.cx.run_until_parked();
        assert_block_edit(&mut fx, selector, expected)?;
    }

    fx.click_id("toolbar-add-block")?;
    fx.advance(ui::motion::BASIC)?;
    require_selectors(&mut fx, &["page-insert-menu-panel", "insert-block-Heading"])?;
    fx.click_id("insert-block-Heading")?;
    fx.advance(ui::motion::BASIC)?;
    ensure!(
        edit_rx.try_recv()?
            == Edit::InsertBlock {
                after: Some("b1".into()),
                markdown: "## Heading".into(),
            }
    );

    fx.click_id("document-template")?;
    fx.advance(ui::motion::BASIC)?;
    require_selectors(
        &mut fx,
        &["page-template-menu-panel", "template-Meeting notes"],
    )?;
    fx.click_id("template-Meeting notes")?;
    fx.advance(ui::motion::BASIC)?;
    ensure!(matches!(edit_rx.try_recv()?, Edit::InsertTemplate { .. }));

    fx.cx.update(|cx| {
        page.update(cx, |p, cx| {
            p.set_document(
                "doc-1",
                Content::Ready {
                    title: "Empty".into(),
                    blocks: Vec::new(),
                    edit: Some(edit_tx),
                },
                cx,
            );
        });
    });
    fx.cx.run_until_parked();
    require_selectors(&mut fx, &["document-empty-add"])?;
    fx.click_id("document-empty-add")?;
    ensure!(
        edit_rx.try_recv()?
            == Edit::InsertBlock {
                after: None,
                markdown: String::new(),
            }
    );

    fx.click_id("document-share")?;
    fx.advance(ui::motion::BASIC)?;
    require_selectors(
        &mut fx,
        &[
            "page-share-popover",
            "share-invite-input",
            "share-invite-send",
            "share-copy-link",
            "share-close",
        ],
    )?;
    fx.click_id("share-invite-send")?;
    ensure!(fx.read(|_, cx| {
        page.read(cx)
            .document
            .as_ref()
            .is_some_and(|d| d.ui.share_error)
    }));

    fx.click_id("share-close")?;
    fx.advance(ui::motion::BASIC)?;
    ensure!(fx.read(|_, cx| {
        page.read(cx)
            .document
            .as_ref()
            .is_some_and(|d| d.ui.share_menu == Overlay::Closed)
    }));

    fx.click_id("document-space")?;
    ensure!(fx.read(|_, cx| page.read(cx).document.is_none()));

    Ok(())
}
