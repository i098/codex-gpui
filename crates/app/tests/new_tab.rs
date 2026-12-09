//! PANEL-20: the side panel's `New tab` button opens the `New tab` page, and a pick
//! replaces that tab with the tab it opens, as the original's `thread-side-panel-new-tab`.
mod common;

use anyhow::Result;
use app::SidePanel;
use common::*;
use std::path::Path;
use ui::screens::diff::panel::OpenFile;

#[test]
fn proxy() {
    proxy_child();
}

#[test]
fn new_tab_page_opens_a_picked_tab() -> Result<()> {
    common::skip_unless_macos!("new_tab");
    let mut fx = Fx::captured("dark", (1280., 832.), script(None, |_| {})?)?;
    fx.click(fx.at("home", "Add a subtract")?)?;
    fx.wait_thread(SUBTRACT)?;
    // The titlebar's `New tab` button, shown while no side panel is open.
    fx.click((1258., 22.))?;
    fx.wait("new tab", |fx| {
        fx.read(|r, _| r.side_tabs() == [SidePanel::NewTab])
    })?;
    let proof = Path::new(env!("CARGO_TARGET_TMPDIR"));
    fx.shot()?.save(proof.join("new-tab.png"))?;
    // `Browser`, beside `Side chat` in the first row, replaces the `New tab` tab.
    fx.click((1116., 131.))?;
    fx.wait("browser tab", |fx| {
        fx.read(|r, _| matches!(r.side_tabs(), [SidePanel::Browser(_)]))
    })?;
    // The strip's `New tab` button opens the page after the other tabs.
    fx.click((928., 21.))?;
    fx.wait("strip new tab", |fx| {
        fx.read(|r, _| matches!(r.side_tabs(), [SidePanel::Browser(_), SidePanel::NewTab]))
    })?;
    // From a `File` tab, which draws no animation frames, open another `New tab`.
    fx.action(Box::new(OpenFile {
        path: concat!(env!("CARGO_MANIFEST_DIR"), "/tests/new_tab.rs").into(),
        line: None,
    }))?;
    fx.wait("file tab", |fx| {
        fx.read(|r, _| matches!(r.side_panel(), Some(SidePanel::File(_))))
    })?;
    // The strip's `New tab` button opens a fresh page in the existing `New tab` tab.
    fx.click((1183., 22.))?;
    fx.wait("new tab after file", |fx| {
        fx.read(|r, _| r.side_panel() == Some(SidePanel::NewTab))
    })?;
    // The page measures its width in paint: its first frames must already show the two columns
    // that clicks hit, not keep one column until something else redraws the window.
    let shot = fx.shot()?;
    fx.cx
        .update_window(fx.window, |_, window, _| window.refresh())?;
    assert!(
        shot == fx.shot()?,
        "the New tab page changed its columns on a redraw"
    );
    Ok(())
}
