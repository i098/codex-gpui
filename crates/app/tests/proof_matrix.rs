use crate::common;

use anyhow::{Context as _, Result, ensure};
use app::{Route, SidePanel};
use common::{Fx, RAIL_SCHEDULED, ROOT, SUBTRACT};
use image::RgbaImage;
use serde_json::Value;
use std::{env, fmt::Write as _, fs, path::Path};
use ui::screens::mobile::{GetStarted, SetupStep};

#[test]
#[ignore = "run through tools/parity/proof.py on macOS"]
fn capture_cell() -> Result<()> {
    ensure!(cfg!(target_os = "macos"), "proof capture requires macOS");
    let surface = env::var("CGX_PROOF_SURFACE")?;
    let state = env::var("CGX_PROOF_STATE")?;
    let theme = match env::var("CGX_PROOF_THEME")?.as_str() {
        "dark" => "dark",
        "light" => "light",
        _ => anyhow::bail!("invalid theme"),
    };
    let width: u32 = env::var("CGX_PROOF_WIDTH")?.parse()?;
    let height: u32 = env::var("CGX_PROOF_HEIGHT")?.parse()?;
    let output = env::var("CGX_PROOF_OUT")?;
    let output = Path::new(&output);
    let mut lines = common::script(None, |_| {})?;
    if (surface.as_str(), state.as_str()) == ("thread", "code") {
        let rec: Value =
            serde_json::from_str(include_str!("../../../refs/interactions/s008.json"))?;
        patch_code_answer(
            &mut lines,
            &rec["fixture"]["itemId"],
            &rec["fixture"]["source"],
        );
    }
    if surface == "automations" {
        // Installing the recorded Scheduled host reads the account and MCP catalog again.
        for method in ["account/read", "mcpServerStatus/list"] {
            let result = recorded_result(&lines, method)?;
            lines.extend(common::exchange(method, result));
        }
    }
    if (surface.as_str(), state.as_str()) == ("thread", "approval") {
        let rec: Value =
            serde_json::from_str(include_str!("../../../refs/interactions/s015.json"))?;
        insert_approval_after_turns_page(
            &mut lines,
            rec["steps"][8]["message"]["request"].clone(),
        )?;
    }
    let mut fx = Fx::open(theme, (width as f32, height as f32), lines)?;
    // A host fixture's storage must outlive the capture.
    let home = tempfile::tempdir()?;
    let screen = match (surface.as_str(), state.as_str()) {
        ("home" | "sidebar", "rest") => {
            ensure!(fx.route() == Route::Home);
            // The rail's Explore marker follows an asynchronous catalog read; the original
            // captures it. Hosts that never serve the catalog (Automations) skip this wait.
            fx.wait("navigation destinations", |fx| {
                fx.shell(|shell| shell.unread_destinations.is_some())
            })?;
            "home"
        }
        ("thread", "rest") => {
            fx.click(fx.at("home", "Add a subtract")?)?;
            fx.wait_thread(SUBTRACT)?;
            "thread"
        }
        ("thread", "approval") => {
            fx.click(fx.at("home", "Add a subtract")?)?;
            fx.wait_thread(SUBTRACT)?;
            let composer = fx.composer();
            fx.wait("the approval card", |fx| {
                fx.read(|_, cx| composer.read(cx).approval().is_some())
            })?;
            fx.hover((width as f32 * 0.6, 6.))?;
            "thread-approval"
        }
        ("thread", "worked" | "tools") => {
            fx.click(fx.at("home", "Add a subtract")?)?;
            fx.wait_thread(SUBTRACT)?;
            // Each disclosure animates open (motion::RELAXED); the original shoots at rest.
            fx.click(fx.at("thread", "Worked for")?)?;
            fx.advance(std::time::Duration::from_millis(400))?;
            let screen = if state == "tools" {
                let (x, y) = fx.at("thread-worked", "Edited a file, read files, ran commands")?;
                fx.click((x + (width as f32 - 1280.) / 2., y))?;
                fx.advance(std::time::Duration::from_millis(400))?;
                "thread-tools"
            } else {
                "thread-worked"
            };
            // The original parks the pointer on the empty titlebar centre.
            fx.hover((width as f32 * 0.6, 6.))?;
            screen
        }
        ("thread", "code") => {
            fx.click(fx.at("home", "Change the greeting")?)?;
            fx.wait_thread(common::GREETING)?;
            fx.hover((width as f32 * 0.6, 6.))?;
            "thread-code"
        }
        ("composer", "rest") => {
            fx.wait("navigation destinations", |fx| {
                fx.shell(|shell| shell.unread_destinations.is_some())
            })?;
            "composer-rest"
        }
        ("composer", "typed") => {
            fx.wait("navigation destinations", |fx| {
                fx.shell(|shell| shell.unread_destinations.is_some())
            })?;
            fx.type_text("Refactor src/math.py")?;
            ensure!(fx.composer_text()? == "Refactor src/math.py");
            "composer-typed"
        }
        ("terminal", "rest") => {
            open_terminal(&mut fx)?;
            "terminal"
        }
        ("settings", "configuration") => {
            fx.keys("cmd-,")?;
            fx.click(fx.settings_nav("Configuration")?)?;
            ensure!(fx.route() == Route::Settings);
            "settings"
        }
        ("mobile", "get-started") => {
            open_mobile(&mut fx)?;
            ensure!(mobile_step(&fx) == SetupStep::Initial);
            "mobile"
        }
        ("mobile", "continuation") => {
            open_mobile(&mut fx)?;
            // `common::ActivityFixtureHost` answers both MFA reads, as the original's server.
            fx.action(Box::new(GetStarted))?;
            fx.cx.run_until_parked();
            ensure!(mobile_step(&fx) == SetupStep::AllowHost);
            "mobile-continuation"
        }
        ("diff", "rest" | "menu") => {
            fx.click(fx.at("home", "Add a subtract")?)?;
            fx.wait_thread(SUBTRACT)?;
            let (x, y) = fx.at("thread", "View changes")?;
            fx.click((x + (width as f32 - 1280.) / 2., y))?;
            ensure!(fx.read(|root, _| root.side_panel()) == Some(SidePanel::Changes));
            let screen = if state == "menu" {
                fx.click((width as f32 - 88., 68.))?;
                "diff-menu"
            } else {
                fx.cx
                    .update_window(fx.window, |_, window, cx| window.blur(cx))?;
                "diff"
            };
            fx.hover((width as f32 * 0.6, 6.))?;
            screen
        }
        ("automations", "empty") => {
            let host = RecordedScheduled {
                replay: app::host::ReplayHost::from_recording(include_str!(
                    "../../../refs/interactions/host.json"
                ))?,
                local: common::ActivityFixtureHost(
                    app::host::LocalHost::new(home.path())
                        .with_settings(Some(common::recorded_host_settings()?)),
                ),
            };
            fx.root.update(&mut fx.cx, |root, cx| {
                root.set_host(std::sync::Arc::new(host), cx)
            });
            fx.click(RAIL_SCHEDULED)?;
            ensure!(fx.route() == Route::Scheduled);
            "automations"
        }
        _ => anyhow::bail!("no native recipe for {surface}/{state}"),
    };
    fx.cx.run_until_parked();
    let spec_path = output
        .join("refs")
        .join(format!("{screen}/{theme}@{width}x{height}.spec.json"));
    if spec_path.is_file() {
        fx.sync_unread_destinations(&spec_path)?;
        if matches!(surface.as_str(), "thread" | "diff" | "terminal") {
            replay_background_chat(&mut fx, &spec_path, surface == "terminal")?;
        }
    }
    let native = fx.reference_theme_shot()?;
    let mut metrics = parity::diff_ref(&output.join("refs"), output, screen, theme, &native)?;
    fs::rename(output.join(&metrics.ref_png), output.join("original.png"))?;
    fs::rename(output.join(&metrics.port_png), output.join("native.png"))?;
    fs::rename(output.join(&metrics.diff_png), output.join("diff.png"))?;
    metrics.ref_png = "original.png".into();
    metrics.port_png = "native.png".into();
    metrics.diff_png = "diff.png".into();
    fs::write(
        output.join("metrics.json"),
        serde_json::to_vec_pretty(&metrics)?,
    )?;
    let diff = image::open(output.join("diff.png"))?.into_rgba8();
    let mut report = format!(
        "# {surface} / {state}\n\nTheme: {theme}.\nSize: {width}x{height} CSS pixels, native 2x.\n\n\
         Gate: {}.\nOutside text: {} pixels (limit 0).\nInside text: {} / {} pixels ({:.6}%, limit 0.5%).\n\n\
         The unchanged `parity::diff_ref` sets the gate and the text mask.\n\n\
         | Region (device x, y, width, height) | Pixels | Inside text | Outside text |\n\
         |---|---:|---:|---:|\n",
        if metrics.pass { "PASS" } else { "FAIL" },
        metrics.counts.diff_px_outside_text,
        metrics.counts.diff_px_inside_text,
        metrics.counts.text_px,
        metrics.counts.text_diff_ratio * 100.,
    );
    let regions = regions(&diff);
    for region in &regions {
        writeln!(
            report,
            "| {}, {}, {}, {} | {} | {} | {} |",
            region.x,
            region.y,
            region.width,
            region.height,
            region.inside + region.outside,
            region.inside,
            region.outside
        )?;
    }
    if regions.is_empty() {
        report.push_str("| No differences | 0 | 0 | 0 |\n");
    } else {
        report.push_str("\nRegions join adjacent differing pixels across edges and corners.\nThe report does not infer a source cause from pixels.\n");
    }
    fs::write(output.join("differences.md"), report)?;
    ensure!(metrics.pass, "strict pixel gate failed; see differences.md");
    Ok(())
}

/// What Profile menu ▸ Help ▸ `Set up mobile` dispatches, as `flows::open_mobile` does.
fn open_mobile(fx: &mut Fx) -> Result<()> {
    fx.action(Box::new(ui::OpenMobileSetup))?;
    ensure!(fx.route() == Route::Mobile, "route {:?}", fx.route());
    Ok(())
}

fn mobile_step(fx: &Fx) -> SetupStep {
    fx.read(|root, cx| root.mobile_page().unwrap().read(cx).step())
}

/// The recorded reply to the first `method` request of the replay script.
fn recorded_result(lines: &[Value], method: &str) -> Result<Value> {
    let id = lines
        .iter()
        .find(|line| line["dir"] == "send" && line["msg"]["method"] == method)
        .with_context(|| format!("no recorded {method}"))?["msg"]["id"]
        .clone();
    lines
        .iter()
        .find(|line| {
            line["dir"] == "recv" && line["msg"]["id"] == id && line["msg"]["result"].is_object()
        })
        .map(|line| line["msg"]["result"].clone())
        .with_context(|| format!("no recorded {method} reply"))
}

/// The original's recorded Scheduled reads (no tasks, suggestion cards), with the fixture host
/// answering the unrecorded startup reads such as navigation destinations.
struct RecordedScheduled {
    replay: app::host::ReplayHost,
    local: common::ActivityFixtureHost,
}

impl app::host::Host for RecordedScheduled {
    fn fetch(&self, request: &app::host::Request) -> Result<Value> {
        self.replay
            .fetch(request)
            .or_else(|_| self.local.fetch(request))
    }

    fn identity(&self) -> Option<app::host::Identity> {
        self.replay.identity()
    }

    fn projects(&self) -> Result<Vec<ui::screens::sidebar::Project>> {
        self.local.projects()
    }
}

fn open_terminal(fx: &mut Fx) -> Result<()> {
    fx.click(fx.at("home", "Add a subtract")?)?;
    fx.wait_thread(SUBTRACT)?;
    let statuses: Vec<Value> =
        fs::read_to_string(format!("{ROOT}/fixtures/sessions/subtract.jsonl"))?
            .lines()
            .map(serde_json::from_str::<Value>)
            .collect::<serde_json::Result<Vec<_>>>()?
            .into_iter()
            .filter(|line| line["msg"]["method"] == "thread/status/changed")
            .collect();
    ensure!(statuses.len() == 2, "expected active and idle statuses");
    let mut events =
        ui::screens::terminal::running_command_replay(ui::screens::terminal::FOLLOW_UP_AT);
    let status = |line: &Value| bridge::Event::Notification {
        method: "thread/status/changed".into(),
        params: line["msg"]["params"].clone(),
    };
    events.insert(0, status(&statuses[0]));
    events.push(status(&statuses[1]));
    for event in events {
        fx.root
            .update(&mut fx.cx, |root, cx| root.on_event(event, cx));
        fx.cx.run_until_parked();
    }
    if !fx.read(|root, cx| root.thread().unwrap().read(cx).summary_open(cx)) {
        fx.click_id("toggle-summary")?;
    }
    fx.click_id("background-process-0")?;
    ensure!(fx.read(|root, _| root.side_panel()) == Some(SidePanel::Terminal));
    Ok(())
}

fn reference_row_top(spec: &Value, title: &str) -> Result<f64> {
    spec["texts"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|text| {
            text["rect"][0].as_f64().is_some_and(|x| x < 332.)
                && text["text"].as_str().is_some_and(|s| s.starts_with(title))
        })
        .and_then(|text| text["rect"][1].as_f64())
        .with_context(|| format!("no reference row {title:?}"))
}

fn background_chat_leads(spec: &Value) -> Result<bool> {
    let top = |title| reference_row_top(spec, title);
    Ok(top("In two sentences")? < top("Change the greeting")?)
}

fn open_chat_is_unread(spec: &Value) -> Result<bool> {
    let row = reference_row_top(spec, "Add a subtract")?;
    let is_dot = |node: &Value| {
        let classes = node["cls"].as_str().unwrap_or_default();
        let top = node["rect"][1].as_f64();
        classes.ends_with("rounded-full bg-accent") && top.is_some_and(|y| (y - row).abs() < 16.)
    };
    Ok(spec["nodes"]
        .as_array()
        .is_some_and(|nodes| nodes.iter().any(is_dot)))
}

fn replay_background_chat(fx: &mut Fx, spec_path: &Path, runs_turn: bool) -> Result<()> {
    let spec = serde_json::from_slice(&fs::read(spec_path)?)?;
    if !background_chat_leads(&spec)? {
        return Ok(());
    }
    for line in fs::read_to_string(format!("{ROOT}/fixtures/sessions/explain.jsonl"))?.lines() {
        let mut line: Value = serde_json::from_str(line)?;
        let method = line["msg"]["method"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        match method.as_str() {
            "thread/started" => {}
            "turn/started" if runs_turn => {
                line["msg"]["params"]["turn"]["startedAt"] =
                    (ui::screens::terminal::FOLLOW_UP_AT - 1).into();
            }
            "turn/completed" if runs_turn => {}
            _ => continue,
        }
        let params = line["msg"]["params"].take();
        fx.root.update(&mut fx.cx, |root, cx| {
            root.on_event(bridge::Event::Notification { method, params }, cx)
        });
        fx.cx.run_until_parked();
    }
    if runs_turn && !open_chat_is_unread(&spec)? {
        let sidebar = fx.read(|root, _| root.sidebar().clone());
        sidebar.update(&mut fx.cx, |sidebar, cx| sidebar.set_read(SUBTRACT, cx));
    }
    Ok(())
}

fn patch_code_answer(lines: &mut [Value], item_id: &Value, source: &Value) {
    for line in lines {
        for pointer in ["/msg/result/thread/turns", "/msg/result/data"] {
            let Some(turns) = line.pointer_mut(pointer) else {
                continue;
            };
            for turn in turns.as_array_mut().into_iter().flatten() {
                for item in turn["items"].as_array_mut().into_iter().flatten() {
                    if item["id"] == *item_id {
                        item["text"] = source.clone();
                    }
                }
            }
        }
    }
}

fn insert_approval_after_turns_page(lines: &mut Vec<Value>, request: Value) -> Result<()> {
    let at = 2 + lines
        .iter()
        .position(|v| {
            v["dir"] == "send"
                && v["msg"]["method"] == "thread/turns/list"
                && v["msg"]["params"]["threadId"] == SUBTRACT
                && v["msg"]["params"]["sortDirection"] == "desc"
        })
        .context("no thread/turns/list request")?;
    lines.insert(at, serde_json::json!({ "dir": "recv", "msg": request }));
    Ok(())
}

#[derive(Debug, PartialEq)]
struct Region {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    inside: u64,
    outside: u64,
}

fn regions(diff: &RgbaImage) -> Vec<Region> {
    let (width, height) = diff.dimensions();
    let mut seen = vec![false; (width * height) as usize];
    let mut pending = Vec::new();
    let mut result = Vec::new();
    let kind = |x, y| match diff.get_pixel(x, y).0 {
        [255, 255, 0, 255] => Some(true),
        [255, 0, 255, 255] => Some(false),
        _ => None,
    };
    for y in 0..height {
        for x in 0..width {
            if seen[(y * width + x) as usize] || kind(x, y).is_none() {
                continue;
            }
            let mut region = Region {
                x,
                y,
                width: 1,
                height: 1,
                inside: 0,
                outside: 0,
            };
            let (mut right, mut bottom) = (x, y);
            seen[(y * width + x) as usize] = true;
            pending.push((x, y));
            while let Some((px, py)) = pending.pop() {
                region.x = region.x.min(px);
                region.y = region.y.min(py);
                right = right.max(px);
                bottom = bottom.max(py);
                if kind(px, py) == Some(true) {
                    region.inside += 1;
                } else {
                    region.outside += 1;
                }
                for ny in py.saturating_sub(1)..=(py + 1).min(height - 1) {
                    for nx in px.saturating_sub(1)..=(px + 1).min(width - 1) {
                        let index = (ny * width + nx) as usize;
                        if !seen[index] && kind(nx, ny).is_some() {
                            seen[index] = true;
                            pending.push((nx, ny));
                        }
                    }
                }
            }
            region.width = right - region.x + 1;
            region.height = bottom - region.y + 1;
            result.push(region);
        }
    }
    result
}

#[test]
fn regions_keep_diagonal_text_and_geometry_counts() {
    let mut image = RgbaImage::new(5, 3);
    image.put_pixel(0, 0, image::Rgba([255, 255, 0, 255]));
    image.put_pixel(1, 1, image::Rgba([255, 0, 255, 255]));
    image.put_pixel(4, 2, image::Rgba([255, 0, 255, 255]));
    assert_eq!(
        regions(&image),
        vec![
            Region {
                x: 0,
                y: 0,
                width: 2,
                height: 2,
                inside: 1,
                outside: 1
            },
            Region {
                x: 4,
                y: 2,
                width: 1,
                height: 1,
                inside: 0,
                outside: 1
            },
        ]
    );
}

#[test]
fn background_chat_leads_where_the_reference_lists_it_first() -> Result<()> {
    for (cell, leads) in [
        ("thread", false),
        ("thread-approval", true),
        ("terminal", true),
    ] {
        let path = format!("{ROOT}/refs/{cell}/dark@1280x832.spec.json");
        let spec = serde_json::from_slice(&fs::read(path)?)?;
        assert_eq!(background_chat_leads(&spec)?, leads, "{cell}");
    }
    Ok(())
}

#[test]
fn thread_code_patch_updates_paged_turns_list() -> Result<()> {
    let rec: Value = serde_json::from_str(include_str!("../../../refs/interactions/s008.json"))?;
    let mut lines = common::script(None, |_| {})?;
    let item_id = &rec["fixture"]["itemId"];
    let source = &rec["fixture"]["source"];
    patch_code_answer(&mut lines, item_id, source);
    let paged_text = lines
        .iter()
        .find(|line| {
            line["dir"] == "recv"
                && line["msg"]["result"]["data"]
                    .as_array()
                    .is_some_and(|turns| {
                        turns.iter().any(|turn| {
                            turn["items"].as_array().is_some_and(|items| {
                                items.iter().any(|item| item["id"] == *item_id)
                            })
                        })
                    })
        })
        .and_then(|line| {
            line["msg"]["result"]["data"]
                .as_array()?
                .iter()
                .find_map(|turn| {
                    turn["items"]
                        .as_array()?
                        .iter()
                        .find_map(|item| (item["id"] == *item_id).then(|| item["text"].clone()))
                })
        });
    assert_eq!(paged_text.as_ref(), Some(source));
    Ok(())
}

#[test]
fn thread_approval_inserts_after_subtract_turns_page() -> Result<()> {
    let rec: Value = serde_json::from_str(include_str!("../../../refs/interactions/s015.json"))?;
    let request = rec["steps"][8]["message"]["request"].clone();
    let mut lines = common::script(None, |_| {})?;
    insert_approval_after_turns_page(&mut lines, request.clone())?;
    let inserted = lines
        .iter()
        .position(|v| v["dir"] == "recv" && v["msg"] == request)
        .context("inserted approval request")?;
    assert_eq!(lines[inserted - 2]["dir"], "send");
    assert_eq!(lines[inserted - 2]["msg"]["method"], "thread/turns/list");
    assert_eq!(lines[inserted - 2]["msg"]["params"]["threadId"], SUBTRACT);
    assert_eq!(
        lines[inserted - 2]["msg"]["params"]["sortDirection"],
        "desc"
    );
    assert_eq!(lines[inserted - 1]["dir"], "recv");
    Ok(())
}
