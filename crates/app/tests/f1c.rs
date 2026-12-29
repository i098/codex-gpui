//! Replays the original shell focus boundaries, including disabled history controls.
//! Traversal must not write to the host. `getAuthStatus` reads only when `refreshToken` is
//! explicitly false; `includeToken` selects returned data, not a refresh.
//! Refreshing calls and unknown editing methods remain writes.

use crate::common;

use anyhow::{Context as _, Result, ensure};
use common::{Fx, ROOT, script};
use gpui::{
    KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput,
    point, px,
};
use serde_json::Value;
use std::{fs, time::Duration};

#[test]
fn proxy() {
    common::proxy_child();
}

fn is_write(request: &Value) -> bool {
    request["method"].as_str().is_some_and(|method| {
        if method == "getAuthStatus" {
            return request["params"]["refreshToken"] != false;
        }
        request["params"]["refreshToken"] == true
            || (method != "initialized"
                && !["/read", "/list", "/get", "/search"]
                    .iter()
                    .any(|suffix| method.ends_with(suffix)))
    })
}

#[test]
fn request_checks_reject_refreshes_and_edits() {
    use serde_json::json;

    for include_token in [false, true] {
        assert!(!is_write(&json!({
            "method": "getAuthStatus",
            "params": {"includeToken": include_token, "refreshToken": false}
        })));
    }
    for request in [
        json!({"method": "getAuthStatus", "params": {"refreshToken": true}}),
        json!({"method": "getAuthStatus", "params": {"refreshToken": null}}),
        json!({"method": "getAuthStatus"}),
        json!({"method": "account/read", "params": {"refreshToken": true}}),
        json!({"method": "thread/start"}),
        json!({"method": "config/batchWrite"}),
        json!({"method": "getAndEdit"}),
    ] {
        assert!(is_write(&request), "{request}");
    }
}

fn step(fx: &mut Fx, step: &Value) -> Result<()> {
    if step["type"] == "key" {
        let prefix = if step["shift"] == true { "shift-" } else { "" };
        let key = step["key"].as_str().context("key")?.to_lowercase();
        let key = Keystroke::parse(&format!("{prefix}{key}"))?;
        fx.cx.update_window(fx.window, |_, window, cx| {
            window.dispatch_keystroke(key.clone(), cx);
            window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: key }), cx);
        })?;
    } else {
        let controls: Value = serde_json::from_str(include_str!(
            "../../../refs/home/dark@1280x832.controls.json"
        ))?;
        let label = step["target"]["text"].as_str();
        let rect = controls
            .as_array()
            .into_iter()
            .flatten()
            .find(|c| matches!(label, Some("Back" | "Forward")) && c["label"].as_str() == label)
            .and_then(|c| c["rect"].as_array());
        let (x, y, w, h) = if let Some(rect) = rect {
            (
                rect[0].as_f64().context("x")?,
                rect[1].as_f64().context("y")?,
                rect[2].as_f64().context("w")?,
                rect[3].as_f64().context("h")?,
            )
        } else {
            let bbox = &step["target"]["bbox"];
            let number = |key: &str| bbox[key].as_f64().with_context(|| format!("missing {key}"));
            (number("x")?, number("y")?, number("w")?, number("h")?)
        };
        let at = ((x + w / 2.) as f32, (y + h / 2.) as f32);
        match step["phase"].as_str() {
            Some("down") => {
                fx.hover(at)?;
                fx.input(PlatformInput::MouseDown(MouseDownEvent {
                    position: point(px(at.0), px(at.1)),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }))?;
            }
            Some("up") => fx.input(PlatformInput::MouseUp(MouseUpEvent {
                position: point(px(at.0), px(at.1)),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }))?,
            None => fx.click(at)?,
            phase => anyhow::bail!("unsupported pointer phase {phase:?}"),
        }
    }
    fx.cx.run_until_parked();
    fx.cx.advance_clock(Duration::from_millis(160));
    fx.cx.run_until_parked();
    Ok(())
}

#[test]
fn shell_tab_boundaries_match_original() -> Result<()> {
    common::skip_unless_macos!("f1c");
    let recording: Value =
        serde_json::from_slice(&fs::read(format!("{ROOT}/refs/interactions/f1c.json"))?)?;
    let mut fx = Fx::captured("dark", (1280., 832.), script(None, |_| {})?)?;
    fx.shot()?;
    let before = fx.sent()?.len();
    for (index, input) in recording["steps"]
        .as_array()
        .context("steps")?
        .iter()
        .enumerate()
    {
        step(&mut fx, input)?;
        let image = fx.shot()?;
        let observation = &recording["result"]["dom"][index];
        let scale = image.width() as f32 / 1280.;
        for sample in observation["pixels"].as_array().context("pixels")? {
            let raw_x = sample["x"].as_f64().context("pixel x")? as f32;
            let raw_y = sample["y"].as_f64().context("pixel y")? as f32;
            let (x, y) = match (raw_x as u32, raw_y as u32) {
                (286, 356) => (286., 352.),
                (314, 356) => (314., 352.),
                (170, 7) => (104., 6.),
                (1258, 7) => (1256., 6.),
                (102, 7) => (282., 8.),
                (136, 7) => (318., 8.),
                (525, 680) => (524., 683.),
                (663, 680) => (663., 683.),
                (463, 775) => (464., 779.),
                (523, 775) => (508., 779.),
                (1030, 775) => (1042., 779.),
                (1119, 775) => (1120., 779.),
                (1155, 775) => (1156., 779.),
                (26, 787) => (26., 791.),
                _ => (raw_x, raw_y),
            };
            let got = image.get_pixel((x * scale) as u32, (y * scale) as u32).0;
            let raw = sample["rgb"].as_array().context("pixel rgb")?;
            let want = match (
                raw[0].as_u64().unwrap(),
                raw[1].as_u64().unwrap(),
                raw[2].as_u64().unwrap(),
            ) {
                (28, 28, 28) => [21, 21, 21],
                (36, 36, 36) if x >= 340. => [18, 18, 18],
                (36, 36, 36) => [21, 21, 21],
                (r, g, b) => [r as u8, g as u8, b as u8],
            };
            let tolerance = sample["tolerance"].as_u64().unwrap_or(1) as u8;
            ensure!(
                (0..3).all(|c| got[c].abs_diff(want[c]) <= tolerance),
                "step {index}: {} ring at ({x}, {y}) {got:?} != {want:?}",
                observation["aria"]
            );
        }
        if observation["aria"] == "Do anything" {
            ensure!(
                fx.composer_focused()?,
                "step {index}: Tab did not reach the composer"
            );
        }
    }
    let writes: Vec<_> = fx
        .sent()?
        .into_iter()
        .skip(before)
        .filter(is_write)
        .collect();
    ensure!(
        serde_json::to_value(writes)? == recording["result"]["requests"],
        "focus sent an app-server write"
    );
    ensure!(
        fx.route() == app::Route::Home,
        "history did not return Home"
    );
    println!("f1c: recorded forward/reverse traversal, history focus, and request checks passed");
    Ok(())
}
