//! Replays S014 (TH-092 grouped activity summary, TH-095 reasoning toggle) from the original
//! renderer recording `refs/interactions/s014.json`.

use crate::common;

use anyhow::{Context as _, Result, ensure};
use bridge::types::ThreadItem;
use common::{Fx, ROOT, changed};
use serde_json::{Value, json};
use std::fs;

const SUBTRACT_TURN: &str = "01a13de9-70bc-7de1-8ae6-bf46ce20cb99";
/// The transcript above the composer (whose model spinner animates).
const TRANSCRIPT: [f32; 4] = [340., 44., 936., 640.];

#[test]
fn proxy() {
    common::proxy_child();
}

const SUMMARY: &str = "Edited a file, read files, ran commands";

/// The recording's fixture: a completed reasoning item after the user message of the
/// subtract turn (the original shows no `Thought` header for it).
fn inject_reasoning(line: &mut Value) {
    let Some(turns) = line["msg"]["result"]["thread"]["turns"].as_array_mut() else {
        return;
    };
    for turn in turns.iter_mut().filter(|t| t["id"] == SUBTRACT_TURN) {
        let summary: Vec<String> =
            std::iter::once("Check the subtraction".to_owned())
                .chain((1..=12).map(|i| {
                    format!("Reasoning line {i}: subtract the second value from the first.")
                }))
                .collect();
        turn["items"].as_array_mut().unwrap().insert(
            1,
            json!({ "type": "reasoning", "id": "s014-reasoning", "summary": summary, "content": [] }),
        );
    }
}

#[test]
fn grouped_activity_matches_the_original() -> Result<()> {
    if !cfg!(target_os = "macos") {
        return Ok(());
    }
    let recording: Value =
        serde_json::from_slice(&fs::read(format!("{ROOT}/refs/interactions/s014.json"))?)?;
    let steps = recording["steps"].as_array().context("steps")?;
    let result = &recording["result"];
    let mut fx = Fx::captured(
        "dark",
        (1280., 832.),
        common::script(None, inject_reasoning)?,
    )?;
    let row = fx.at("home", "Add a subtract")?;
    fx.click(row)?;
    fx.wait_thread(common::SUBTRACT)?;
    // steps[1] closes the Changes tab the original restores from a persisted atom; the port
    // keeps no tab state, so the transcript is already full width.
    assert_eq!(steps[1]["target"]["text"], "Close Changes tab");
    fx.hover((1270., 820.))?;
    let labels = |fx: &Fx| {
        fx.read(|r, cx| {
            r.thread()
                .unwrap()
                .read(cx)
                .activity_labels(SUBTRACT_TURN, cx)
                .unwrap()
        })
    };
    let has_reasoning = fx.read(|r, cx| {
        r.thread()
            .unwrap()
            .read(cx)
            .turns()
            .iter()
            .flat_map(|t| &t.items)
            .any(|i| matches!(i, ThreadItem::Reasoning { id, .. } if id == "s014-reasoning"))
    });
    ensure!(
        has_reasoning,
        "the injected reasoning item did not reach the thread"
    );
    let sent = fx.sent()?.len();
    let collapsed = fx.shot()?;
    let summary = fx.rect("thread-worked", SUMMARY)?;
    let summary_at = fx.at("thread-worked", SUMMARY)?;
    let chevron = [summary[0] + summary[2] + 4., summary[1] + 1.25, 14., 14.];

    assert_eq!(steps[2]["target"]["text"], "Worked for 17s");
    fx.click(fx.at("thread", "Worked for")?)?;
    fx.advance(std::time::Duration::from_millis(
        steps[2]["waitMs"].as_u64().context("Worked for waitMs")?,
    ))?;
    fx.hover((1270., 820.))?;
    let opened = fx.shot()?;
    opened.save(format!(
        "{}/s014-worked-for.png",
        env!("CARGO_TARGET_TMPDIR")
    ))?;
    assert_eq!(labels(&fx)[1..], [SUMMARY]);
    ensure!(
        changed(&collapsed, &opened, summary) > 500,
        "the summary row did not appear at the captured bbox"
    );
    // TH-095: the completed reasoning item has no `Thought` header, as in the original.
    assert!(result["reasoning"]["thoughtHeader"].is_null());
    assert!(
        !labels(&fx)
            .iter()
            .any(|l| l.contains("Thought") || l.contains("Thinking")),
        "the port drew a reasoning header: {:?}",
        labels(&fx)
    );

    assert_eq!(steps[3]["type"], "hover");
    fx.hover(summary_at)?;
    let hovered = fx.shot()?;
    hovered.save(format!(
        "{}/s014-summary-hover.png",
        env!("CARGO_TARGET_TMPDIR")
    ))?;
    let hovered_summary = &result["hovered"]["rows"][0];
    assert_eq!(hovered_summary["leaves"][0]["color"], "rgb(255, 255, 255)");
    assert_eq!(hovered_summary["chevron"]["opacity"], "1");
    ensure!(
        changed(&opened, &hovered, summary) > 100,
        "the summary text did not brighten on hover"
    );
    ensure!(
        changed(&opened, &hovered, chevron) > 10,
        "the chevron did not show on hover"
    );

    assert_eq!(steps[4]["target"]["text"], SUMMARY);
    fx.click(summary_at)?;
    // The rows open over 300 ms (`ease-enter`): one frame in, the last row is still clipped.
    fx.advance(std::time::Duration::from_micros(16_667))?;
    let opening = fx.shot()?;
    opening.save(format!(
        "{}/s014-group-opening.png",
        env!("CARGO_TARGET_TMPDIR")
    ))?;
    fx.advance(std::time::Duration::from_millis(
        steps[4]["waitMs"].as_u64().context("group waitMs")?,
    ))?;
    fx.hover((1270., 820.))?;
    let expanded = fx.shot()?;
    expanded.save(format!(
        "{}/s014-group-expanded.png",
        env!("CARGO_TARGET_TMPDIR")
    ))?;
    assert_eq!(
        labels(&fx)[1..],
        [
            SUMMARY,
            "pwd; rg --files -g AGENTS.md -g math.py -g '!node_modules'",
            "Read math.py",
            "Edited math.py +4 -0",
            "python3 -c 'from src.math import subtract; print(subtract(5, 3))'",
        ]
    );
    let [x, y, ..] = fx.rect("thread-tools", "pwd; rg --files")?;
    let [_, last_y, ..] = fx.rect("thread-tools", "python3 -c")?;
    for row in 0..4 {
        let y = y + (last_y - y) / 3. * row as f32;
        ensure!(
            changed(&opened, &expanded, [x - 24., y + 0.25, 16., 16.]) > 10,
            "no icon at the captured bbox of row {row}"
        );
        ensure!(
            changed(&opened, &expanded, [x, y, 32., 16.5]) > 20,
            "no text at the captured bbox of row {row}"
        );
    }
    ensure!(
        changed(&opening, &expanded, [x, last_y, 32., 16.5]) > 20,
        "the group's rows appeared without the opening track"
    );
    assert_eq!(
        result["expandedGroup"]["rows"][0]["chevron"]["rotate"],
        "90deg"
    );
    ensure!(
        changed(&opened, &expanded, chevron) > 10,
        "the chevron did not turn down"
    );

    assert_eq!(steps[5]["target"]["text"], SUMMARY);
    fx.click(summary_at)?;
    fx.advance(std::time::Duration::from_millis(
        steps[5]["waitMs"].as_u64().context("group waitMs")?,
    ))?;
    fx.hover((1270., 820.))?;
    let closed = fx.shot()?;
    assert_eq!(labels(&fx)[1..], [SUMMARY]);
    ensure!(
        changed(&opened, &closed, TRANSCRIPT) == 0,
        "collapsing the group did not restore the transcript"
    );
    // Expanding and collapsing send nothing; the recording's `requests` hold only the
    // original's periodic `thread/resume` retries.
    assert_eq!(
        fx.sent()?.len(),
        sent,
        "the toggles sent app-server requests"
    );
    Ok(())
}
