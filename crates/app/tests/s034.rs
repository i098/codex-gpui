use app::host_settings::Settings;
#[cfg(target_os = "macos")]
use serde_json::Value;
use serde_json::json;
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

fn scratch() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "s034-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn host_write_persists_and_failed_write_keeps_the_previous_value() -> anyhow::Result<()> {
    let dir = scratch();
    let path = dir.join("settings.json");
    fs::write(&path, r#"{"unrelated":"kept"}"#)?;
    let mut settings = Settings::load(path.clone())?;
    settings.write("mac-menu-bar-enabled", json!(false))?;
    let saved = Settings::load(path.clone())?;
    assert_eq!(saved.read_all()["mac-menu-bar-enabled"], false);
    assert_eq!(saved.read_all()["unrelated"], "kept");
    fs::remove_file(&path)?;
    fs::create_dir(&path)?;
    assert!(settings.write("mac-menu-bar-enabled", json!(true)).is_err());
    assert_eq!(settings.read_all()["mac-menu-bar-enabled"], false);
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[cfg(target_os = "macos")]
use crate::common;

#[test]
#[cfg(target_os = "macos")]
fn proxy() {
    common::proxy_child();
}

#[test]
#[cfg(target_os = "macos")]
fn recorded_switch_writes_and_back_navigation() -> anyhow::Result<()> {
    use app::Route;
    use common::*;
    use gpui::{KeyUpEvent, Keystroke, PlatformInput};

    let rec: Value = serde_json::from_str(include_str!("../../../refs/interactions/s034.json"))?;
    let reference = image::open(format!("{ROOT}/refs/settings/dark@1280x832.png"))?.into_rgba8();
    let dir = scratch();
    let path = dir.join("settings.json");
    let mut fx = Fx::captured("dark", (1280., 832.), script(None, |_| {})?)?;
    fx.cx
        .update(|cx| cx.set_global(Settings::load(path.clone()).unwrap()));
    let before = fx.sent()?.len();
    let mut writes = rec["result"]["hostRequests"].as_array().unwrap().iter();
    for (index, step) in rec["steps"].as_array().unwrap().iter().enumerate() {
        if step["type"] == "key" {
            fx.keys(step["portKey"].as_str().unwrap())?;
        } else if step["target"]["text"] == "Back" {
            fx.click_id("back")?;
        } else {
            let label = step["target"]["text"].as_str().unwrap();
            fx.click(fx.at("settings", label)?)?;
        }
        if step["target"]["text"] == "Show ChatGPT in the menu bar" {
            let request = writes.next().unwrap();
            assert_eq!(request["svc"], "settings");
            assert_eq!(request["method"], "write");
            let saved: Value = serde_json::from_slice(&fs::read(&path)?)?;
            let key = request["args"][0].as_str().unwrap();
            assert_eq!(
                saved[key], request["args"][1],
                "settings.write at step {index}"
            );
        }
        for dom in rec["result"]["dom"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["afterStep"] == index)
        {
            assert_eq!(fx.route(), Route::Settings);
            let checked = fx.cx.update(|cx| {
                cx.global::<Settings>()
                    .read_all()
                    .get("mac-menu-bar-enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(true)
            });
            assert_eq!(checked, dom["checked"] == "true", "checked at step {index}");
            fx.advance(std::time::Duration::from_millis(
                rec["focus"]["settleMs"].as_u64().unwrap(),
            ))?;
            let shot = fx.shot()?;
            let center = fx.at("settings", dom["aria"].as_str().unwrap())?;
            let bbox = &dom["bbox"];
            let left = center.0 - bbox["w"].as_f64().unwrap() as f32 / 2.;
            let top = center.1 - bbox["h"].as_f64().unwrap() as f32 / 2.;
            for (sample_index, sample) in dom["samples"].as_array().unwrap().iter().enumerate() {
                let x = (left + sample["at"][0].as_f64().unwrap() as f32
                    - bbox["x"].as_f64().unwrap() as f32)
                    * shot.width() as f32
                    / 1280.;
                let y = (top + sample["at"][1].as_f64().unwrap() as f32
                    - bbox["y"].as_f64().unwrap() as f32)
                    * shot.height() as f32
                    / 832.;
                let expected = expected_switch_rgb(
                    dom["checked"] == "true",
                    sample_index,
                    &reference,
                    x as u32,
                    y as u32,
                );
                assert_eq!(
                    &shot.get_pixel(x as u32, y as u32).0[..3],
                    &expected,
                    "switch pixel at step {index}"
                );
            }
            shot.save(dir.join(format!("step-{index}.png")))?;
        }
        if step["target"]["text"] == "Show ChatGPT in the menu bar" {
            let focused = fx
                .cx
                .update_window(fx.window, |_, window, cx| window.focused(cx))?;
            assert_eq!(
                focused.is_some(),
                rec["focus"]["pointer"]["focused"].as_bool().unwrap(),
                "pointer focus at step {index}"
            );
        }
        if index == 4 {
            let center = fx.at("settings", "Show ChatGPT in the menu bar")?;
            let sample = |shot: &image::RgbaImage| {
                shot.get_pixel(
                    (center.0 * shot.width() as f32 / 1280.) as u32,
                    ((center.1 - 11.) * shot.height() as f32 / 832.) as u32,
                )
                .0[..3]
                    .to_vec()
            };
            let blue: Vec<u8> = serde_json::from_value(rec["focus"]["ring"]["rgb"].clone())?;
            assert_ne!(sample(&fx.shot()?), blue, "pointer focus ring");
            for key in rec["focus"]["keyboard"].as_array().unwrap() {
                fx.keys(key["portKey"].as_str().unwrap())?;
                let stroke = Keystroke::parse(key["portKey"].as_str().unwrap())?;
                fx.input(PlatformInput::KeyUp(KeyUpEvent { keystroke: stroke }))?;
                let saved = Settings::load(path.clone())?;
                assert_eq!(saved.read_all()["mac-menu-bar-enabled"], key["checked"]);
                fx.advance(std::time::Duration::from_millis(
                    rec["focus"]["settleMs"].as_u64().unwrap(),
                ))?;
                let shot = fx.shot()?;
                assert_eq!(
                    sample(&shot),
                    blue,
                    "keyboard focus ring for {}",
                    key["key"]
                );
                shot.save(dir.join(format!("focus-{}.png", key["portKey"].as_str().unwrap())))?;
            }
        }
        if step["target"]["text"] == "Back" {
            assert_eq!(fx.route(), Route::Home);
            fx.cx
                .update(|cx| cx.set_global(Settings::load(path.clone()).unwrap()));
        }
    }
    assert!(writes.next().is_none());
    assert!(
        fx.sent()?[before..]
            .iter()
            .all(|r| r["method"] != "config/value/write"),
        "host settings must not be sent to the app-server"
    );
    println!(
        "S034: recorded off/on pixels, settings.write values, reload, and Back passed; screenshots: {}",
        dir.display()
    );
    Ok(())
}

fn expected_switch_rgb(
    checked: bool,
    sample_index: usize,
    reference: &image::RgbaImage,
    x: u32,
    y: u32,
) -> [u8; 3] {
    if checked {
        let px = reference.get_pixel(x, y).0;
        [px[0], px[1], px[2]]
    } else if sample_index == 0 {
        [255, 255, 255]
    } else {
        [42, 42, 42]
    }
}

#[test]
fn switch_reference_samples_match_26_1120_dark_palette() -> anyhow::Result<()> {
    let controls: serde_json::Value = serde_json::from_str(include_str!(
        "../../../refs/settings/dark@1280x832.controls.json"
    ))?;
    let rect = controls
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["label"] == "Show ChatGPT in the menu bar")
        .unwrap()["rect"]
        .as_array()
        .unwrap();
    let left = rect[0].as_f64().unwrap();
    let top = rect[1].as_f64().unwrap();
    let reference = image::open(format!(
        "{}/../../refs/settings/dark@1280x832.png",
        env!("CARGO_MANIFEST_DIR")
    ))?
    .into_rgba8();
    assert_eq!(
        expected_switch_rgb(
            true,
            0,
            &reference,
            ((left + 5.) * 2.) as u32,
            ((top + 10.) * 2.) as u32
        ),
        [255, 255, 255]
    );
    assert_eq!(
        expected_switch_rgb(
            true,
            1,
            &reference,
            ((left + 25.) * 2.) as u32,
            ((top + 10.) * 2.) as u32
        ),
        [0, 0, 0]
    );
    assert_eq!(
        expected_switch_rgb(false, 0, &reference, 0, 0),
        [255, 255, 255]
    );
    assert_eq!(
        expected_switch_rgb(false, 1, &reference, 0, 0),
        [42, 42, 42]
    );
    Ok(())
}
