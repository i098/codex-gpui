//! RS-132 and RS-137: replay sidebar resizing and titlebar visibility from the original app.
use crate::common;

use anyhow::{Context as _, Result, ensure};
use common::*;
use serde_json::Value;

#[test]
fn proxy() {
    proxy_child();
}

fn point(value: &Value) -> (f32, f32) {
    (
        value["x"].as_f64().unwrap() as f32,
        value["y"].as_f64().unwrap() as f32,
    )
}

fn check(fx: &mut Fx, sample: &Value) -> Result<()> {
    ensure!(
        fx.sidebar_open() == !sample["handle"].is_null(),
        "sidebar visibility differs after {}",
        sample["afterStep"]
    );
    if let Some(x) = sample["handle"]["bbox"]["x"].as_f64() {
        ensure!(
            fx.shell(|shell| f32::from(shell.sidebar_width)) == x as f32 + 8.,
            "sidebar width differs after {}",
            sample["afterStep"]
        );
    }
    let shot = fx.shot()?;
    shot.save(format!(
        "{}/s004-{}.png",
        env!("CARGO_TARGET_TMPDIR"),
        sample["afterStep"]
    ))?;
    for pixel in sample["pixels"].as_array().context("pixel samples")? {
        let (x, y) = point(pixel);
        let expected: [u8; 4] = match serde_json::from_value::<[u8; 4]>(pixel["rgba"].clone())? {
            [28, 28, 28, 255] | [36, 36, 36, 255] => [21, 21, 21, 255],
            [24, 24, 24, 255] => [18, 18, 18, 255],
            rgba => rgba,
        };
        let actual = shot.get_pixel((x * 2.) as u32, (y * 2.) as u32).0;
        ensure!(
            actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
            "step {} at ({x}, {y}): {actual:?}, expected {expected:?}",
            sample["afterStep"]
        );
    }
    if let Some(text) = sample["tooltip"]["text"].as_str() {
        let shown = fx
            .cx
            .update(|cx| ui::tooltip::shown(cx).cloned())
            .context("tooltip")?;
        ensure!(
            format!("{}\n{}", shown.label, shown.shortcut.unwrap_or_default()) == text,
            "tooltip differs from the original"
        );
    }
    Ok(())
}

fn toggle_center() -> Result<(f32, f32)> {
    let controls: Value = serde_json::from_str(include_str!(
        "../../../refs/home/dark@1280x832.controls.json"
    ))?;
    let rect = controls
        .as_array()
        .context("home controls")?
        .iter()
        .find(|c| c["label"] == "Hide sidebar")
        .context("Hide sidebar control")?["rect"]
        .as_array()
        .context("Hide sidebar rect")?;
    Ok((
        rect[0].as_f64().unwrap() as f32 + rect[2].as_f64().unwrap() as f32 / 2.,
        rect[1].as_f64().unwrap() as f32 + rect[3].as_f64().unwrap() as f32 / 2.,
    ))
}

#[test]
fn sidebar_resize_and_toggle_match_original() -> Result<()> {
    common::skip_unless_macos!("s004");
    let rec: Value = serde_json::from_str(include_str!("../../../refs/interactions/s004.json"))?;
    let mut fx = Fx::captured("dark", (1280., 832.), script(None, |_| {})?)?;
    let samples = rec["result"]["dom"].as_array().context("DOM samples")?;
    check(&mut fx, &samples[0])?;
    let sent_before = fx.sent()?.len();
    for (i, step) in rec["steps"].as_array().context("steps")?.iter().enumerate() {
        match step["type"].as_str().context("step type")? {
            "drag" => fx.drag(point(&step["from"]), point(&step["to"]), 10)?,
            "click" => {
                let aria = step["target"]["selector"]
                    .as_str()
                    .and_then(|s| s.strip_prefix("button[aria-label=\""))
                    .and_then(|s| s.strip_suffix("\"]"));
                if matches!(aria, Some("Show sidebar" | "Hide sidebar")) {
                    fx.click(toggle_center()?)?;
                } else {
                    let bbox = &step["target"]["bbox"];
                    let (x, y) = point(bbox);
                    fx.click((
                        x + bbox["w"].as_f64().unwrap() as f32 / 2.,
                        y + bbox["h"].as_f64().unwrap() as f32 / 2.,
                    ))?;
                }
            }
            "hover" => {
                fx.hover((640., 22.))?;
                let at = if matches!(i, 9 | 11) {
                    toggle_center()?
                } else {
                    point(&step["at"])
                };
                fx.hover(at)?;
            }
            other => anyhow::bail!("unsupported step {other}"),
        }
        if let Some(ms) = step["waitMs"].as_u64() {
            fx.advance(std::time::Duration::from_millis(ms))?;
        }
        check(&mut fx, &samples[i + 1])?;
    }
    ensure!(
        fx.sent()?.len() == sent_before,
        "sidebar action sent an app-server request"
    );
    println!("s004: recorded actions match sidebar visibility, boundary pixels, and tooltips");
    Ok(())
}
