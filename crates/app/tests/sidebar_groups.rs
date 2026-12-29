//! PAGE-6: the Recents header's `Chat sidebar options` menu (`refs/chat-options*`): sort by
//! `Last updated` or `Manual order`, organize `By project` or `In one list`, `Show` ▸
//! `Project chats` or `Archived chats`. PAGE-4: the `Cloud` group lists the account's current
//! cloud tasks and opens one at `/remote/:taskId`.

use crate::common;

use anyhow::{Context as _, Result, ensure};
use common::*;
use ui::screens::sidebar::{ChatSort, Organize};

#[test]
fn proxy() {
    proxy_child();
}

fn ids(fx: &Fx) -> Vec<String> {
    fx.read(|root, cx| {
        let sidebar = root.sidebar().read(cx);
        sidebar.chat_ids().map(str::to_owned).collect()
    })
}

/// Opens the options menu, then presses `keys` in it.
fn open_with(fx: &mut Fx, keys: &[&str]) -> Result<()> {
    // The button shows only while its header is hovered.
    let header = fx
        .cx
        .debug_bounds(fx.window, "recents-header")?
        .context("Recents header")?
        .center();
    fx.hover((header.x.into(), header.y.into()))?;
    let button = fx
        .cx
        .debug_bounds(fx.window, "chat-options")?
        .context("chat options button")?
        .center();
    fx.click((button.x.into(), button.y.into()))?;
    keys.iter().try_for_each(|key| fx.keys(key))
}

/// The menu, then each submenu opened by keys, as `tools/route1/capture.mjs` opens them.
#[cfg(target_os = "macos")]
#[test]
fn chat_options_menu_matches_the_original() -> Result<()> {
    let mut notes = Vec::new();
    for (screen, keys) in [
        ("chat-options", &[][..]),
        ("chat-options-organize", &["down", "right"][..]),
        ("chat-options-sort", &["down", "down", "right"][..]),
    ] {
        let mut fx = Fx::open("dark", (1280., 832.), script(None, |_| {})?)?;
        fx.wait("three chats", |fx| ids(fx).len() == 3)?;
        open_with(&mut fx, keys)?;
        fx.capture_evidence("CGX_SORT_SHOTS", screen)?;
        notes.push(fx.parity(screen));
    }
    let failed = notes.iter().any(Result::is_err);
    let notes: Vec<String> = notes
        .into_iter()
        .map(|n| n.unwrap_or_else(|e| format!("{e:#}")))
        .collect();
    println!("{}", notes.join("\n"));
    ensure!(!failed, "{}", notes.join("\n"));
    Ok(())
}

#[test]
fn manual_order_keeps_the_order_and_last_updated_restores_it() -> Result<()> {
    let mut fx = Fx::open("dark", (1280., 832.), script(None, |_| {})?)?;
    fx.wait("three chats", |fx| ids(fx).len() == 3)?;
    let updated = ids(&fx);
    open_with(&mut fx, &["down", "down", "right", "down", "down", "enter"])?;
    let options = fx.read(|root, cx| root.sidebar().read(cx).chat_options.clone());
    ensure!(options.sort == ChatSort::Manual, "{options:?}");
    ensure!(options.manual_order == updated, "{options:?}");
    // A saved manual order applies to the next list; a chat it does not know goes on top.
    let reversed: Vec<String> = updated.iter().rev().take(2).cloned().collect();
    fx.root.update(&mut fx.cx, |root, cx| {
        root.sidebar().update(cx, |s, cx| {
            s.chat_options.manual_order = reversed.clone();
            cx.emit(ui::screens::sidebar::ChatOrderChanged);
        })
    });
    fx.cx.run_until_parked();
    let manual = ids(&fx);
    ensure!(
        manual == [&*updated[0], &*updated[2], &*updated[1]],
        "manual {manual:?} from {updated:?}"
    );
    open_with(&mut fx, &["down", "down", "right", "down", "enter"])?;
    ensure!(ids(&fx) == updated, "Last updated restores the list order");
    Ok(())
}

#[test]
fn one_list_hides_projects_and_show_projects_toggles() -> Result<()> {
    let mut fx = Fx::open("dark", (1280., 832.), script(None, |_| {})?)?;
    fx.wait("three chats", |fx| ids(fx).len() == 3)?;
    let options = |fx: &Fx| fx.read(|root, cx| root.sidebar().read(cx).chat_options.clone());
    // `Show` is the third row while organized by project; `Project chats` is its first item.
    open_with(&mut fx, &["down", "down", "down", "right", "down", "enter"])?;
    ensure!(!options(&fx).show_projects, "{:?}", options(&fx));
    open_with(&mut fx, &["down", "right", "down", "down", "enter"])?;
    ensure!(
        options(&fx).organize == Organize::Connection,
        "{:?}",
        options(&fx)
    );
    ensure!(
        fx.cx
            .debug_bounds(fx.window, "this-computer-header")?
            .is_some(),
        "By connection does not show the This computer group"
    );
    open_with(&mut fx, &["down", "right", "down", "down", "down", "enter"])?;
    ensure!(
        options(&fx).organize == Organize::List,
        "{:?}",
        options(&fx)
    );
    ensure!(
        fx.cx.debug_bounds(fx.window, "projects-header")?.is_none(),
        "In one list still shows the Projects section"
    );
    Ok(())
}

#[test]
fn show_archived_chats_lists_them_and_unarchive_removes_the_row() -> Result<()> {
    let mut archived = recorded_thread(SUBTRACT)?;
    archived["id"] = "archived-1".into();
    archived["turns"] = serde_json::json!([]);
    let list = serde_json::json!({ "data": [archived.clone()], "nextCursor": null });
    let mut lines = script(None, |_| {})?;
    // Each time the view turns on, it lists the archived chats again. Exact params: the
    // startup `thread/list {}` would otherwise take a params-less recorded list.
    for _ in 0..2 {
        let [mut request, response] = exchange("thread/list", list.clone());
        request["msg"]["params"] = serde_json::json!({
            "archived": true, "cursor": null, "limit": 50, "modelProviders": null,
            "sortKey": "updated_at", "sourceKinds": [], "useStateDbOnly": true,
        });
        lines.extend([request, response]);
    }
    lines.extend(exchange(
        "thread/unarchive",
        serde_json::json!({ "thread": archived }),
    ));
    let mut fx = Fx::open("dark", (1280., 832.), lines)?;
    fx.wait("three chats", |fx| ids(fx).len() == 3)?;
    let row = |fx: &mut Fx| fx.cx.debug_bounds(fx.window, "archived-row-archived-1");
    // `Show` ▸ `Archived chats` is the second item while organized by project.
    open_with(
        &mut fx,
        &["down", "down", "down", "right", "down", "down", "enter"],
    )?;
    fx.wait("archived row", |fx| row(fx).is_ok_and(|r| r.is_some()))?;
    // `Sort by` is hidden, so `Show` is now the second row; `Archived chats` turns it off.
    open_with(&mut fx, &["down", "down", "right", "down", "down", "enter"])?;
    let options = fx.read(|root, cx| root.sidebar().read(cx).chat_options.clone());
    ensure!(options.sort == ChatSort::UpdatedAt, "{options:?}");
    ensure!(row(&mut fx)?.is_none(), "Archived chats did not turn off");
    open_with(
        &mut fx,
        &["down", "down", "down", "right", "down", "down", "enter"],
    )?;
    fx.wait("archived row", |fx| row(fx).is_ok_and(|r| r.is_some()))?;
    let row_at = row(&mut fx)?.context("archived row")?.center();
    fx.hover((row_at.x.into(), row_at.y.into()))?;
    let button = fx
        .cx
        .debug_bounds(fx.window, "unarchive-archived-1")?
        .context("Unarchive button")?
        .center();
    fx.click((button.x.into(), button.y.into()))?;
    fx.wait("row unarchived", |fx| row(fx).is_ok_and(|r| r.is_none()))?;
    ensure!(
        ids(&fx).contains(&"archived-1".to_owned()),
        "{:?}",
        ids(&fx)
    );
    Ok(())
}

#[test]
fn waiting_on_approval_shows_the_pill_until_the_thread_goes_idle() -> Result<()> {
    let mut fx = Fx::open("dark", (1280., 832.), script(None, |_| {})?)?;
    fx.wait("three chats", |fx| ids(fx).len() == 3)?;
    let status = |fx: &mut Fx, status: serde_json::Value| {
        fx.root.update(&mut fx.cx, |root, cx| {
            root.on_event(
                bridge::Event::Notification {
                    method: "thread/status/changed".into(),
                    params: serde_json::json!({"threadId": SUBTRACT, "status": status}),
                },
                cx,
            )
        });
        fx.advance(std::time::Duration::from_millis(16))
    };
    status(
        &mut fx,
        serde_json::json!({"type": "active", "activeFlags": ["waitingOnApproval"]}),
    )?;
    fx.capture_evidence("CGX_APPROVAL_SHOTS", "awaiting-approval")?;
    let pill = fx
        .cx
        .debug_bounds(fx.window, "awaiting-approval")?
        .context("Awaiting approval pill")?;
    ensure!(
        pill.size.width > gpui::px(24.) && pill.size.width <= gpui::px(150.),
        "{pill:?}"
    );
    ensure!(
        fx.read(|root, cx| root.sidebar().read(cx).is_running(SUBTRACT)),
        "The waiting thread stays active"
    );
    status(
        &mut fx,
        serde_json::json!({"type": "active", "activeFlags": []}),
    )?;
    ensure!(
        fx.cx
            .debug_bounds(fx.window, "awaiting-approval")?
            .is_none(),
        "An approved thread keeps the pill"
    );
    status(
        &mut fx,
        serde_json::json!({"type": "active", "activeFlags": ["waitingOnApproval"]}),
    )?;
    status(&mut fx, serde_json::json!({"type": "idle"}))?;
    ensure!(
        fx.cx
            .debug_bounds(fx.window, "awaiting-approval")?
            .is_none(),
        "An idle thread keeps the pill"
    );
    Ok(())
}

fn notify(fx: &mut Fx, method: &str, params: serde_json::Value) {
    let method = method.into();
    fx.root.update(&mut fx.cx, |root, cx| {
        root.on_event(bridge::Event::Notification { method, params }, cx)
    });
}

fn spec_nodes(path: &str, class: &str) -> Result<Vec<serde_json::Value>> {
    let spec: serde_json::Value =
        serde_json::from_slice(&std::fs::read(format!("{ROOT}/refs/{path}.spec.json"))?)?;
    let nodes = spec["nodes"].as_array().context("spec nodes")?;
    Ok(nodes
        .iter()
        .filter(|node| {
            let classes = node["cls"].as_str().unwrap_or_default();
            classes.split(' ').any(|name| name == class)
        })
        .cloned()
        .collect())
}

#[test]
fn a_pending_approval_shows_the_reference_pill_and_a_question_does_not() -> Result<()> {
    const DEVICE_PIXEL: f32 = 0.5;
    let mut fx = Fx::open("dark", (1280., 832.), script(None, |_| {})?)?;
    fx.wait("three chats", |fx| ids(fx).len() == 3)?;
    let recording: serde_json::Value =
        serde_json::from_str(include_str!("../../../refs/interactions/s015.json"))?;
    let request = &recording["steps"][8]["message"]["request"];
    let ask = |fx: &mut Fx, id: &serde_json::Value, method: &str, params: serde_json::Value| {
        let (id, method) = (id.clone(), method.into());
        fx.root.update(&mut fx.cx, |root, cx| {
            root.on_event(bridge::Event::Request { id, method, params }, cx)
        });
        fx.advance(std::time::Duration::from_millis(16))
    };
    let pill = |fx: &mut Fx| fx.cx.debug_bounds(fx.window, "awaiting-approval");
    let (id, method) = (
        &request["id"],
        request["method"].as_str().context("method")?,
    );
    ask(&mut fx, id, method, request["params"].clone())?;
    let shown = pill(&mut fx)?.context("no pill for a pending approval")?;
    let reference = spec_nodes("thread-approval/dark@1280x832", "text-chart-green")?;
    let [x, _, width, height]: [f32; 4] =
        serde_json::from_value(reference.first().context("reference pill")?["rect"].clone())?;
    ensure!(
        (f32::from(shown.right()) - x - width).abs() <= DEVICE_PIXEL / 2.
            && (f32::from(shown.size.height) - height).abs() <= DEVICE_PIXEL,
        "{shown:?}, reference {reference:?}"
    );
    ensure!(fx.shell(|shell| shell.attention), "Home shows no dot");

    let settled = serde_json::json!({"threadId": SUBTRACT, "requestId": id});
    notify(&mut fx, "serverRequest/resolved", settled);
    fx.advance(std::time::Duration::from_millis(16))?;
    ensure!(pill(&mut fx)?.is_none(), "A settled request keeps the pill");

    let question = serde_json::json!({
        "threadId": SUBTRACT, "turnId": request["params"]["turnId"], "itemId": "question",
        "questions": [{ "id": "name", "header": "Name", "question": "Which name?",
            "isOther": false, "isSecret": false, "options": null }],
    });
    ask(
        &mut fx,
        &"question".into(),
        "item/tool/requestUserInput",
        question,
    )?;
    ensure!(pill(&mut fx)?.is_none(), "A question asks for approval");
    Ok(())
}

#[test]
fn a_started_turn_lists_its_chat_first_and_a_stale_list_keeps_it_there() -> Result<()> {
    let mut lines = script(None, |_| {})?;
    let list = lines
        .iter()
        .find(|line| line["msg"]["result"]["data"][0]["id"] == GREETING)
        .context("recorded thread/list")?;
    let mut stale = list["msg"]["result"].clone();
    stale["data"][0]["status"] = serde_json::json!({"type": "active", "activeFlags": []});
    lines.extend(exchange("thread/list", stale));
    let mut fx = Fx::open("dark", (1280., 832.), lines)?;
    fx.wait("three chats", |fx| ids(fx).len() == 3)?;
    ensure!(ids(&fx) == [GREETING, SUBTRACT, EXPLAIN], "{:?}", ids(&fx));

    let at = ui::screens::terminal::FOLLOW_UP_AT;
    let turn = serde_json::json!({"threadId": EXPLAIN, "turn": {"id": "turn", "startedAt": at}});
    notify(&mut fx, "turn/started", turn.clone());
    ensure!(ids(&fx) == [EXPLAIN, GREETING, SUBTRACT], "{:?}", ids(&fx));

    notify(&mut fx, "turn/completed", turn);
    fx.wait("the stale list", |fx| {
        fx.read(|root, cx| root.sidebar().read(cx).is_running(GREETING))
    })?;
    ensure!(ids(&fx) == [EXPLAIN, GREETING, SUBTRACT], "{:?}", ids(&fx));
    Ok(())
}

#[test]
#[cfg(target_os = "macos")]
fn unread_dots_have_the_reference_place_and_colour() -> Result<()> {
    const ROUNDING: u8 = 1;
    const BELL_TO_DOT: [u32; 2] = [4, 5];
    for theme in ["dark", "light"] {
        let mut fx = Fx::open(theme, (1280., 832.), script(None, |_| {})?)?;
        fx.wait("three chats", |fx| ids(fx).len() == 3)?;
        let sidebar = fx.read(|root, _| root.sidebar().clone());
        sidebar.update(&mut fx.cx, |sidebar, cx| {
            sidebar.set_unread(GREETING, cx);
            sidebar.set_unread(SUBTRACT, cx);
        });
        let native = fx.reference_theme_shot()?;
        let original = format!("{ROOT}/refs/terminal/{theme}@1280x832.png");
        let original = image::open(original)?.into_rgba8();
        ensure!(native.dimensions() == original.dimensions());
        let scale = original.width() / 1280;
        let centres = |class: &str| -> Result<Vec<[u32; 2]>> {
            let nodes = spec_nodes(&format!("terminal/{theme}@1280x832"), class)?;
            let centre = |node: &serde_json::Value| -> Result<[u32; 2]> {
                let [x, y, width, height]: [u32; 4] = serde_json::from_value(node["rect"].clone())?;
                Ok([x + width / 2, y + height / 2])
            };
            nodes.iter().map(centre).collect()
        };
        let mut dots = centres("bg-accent")?;
        ensure!(dots.len() == 3, "{} reference dots", dots.len());
        for [x, y] in centres("[--accent-icon:var(--color-accent)]")? {
            dots.push([x + BELL_TO_DOT[0], y - BELL_TO_DOT[1]]);
        }
        ensure!(dots.len() == 4, "no reference bell dot");
        for [x, y] in dots {
            let (x, y) = (x * scale, y * scale);
            let (native, original) = (native.get_pixel(x, y).0, original.get_pixel(x, y).0);
            ensure!(
                std::iter::zip(native, original).all(|(a, b)| a.abs_diff(b) <= ROUNDING),
                "{theme} dot at {x}, {y}: {native:?}, reference {original:?}"
            );
        }
        let titles = spec_nodes(&format!("terminal/{theme}@1280x832"), "clipViewport-PoovvM")?;
        for (id, title) in std::iter::zip([GREETING, SUBTRACT], titles) {
            let [x, _, width, _]: [f32; 4] = serde_json::from_value(title["rect"].clone())?;
            let native = fx
                .cx
                .debug_bounds(fx.window, &format!("thread-title-{id}"))?
                .context("title")?;
            ensure!(
                f32::from(native.right()) == x + width,
                "{theme} title beside a dot: {native:?}, reference {title}"
            );
        }
    }
    Ok(())
}

#[test]
fn cloud_group_lists_current_tasks_and_opens_one() -> Result<()> {
    // The recording has no `oai-did` header, so `ReplayHost` reports no account.
    struct SignedIn(app::host::ReplayHost);
    impl app::host::Host for SignedIn {
        fn fetch(&self, request: &app::host::Request) -> Result<serde_json::Value> {
            self.0.fetch(request)
        }
        fn identity(&self) -> Option<app::host::Identity> {
            Some(app::host::Identity {
                account_id: "acct-fixture".into(),
                user_id: "user-fixture".into(),
                device_id: "device-fixture".into(),
            })
        }
    }
    let host = std::sync::Arc::new(SignedIn(app::host::ReplayHost::from_recording(
        include_str!("../../../fixtures/orbit-tasks.json"),
    )?));
    let mut fx = Fx::new()?;
    fx.root
        .update(&mut fx.cx, |root, cx| root.set_host(host.clone(), cx));
    fx.wait("two cloud rows", |fx| {
        fx.read(|root, cx| root.sidebar().read(cx).cloud_tasks().len() == 2)
    })?;
    fx.capture_evidence("CGX_SORT_SHOTS", "cloud")?;
    let row = fx
        .cx
        .debug_bounds(fx.window, "cloud-task-task-fixture-1")?
        .context("cloud row")?
        .center();
    fx.click((row.x.into(), row.y.into()))?;
    ensure!(
        fx.route()
            == app::Route::Remote {
                task_id: "task-fixture-1".into(),
                hotkey: false
            },
        "the row opened {:?}",
        fx.route()
    );
    Ok(())
}
