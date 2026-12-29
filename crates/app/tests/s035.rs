use anyhow::{Context as _, Result, ensure};
use gpui::{HeadlessAppContext, Modifiers, MouseMoveEvent, PlatformInput, point, px, size};
use serde_json::Value;
use std::{sync::Arc, time::Duration};

#[test]
fn suggestion_hover_matches_original() -> Result<()> {
    if !cfg!(target_os = "macos") {
        println!("s035: requires the macOS headless renderer");
        return Ok(());
    }
    let recording: Value =
        serde_json::from_str(include_str!("../../../refs/interactions/s035.json"))?;
    let reference = image::load_from_memory(include_bytes!(
        "../../../refs-26.1029/automations/dark@1280x832.png"
    ))?
    .into_rgba8();
    let spec: Value = serde_json::from_str(include_str!(
        "../../../refs/automations/dark@1280x832.spec.json"
    ))?;
    let mut cx = HeadlessAppContext::with_platform(
        textsys::text_system(),
        Arc::new(theme::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        theme::load_fonts(cx);
        // The recording holds the original's dark neutrals; the shipped theme is darker on purpose.
        cx.set_global(parity::reference_dark());
        app::init(cx);
    });
    let window = cx.open_window(size(px(1280.), px(832.)), |window, cx| {
        ui::screens::automations::build(window, cx)
            .downcast::<ui::Shell>()
            .expect("automations fixture shell")
    })?;
    let window = window.into();
    cx.capture_screenshot(window)?;
    for (index, step) in recording["steps"]
        .as_array()
        .context("steps")?
        .iter()
        .enumerate()
    {
        let x = step["at"]["x"].as_f64().context("pointer x")? as f32;
        let y = step["at"]["y"].as_f64().context("pointer y")? as f32;
        cx.update_window(window, |_, window, cx| {
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(x), px(y)),
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                }),
                cx,
            );
        })?;
        cx.advance_clock(Duration::from_millis(
            step["waitMs"].as_u64().context("waitMs")?,
        ));
        cx.run_until_parked();
        let image = cx.capture_screenshot(window)?;
        let scale = image.width() as f32 / 1280.;
        for sample in recording["result"]["dom"][index]["pixels"]
            .as_array()
            .context("recorded pixels")?
        {
            let x = sample["x"].as_f64().context("sample x")? as f32;
            let y = sample["y"].as_f64().context("sample y")? as f32;
            let expected: [u8; 3] = serde_json::from_value(sample["rgb"].clone())?;
            let actual = image.get_pixel((x * scale) as u32, (y * scale) as u32).0;
            ensure!(
                (0..3).all(|channel| actual[channel].abs_diff(expected[channel]) <= 1),
                "step {index}, pixel ({x}, {y}): {actual:?} != {expected:?}"
            );
        }
        let icon = &recording["result"]["dom"][index]["icon"];
        let [x, y, w, h] =
            ["x", "y", "w", "h"].map(|key| icon["bbox"][key].as_f64().expect("icon bounds") as f32);
        let bounds = |image: &image::RgbaImage, (x, y, w, h): (f32, f32, f32, f32)| {
            let scale = image.width() as f32 / 1280.;
            ((y * scale) as u32..((y + h) * scale) as u32).flat_map(move |py| {
                ((x * scale) as u32..((x + w) * scale) as u32).map(move |px| (px, py))
            })
        };
        let boxed = bounds(&reference, (x, y, w, h));
        // refs/interactions/s035.json recorded icon bounds (461, 383, 24, 24) against 26.1029,
        // where the book emoji sits at [458.25, 378.5, 28, 33]; 26.1120 macOS Apple Color Emoji shifted to [456.25, 369.5, 28, 33].
        let mut counts = std::collections::HashMap::<[u8; 3], usize>::new();
        for (px, py) in boxed {
            let [r, g, b, _] = reference.get_pixel(px, py).0;
            *counts.entry([r, g, b]).or_default() += 1;
        }
        let mut colors: Vec<_> = counts.into_iter().collect();
        colors.sort_by_key(|&(color, n)| (std::cmp::Reverse(n), color));
        let rect = spec["texts"]
            .as_array()
            .context("texts")?
            .iter()
            .find(|t| t["text"] == "📚")
            .context("emoji rect")?["rect"]
            .as_array()
            .context("rect")?;
        let actual_box = (
            rect[0].as_f64().context("x")? as f32,
            rect[1].as_f64().context("y")? as f32,
            rect[2].as_f64().context("w")? as f32,
            rect[3].as_f64().context("h")? as f32,
        );
        let mut actual_counts = std::collections::HashMap::<[u8; 3], usize>::new();
        for (px, py) in bounds(&image, actual_box) {
            let [r, g, b, _] = image.get_pixel(px, py).0;
            *actual_counts.entry([r, g, b]).or_default() += 1;
        }
        let mut actual_colors: Vec<_> = actual_counts.into_iter().collect();
        actual_colors.sort_by_key(|&(color, n)| (std::cmp::Reverse(n), color));
        for &(expected, _) in &colors[1..4] {
            let found = bounds(&image, actual_box).any(|(px, py)| {
                let actual = image.get_pixel(px, py).0;
                (0..3).all(|channel| actual[channel].abs_diff(expected[channel]) <= 1)
            });
            if !found {
                let nearest = actual_colors
                    .iter()
                    .map(|&(color, _)| {
                        (
                            color,
                            (0..3)
                                .map(|channel| color[channel].abs_diff(expected[channel]))
                                .max()
                                .unwrap_or(0),
                        )
                    })
                    .min_by_key(|&(_, delta)| delta);
                anyhow::bail!(
                    "step {index}: icon lost its color {expected:?}; nearest {nearest:?}; first actual {:?}",
                    &actual_colors[..actual_colors.len().min(8)]
                );
            }
        }
    }
    println!("s035: hover entry and exit match the card fill, adjacent card, and unchanged icon");
    Ok(())
}
