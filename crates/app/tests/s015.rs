//! Replays S015 (TH-097 command row expand, TH-122 approval keys) from the original renderer
//! recording `refs/interactions/s015.json`.

use crate::common;

use anyhow::{Context as _, Result, ensure};
use common::{Fx, ROOT, SUBTRACT, changed};
use image::RgbaImage;
use serde_json::{Value, json};
use std::{fs, time::Duration};

const COMMAND: &str = "python3 -c 'from src.math import subtract; print(subtract(5, 3))'";
/// The transcript above the composer (whose model spinner animates).
const TRANSCRIPT: [f32; 4] = [340., 44., 936., 640.];

#[test]
fn proxy() {
    common::proxy_child();
}

fn rect(value: &Value) -> [f32; 4] {
    let n = |key| value[key].as_f64().unwrap() as f32;
    [n("x"), n("y"), n("w"), n("h")]
}

/// The CSS x just past the last ink of `shot` in the CSS-px band `[x, y, w, h]`: the band's
/// right end is background.
fn ink_end(shot: &RgbaImage, [x, y, w, h]: [f32; 4]) -> f32 {
    let (x0, x1) = ((x * 2.) as u32, ((x + w) * 2.) as u32);
    let (y0, y1) = ((y * 2.) as u32, ((y + h) * 2.) as u32);
    let bg = shot.get_pixel(x1 - 1, y0);
    (x0..x1)
        .rev()
        .find(|&px| (y0..y1).any(|py| shot.get_pixel(px, py) != bg))
        .map_or(x, |px| (px + 1) as f32 / 2.)
}

fn recording() -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(format!(
        "{ROOT}/refs/interactions/s015.json"
    ))?)?)
}

/// Opens the subtract chat and its `Worked for` group, as the recording's first steps do.
fn open_group(fx: &mut Fx, steps: &[Value]) -> Result<()> {
    let row = fx.at("home", "Add a subtract")?;
    fx.click(row)?;
    fx.wait_thread(SUBTRACT)?;
    // steps[1] closes the Changes tab the original restores from a persisted atom; the port
    // keeps no tab state, so the transcript is already full width.
    assert_eq!(steps[1]["target"]["text"], "Close Changes tab");
    fx.hover((1270., 820.))?;
    for (step, (screen, label)) in steps[2..4].iter().zip([
        ("thread", "Worked for"),
        ("thread-worked", "Edited a file, read files"),
    ]) {
        assert_eq!(step["type"], "click");
        fx.click(fx.at(screen, label)?)?;
        // The `Worked for` disclosure animates open (motion::RELAXED).
        fx.advance(Duration::from_millis(400))?;
    }
    fx.hover((1270., 820.))
}

#[test]
fn command_row_expands_the_shell_card() -> Result<()> {
    if !cfg!(target_os = "macos") {
        return Ok(());
    }
    let recording = recording()?;
    let steps = recording["steps"].as_array().context("steps")?;
    let result = &recording["result"];
    let mut fx = Fx::captured("dark", (1280., 832.), common::script(None, |_| {})?)?;
    open_group(&mut fx, steps)?;
    let label = fx.rect("thread-tools", COMMAND)?;
    let row = fx.at("thread-tools", COMMAND)?;
    let recorded = rect(&result["ranHover"]["label"]["bbox"]);
    let card_left = rect(&result["ranOpen"]["card"]["bbox"])[0];
    let (dx, dy) = (label[0] - 24. - card_left, label[1] - recorded[1]);
    let from_left = |v: &Value| {
        let [x, y, w, h] = rect(v);
        [x + dx, y + dy, w, h]
    };
    let from_right = |v: &Value| {
        let [x, y, w, h] = rect(v);
        [x + dx - 24., y + dy, w, h]
    };
    let sent = fx.sent()?.len();
    let rest = fx.shot()?;
    let labels = |fx: &Fx| {
        fx.read(|r, cx| {
            r.thread()
                .unwrap()
                .read(cx)
                .activity_labels("01a13de9-70bc-7de1-8ae6-bf46ce20cb99", cx)
                .unwrap()
        })
    };
    ensure!(
        labels(&fx).contains(&COMMAND.to_owned()),
        "{:?}",
        labels(&fx)
    );

    // Hover: the label turns white, the chevron shows.
    assert_eq!(steps[4]["type"], "hover");
    assert_eq!(
        result["ranHover"]["label"]["computed"]["color"],
        "rgb(255, 255, 255)"
    );
    assert_eq!(result["ranRest"]["chevron"]["computed"]["opacity"], "0");
    fx.hover(row)?;
    let hovered = fx.shot()?;
    hovered.save(format!(
        "{}/s015-ran-hover.png",
        env!("CARGO_TARGET_TMPDIR")
    ))?;
    ensure!(
        changed(&rest, &hovered, label) > 100,
        "the command label did not brighten on hover"
    );
    // The chevron follows the label's end, which the Mac's font metrics set: a 14 px box
    // 4 px past the label's ink, at the recorded y.
    let mut chevron = from_left(&result["ranHover"]["chevron"]["bbox"]);
    let mut band = label;
    band[2] += 40.;
    chevron[0] = ink_end(&rest, band) + 4.;
    ensure!(
        changed(&rest, &hovered, chevron) > 10,
        "the chevron did not show on hover at {chevron:?}"
    );

    // Click: the shell card opens under the row, the chevron points down.
    assert_eq!(steps[5]["type"], "click");
    fx.click(row)?;
    // The card opens over 300 ms (`ease-enter`); the recording waited `waitMs` after the click.
    fx.advance(Duration::from_millis(
        steps[5]["waitMs"].as_u64().context("card waitMs")?,
    ))?;
    fx.hover((1270., 820.))?;
    let opened = fx.shot()?;
    opened.save(format!("{}/s015-ran-open.png", env!("CARGO_TARGET_TMPDIR")))?;
    let open = &result["ranOpen"];
    assert_eq!(open["header"]["expanded"], "true");
    assert_eq!(open["chevron"]["computed"]["rotate"], "90deg");
    ensure!(
        changed(&rest, &opened, chevron) > 10,
        "the chevron did not turn down"
    );
    let card = &open["card"];
    assert_eq!(
        card["computed"]["backgroundColor"],
        "rgba(255, 255, 255, 0.08)"
    );
    assert_eq!(card["computed"]["borderRadius"], "12.5px");
    let mut card_box = from_left(&card["bbox"]);
    card_box[2] -= 24.;
    ensure!(
        changed(&rest, &opened, card_box) > 2000,
        "no card at the recorded bbox"
    );
    let texts: Vec<&str> = card["texts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        texts,
        [
            "Shell",
            "$",
            "python3 -c 'from src.math import subtract; print(subtract(5, 3))'",
            "2"
        ]
    );
    for text in card["texts"].as_array().unwrap() {
        ensure!(
            changed(&rest, &opened, from_left(&text["bbox"])) > 20,
            "no text at the recorded bbox of {:?}",
            text["text"]
        );
    }
    let footer = &card["footer"];
    assert_eq!(footer["text"], "Success");
    ensure!(
        changed(&rest, &opened, from_right(&footer["textBbox"])) > 100,
        "no `Success` at the recorded bbox"
    );
    ensure!(
        changed(&rest, &opened, from_right(&footer["icon"]["bbox"])) > 10,
        "no check icon at the recorded bbox"
    );
    // The card is not an activity row: the labels are unchanged.
    ensure!(
        labels(&fx).contains(&COMMAND.to_owned()),
        "{:?}",
        labels(&fx)
    );

    // Click again: the card folds, the transcript is as before.
    assert_eq!(steps[6]["type"], "click");
    fx.click(row)?;
    fx.advance(Duration::from_millis(
        steps[6]["waitMs"].as_u64().context("card waitMs")?,
    ))?;
    fx.hover((1270., 820.))?;
    let closed = fx.shot()?;
    assert!(result["ranClosed"]["card"].is_null());
    ensure!(
        changed(&rest, &closed, TRANSCRIPT) == 0,
        "folding the card did not restore the transcript"
    );
    // The toggles send nothing; the recording's `expandRequests` hold only the original's
    // periodic `thread/resume` retries.
    assert_eq!(
        fx.sent()?.len(),
        sent,
        "the toggles sent app-server requests"
    );
    Ok(())
}

/// The recording's three approval requests, each after the answer to the one before, with
/// the replay's answers to the sends their keys cause.
fn inject_approvals(recording: &Value) -> Result<Vec<Value>> {
    let mut lines = common::script(None, |_| {})?;
    // The app opens the chat with a header read and a turns page: emit after the reply of the
    // first newest-first page `script` crafts (the one the app's exact params match).
    let at = 2 + lines
        .iter()
        .position(|v| {
            v["dir"] == "send"
                && v["msg"]["method"] == "thread/turns/list"
                && v["msg"]["params"]["threadId"] == SUBTRACT
                && v["msg"]["params"]["sortDirection"] == "desc"
        })
        .context("no thread/turns/list request")?;
    let requests = recording["steps"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["type"] == "bridge")
        .map(|s| &s["message"]["request"]);
    let mut inserted = Vec::new();
    for (request, case) in requests.zip(recording["result"]["approvals"].as_array().unwrap()) {
        let reply = &case["afterKey"]["responses"][0]["response"];
        assert_eq!(reply["id"], request["id"]);
        inserted.push(json!({ "dir": "recv", "msg": request }));
        inserted.push(json!({ "dir": "send", "msg": reply }));
    }
    lines.splice(at..at, inserted);
    lines.extend(common::exchange("thread/resume", json!({})));
    lines.extend(common::exchange("turn/start", json!({})));
    Ok(lines)
}

#[test]
fn approval_keys_answer_the_request() -> Result<()> {
    if !cfg!(target_os = "macos") {
        return Ok(());
    }
    let recording = recording()?;
    let cases = recording["result"]["approvals"].as_array().unwrap();
    let mut fx = Fx::captured("dark", (1280., 832.), inject_approvals(&recording)?)?;
    let row = fx.at("home", "Add a subtract")?;
    fx.click(row)?;
    fx.wait_thread(SUBTRACT)?;
    let composer = fx.composer();
    let pending = |fx: &Fx| fx.read(|_, cx| composer.read(cx).approval().is_some());
    // The replay emits each request as soon as the one before is answered: the card of a
    // case shows until its key, and the last one leaves no card.
    for case in cases {
        let id = case["id"].as_str().unwrap();
        let key = case["key"].as_str().unwrap();
        let draft = case["draft"].as_str().unwrap();
        fx.wait(&format!("the approval card of {id}"), |fx| pending(fx))?;
        ensure!(fx.composer_focused()?, "the composer lost focus");
        if !draft.is_empty() {
            fx.type_text(draft)?;
        }
        fx.keys(&key.to_lowercase())?;
        let decision = &case["afterKey"]["responses"][0]["response"]["result"];
        let reply = json!({ "reply": id, "result": decision });
        fx.wait(&format!("the answer to {id}"), |fx| {
            fx.sent().unwrap().contains(&reply)
        })?;
        assert_eq!(fx.composer_text()?, case["afterKey"]["composerText"]);
        if !draft.is_empty() {
            // Enter also sends the draft (the original asked `thread/resume` for it).
            fx.wait("the draft's send", |fx| {
                fx.sent()
                    .unwrap()
                    .iter()
                    .any(|m| m["method"] == "thread/resume" && m["params"]["threadId"] == SUBTRACT)
            })?;
        }
    }
    ensure!(!pending(&fx), "a card stayed after the last answer");
    Ok(())
}
