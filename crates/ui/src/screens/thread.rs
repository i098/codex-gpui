//! `thread` parity screen: the subtract thread as refs/thread shows it.

#[path = "../thread.rs"]
pub mod view;

use bridge::types::{CommandApprovalRequest, ThreadReadResponse};
use gpui::{AnyView, App, AppContext as _, Entity, Window};
use view::{Clock, ThreadView};

use super::{
    diff::panel::split_screen,
    sidebar::{EXPLAIN_THREAD, GREETING_THREAD, SUBTRACT_THREAD, fixture_sidebar, home_sidebar},
};

/// The static fixture clock stays fixed in America/Los_Angeles.
pub const CAPTURE_CLOCK: Clock = Clock {
    utc_offset: -7 * 3600,
    pinned_now: Some(1_792_080_000),
    elapsed_since: None,
};

pub fn build(window: &mut Window, cx: &mut App) -> AnyView {
    let thread = subtract_thread_beside_panel(window, cx, false, CAPTURE_CLOCK);
    let id = thread.read(cx).id().to_owned();
    split_screen(home_sidebar(cx, Some(&id)), thread, None, cx)
}

/// The recorded subtract thread (second `thread/read` of readback.jsonl, the selected Recents
/// row) on `clock`; `beside_panel` when a side panel narrows it, so its composer starts with the
/// compact footer.
pub fn subtract_thread_beside_panel(
    window: &mut Window,
    cx: &mut App,
    beside_panel: bool,
    clock: Clock,
) -> Entity<ThreadView> {
    let read: ThreadReadResponse = crate::fixture::response("readback.jsonl", "thread/read", 1);
    let composer = super::composer::thread_composer(window, cx);
    composer.update(cx, |c, cx| c.set_compact(beside_panel, cx));
    cx.new(|_| ThreadView::new(read.thread, clock, composer.into()))
}

const SUBTRACT_TURN: &str = "01a13de9-70bc-7de1-8ae6-bf46ce20cb99";
const SUBTRACT_GROUP: &str = "exec-b36c170f-716b-4216-b061-89eaa7996c91";

pub fn build_worked(window: &mut Window, cx: &mut App) -> AnyView {
    let sidebar = fixture_sidebar(
        cx,
        &[EXPLAIN_THREAD, GREETING_THREAD, SUBTRACT_THREAD],
        Some(SUBTRACT_THREAD),
    );
    let thread = subtract_thread_beside_panel(window, cx, false, CAPTURE_CLOCK);
    thread.update(cx, |view, cx| {
        view.expand_for_capture(&[SUBTRACT_TURN], cx);
    });
    split_screen(sidebar.into(), thread, None, cx)
}

pub fn build_tools(window: &mut Window, cx: &mut App) -> AnyView {
    let sidebar = fixture_sidebar(
        cx,
        &[GREETING_THREAD, SUBTRACT_THREAD, EXPLAIN_THREAD],
        Some(SUBTRACT_THREAD),
    );
    let thread = subtract_thread_beside_panel(window, cx, false, CAPTURE_CLOCK);
    thread.update(cx, |view, cx| {
        view.expand_for_capture(&[SUBTRACT_TURN, SUBTRACT_GROUP], cx);
    });
    split_screen(sidebar.into(), thread, None, cx)
}

pub fn build_code(window: &mut Window, cx: &mut App) -> AnyView {
    let sidebar = fixture_sidebar(
        cx,
        &[GREETING_THREAD, SUBTRACT_THREAD, EXPLAIN_THREAD],
        Some(GREETING_THREAD),
    );
    let mut value: serde_json::Value = crate::fixture::response("readback.jsonl", "thread/read", 0);
    let recording: serde_json::Value =
        serde_json::from_str(include_str!("../../../../refs/interactions/s008.json"))
            .expect("s008 recording");
    let item_id = recording["fixture"]["itemId"]
        .as_str()
        .expect("s008 item")
        .to_owned();
    let source = recording["fixture"]["source"]
        .as_str()
        .expect("s008 source")
        .to_owned();
    for turn in value["thread"]["turns"]
        .as_array_mut()
        .into_iter()
        .flatten()
    {
        for item in turn["items"].as_array_mut().into_iter().flatten() {
            if item["id"].as_str() == Some(item_id.as_str()) {
                item["text"] = serde_json::Value::String(source.clone());
            }
        }
    }
    let read: ThreadReadResponse = serde_json::from_value(value).expect("greeting thread");
    let composer = cx.new(|cx| crate::composer::Composer::thread(window, cx));
    let thread = cx.new(|_| ThreadView::new(read.thread, CAPTURE_CLOCK, composer.into()));
    split_screen(sidebar.into(), thread, None, cx)
}

pub fn build_approval(window: &mut Window, cx: &mut App) -> AnyView {
    let sidebar = fixture_sidebar(
        cx,
        &[GREETING_THREAD, SUBTRACT_THREAD, EXPLAIN_THREAD],
        Some(SUBTRACT_THREAD),
    );
    sidebar.update(cx, |sidebar, cx| {
        sidebar.set_awaiting_approval(SUBTRACT_THREAD, true, cx);
    });
    let recording: serde_json::Value =
        serde_json::from_str(include_str!("../../../../refs/interactions/s015.json"))
            .expect("s015 recording");
    let request: CommandApprovalRequest =
        serde_json::from_value(recording["steps"][8]["message"]["request"]["params"].clone())
            .expect("approval request");
    let approval_id = recording["steps"][8]["message"]["request"]["id"].clone();
    let composer = super::composer::thread_composer(window, cx);
    composer.update(cx, |composer, cx| {
        composer.set_approval(
            Some(crate::composer::Approval::command(approval_id, &request)),
            cx,
        );
    });
    let read: ThreadReadResponse = crate::fixture::response("readback.jsonl", "thread/read", 1);
    let thread = cx.new(|_| ThreadView::new(read.thread, CAPTURE_CLOCK, composer.into()));
    split_screen(sidebar.into(), thread, None, cx)
}
