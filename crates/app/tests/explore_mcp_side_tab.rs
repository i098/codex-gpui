#[path = "common/mod.rs"]
mod common;

use anyhow::{Context as _, Result, ensure};
use app::host::{Host, Identity, LocalHost, Request};
use common::{Fx, SUBTRACT};
use serde_json::{Value, json};
use std::sync::Arc;
#[cfg(target_os = "macos")]
use {
    app::{Route, SidePanel},
    std::path::Path,
    std::time::Duration,
    ui::screens::diff::panel::CloseSideTab,
};

#[cfg(target_os = "macos")]
const RAIL_EXPLORE: (f32, f32) = (26., 246.);

#[test]
fn proxy() {
    common::proxy_child();
}

struct ScopedHost {
    local: LocalHost,
    identity: Identity,
}

impl Host for ScopedHost {
    fn fetch(&self, request: &Request) -> Result<Value> {
        self.local.fetch(request)
    }

    fn identity(&self) -> Option<Identity> {
        Some(self.identity.clone())
    }
}

fn fixture(line: &mut Value) {
    if line["dir"] == "recv"
        && line.pointer("/msg/result/data/0/name") == Some(&json!("codex_apps"))
    {
        line["msg"]["result"] = json!({
            "data": [
                {
                    "name": "linear",
                    "pluginId": null,
                    "toolsError": null,
                    "tools": {
                        "open": {
                            "name": "open",
                            "title": "Linear",
                            "inputSchema": {"type": "object"},
                            "_meta": {
                                "ui": {"resourceUri": "ui://linear/app"},
                                "openai/ui": {"entrypoints": [{"type": "global"}]}
                            }
                        }
                    }
                },
                {
                    "name": "codex_apps",
                    "pluginId": null,
                    "toolsError": null,
                    "tools": {
                        "notes.open": {
                            "name": "notes.open",
                            "title": "Notes",
                            "inputSchema": {"type": "object"},
                            "_meta": {
                                "connector_id": "connector_notes",
                                "ui": {"resourceUri": "ui://notes/app"},
                                "openai/ui": {"entrypoints": [{"type": "global"}]}
                            }
                        },
                        "calendar.open": {
                            "name": "calendar.open",
                            "title": "Calendar",
                            "inputSchema": {"type": "object"},
                            "_meta": {
                                "connector_id": "connector_calendar",
                                "ui": {"resourceUri": "ui://calendar/app"},
                                "openai/ui": {"entrypoints": [{"type": "global"}]}
                            }
                        }
                    }
                }
            ],
            "nextCursor": null
        });
    }
    let call_notes = || {
        json!({
            "type": "mcpToolCall",
            "id": "call-notes",
            "server": "codex_apps",
            "tool": "notes.open",
            "status": "completed",
            "arguments": {},
            "result": {},
            "error": null,
            "appContext": {
                "resourceUri": "ui://notes/app",
                "connectorId": "connector_notes",
                "title": "Notes"
            }
        })
    };
    if line["dir"] == "recv"
        && line["msg"]["result"]["thread"]["id"] == SUBTRACT
        && let Some(items) = line
            .pointer_mut("/msg/result/thread/turns/0/items")
            .and_then(Value::as_array_mut)
    {
        items.push(call_notes());
    }
    if line["dir"] == "recv"
        && line["msg"]["id"] == 34
        && let Some(items) = line
            .pointer_mut("/msg/result/data/0/items")
            .and_then(Value::as_array_mut)
    {
        items.push(call_notes());
    }
}

fn destination_by_label(fx: &Fx, label: &str) -> Result<(usize, ui::McpDestination)> {
    fx.shell(|shell| {
        shell
            .mcp_destinations
            .iter()
            .enumerate()
            .find(|(_, entry)| entry.label.as_ref() == label)
            .map(|(index, entry)| (index, entry.clone()))
    })
    .with_context(|| format!("missing connected app {label}"))
}

#[cfg(target_os = "macos")]
fn click_connected_app(fx: &mut Fx, label: &str, capture_name: Option<&str>) -> Result<()> {
    let (index, _) = destination_by_label(fx, label)?;
    fx.click(RAIL_EXPLORE)?;
    fx.advance(Duration::from_millis(300))?;
    ensure!(fx.shell(|s| s.explore_menu), "Explore menu did not open");
    if let (Some(name), Some(directory)) =
        (capture_name, std::env::var_os("CGX_EXPLORE_MCP_EVIDENCE"))
    {
        std::fs::create_dir_all(&directory)?;
        fx.shot()?
            .save(Path::new(&directory).join(format!("{name}.png")))?;
    }
    fx.click_id(&format!("explore-mcp-{index}"))?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn resource_reads(fx: &mut Fx) -> Result<Vec<Value>> {
    Ok(fx
        .sent()?
        .into_iter()
        .filter(|message| message["method"] == "mcpServer/resource/read")
        .collect())
}

#[test]
fn explore_connected_apps_open_and_reuse_mcp_side_tabs() -> Result<()> {
    let home = tempfile::tempdir()?;
    std::fs::write(
        home.path().join(".codex-global-state.json"),
        json!({"electron-persisted-atom-state": {}}).to_string(),
    )?;
    let host = Arc::new(ScopedHost {
        local: LocalHost::new(home.path()),
        identity: Identity {
            account_id: "account-a".into(),
            user_id: "user-a".into(),
            device_id: "test".into(),
        },
    });
    let mut script = common::script(None, fixture)?;
    let account = script
        .iter()
        .find(|line| line["msg"]["result"]["account"].is_object())
        .context("recorded account")?["msg"]["result"]
        .clone();
    let mcp = script
        .iter()
        .find(|line| line.pointer("/msg/result/data/0/name") == Some(&json!("linear")))
        .context("fixture MCP catalog")?["msg"]["result"]
        .clone();
    for _ in 0..8 {
        script.extend(common::exchange("account/read", account.clone()));
        script.extend(common::exchange("mcpServerStatus/list", mcp.clone()));
    }
    script.extend(common::exchange(
        "mcpServer/resource/read",
        json!({
            "originCallId": "call-notes",
            "contents": [{
                "uri": "ui://notes/app",
                "mimeType": "text/html;profile=mcp-app",
                "text": "<p>Notes</p>"
            }]
        }),
    ));
    script.extend(common::exchange(
        "mcpServer/resource/read",
        json!({
            "contents": [{
                "uri": "ui://linear/app",
                "mimeType": "text/html;profile=mcp-app",
                "text": "<p>Linear</p>"
            }]
        }),
    ));
    script.extend(common::exchange(
        "mcpServer/resource/read",
        json!({
            "contents": [{
                "uri": "ui://calendar/app",
                "mimeType": "text/html;profile=mcp-app",
                "text": "<p>Calendar</p>"
            }]
        }),
    ));

    let mut fx = Fx::captured("dark", (1280., 832.), script)?;
    fx.root
        .update(&mut fx.cx, |root, cx| root.set_host(host, cx));
    fx.wait("connected apps listed", |fx| {
        fx.shell(|shell| shell.mcp_destinations.len() == 3)
    })?;

    let (_, linear) = destination_by_label(&fx, "Linear")?;
    ensure!(linear.unread, "Linear starts unread");
    fx.action(Box::new(ui::OpenMcpDestination(linear)))?;
    let (_, linear_after_home) = destination_by_label(&fx, "Linear")?;
    ensure!(!linear_after_home.unread, "Linear marked seen on Home");
    ensure!(
        fx.read(|root, _| root.side_panel().is_none()),
        "Home must not open a side tab"
    );
    #[cfg(target_os = "macos")]
    ensure!(
        fx.read(|root, cx| root
            .toasts(cx)
            .iter()
            .any(|title| title.as_ref() == "Open a thread to launch connected apps")),
        "Home must explain that a thread is required"
    );

    #[cfg(target_os = "macos")]
    {
        fx.keys("cmd-2")?;
        fx.wait_thread(SUBTRACT)?;
        fx.advance(Duration::ZERO)?;
        fx.wait("inline Notes widget resource read", |fx| {
            resource_reads(fx).is_ok_and(|reads| {
                reads.len() == 1
                    && reads[0]["params"]["uri"] == "ui://notes/app"
                    && reads[0]["params"]["originCallId"] == "call-notes"
            })
        })?;

        click_connected_app(&mut fx, "Linear", Some("explore-menu"))?;
        ensure!(
            fx.route() == Route::Thread(SUBTRACT.into()),
            "clicking Linear must keep the active thread open: {:?}",
            fx.route()
        );
        fx.wait("Linear side tab opened", |fx| {
            fx.read(|root, cx| {
                let Some(SidePanel::McpApp(key)) = root.side_panel() else {
                    return false;
                };
                root.thread()
                    .and_then(|thread| thread.read(cx).mcp_app_title(key))
                    .is_some_and(|title| title.as_ref() == "Linear")
            })
        })?;
        let Some(SidePanel::McpApp(linear_key)) = fx.read(|root, _| root.side_panel()) else {
            anyhow::bail!("Linear side tab missing");
        };
        fx.wait("Linear resource read", |fx| {
            resource_reads(fx).is_ok_and(|reads| reads.len() == 2)
        })?;
        fx.advance(Duration::ZERO)?;
        if let Some(directory) = std::env::var_os("CGX_EXPLORE_MCP_EVIDENCE") {
            std::fs::create_dir_all(&directory)?;
            fx.shot()?
                .save(Path::new(&directory).join("linear-side-tab.png"))?;
        }
        let reads = resource_reads(&mut fx)?;
        ensure!(
            reads[1]["params"]
                == json!({
                    "threadId": SUBTRACT,
                    "server": "linear",
                    "uri": "ui://linear/app",
                    "connectorId": null,
                    "originCallId": null,
                }),
            "unexpected Linear resource read: {:?}",
            reads[1]["params"]
        );

        click_connected_app(&mut fx, "Linear", None)?;
        ensure!(
            fx.read(
                |root, _| root.side_panel() == Some(SidePanel::McpApp(linear_key))
                    && root.side_tabs() == [SidePanel::McpApp(linear_key)]
            ),
            "repeated Linear click must reuse the open tab"
        );
        ensure!(
            resource_reads(&mut fx)?.len() == 2,
            "repeated Linear click must not reread the resource"
        );

        fx.action(Box::new(CloseSideTab(0)))?;
        fx.wait("Linear side tab closed", |fx| {
            fx.read(|root, _| root.side_tabs().is_empty())
        })?;
        click_connected_app(&mut fx, "Linear", None)?;
        ensure!(
            fx.read(
                |root, _| root.side_panel() == Some(SidePanel::McpApp(linear_key))
                    && root.side_tabs() == [SidePanel::McpApp(linear_key)]
            ),
            "reopening Linear must reuse the mounted widget"
        );
        ensure!(
            resource_reads(&mut fx)?.len() == 2,
            "reopening Linear must not reread the resource"
        );

        click_connected_app(&mut fx, "Notes", None)?;
        fx.wait("Notes side tab opened", |fx| {
            fx.read(|root, cx| {
                let Some(SidePanel::McpApp(key)) = root.side_panel() else {
                    return false;
                };
                root.thread()
                    .and_then(|thread| thread.read(cx).mcp_app_title(key))
                    .is_some_and(|title| title.as_ref() == "Notes")
            })
        })?;
        ensure!(
            fx.read(|root, _| root.side_tabs().len() == 2),
            "Notes must open beside Linear by reusing its inline widget"
        );
        ensure!(
            resource_reads(&mut fx)?.len() == 2,
            "Notes click must reuse the inline widget without rereading"
        );

        click_connected_app(&mut fx, "Calendar", None)?;
        fx.wait("Calendar side tab opened", |fx| {
            fx.read(|root, cx| {
                let Some(SidePanel::McpApp(key)) = root.side_panel() else {
                    return false;
                };
                root.thread()
                    .and_then(|thread| thread.read(cx).mcp_app_title(key))
                    .is_some_and(|title| title.as_ref() == "Calendar")
            })
        })?;
        ensure!(
            fx.read(|root, _| root.side_tabs().len() == 3),
            "Calendar must open beside Linear and Notes"
        );
        fx.wait("Calendar resource read", |fx| {
            resource_reads(fx).is_ok_and(|reads| reads.len() == 3)
        })?;
        let reads = resource_reads(&mut fx)?;
        ensure!(
            reads[2]["params"]
                == json!({
                    "threadId": SUBTRACT,
                    "server": "codex_apps",
                    "uri": "ui://calendar/app",
                    "connectorId": "connector_calendar",
                    "originCallId": null,
                }),
            "unexpected Calendar resource read: {:?}",
            reads[2]["params"]
        );
    }

    Ok(())
}
