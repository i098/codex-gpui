#![cfg(target_os = "macos")]
use crate::common;

use anyhow::Result;
use common::Fx;
use std::time::Duration;

#[test]
fn fullscreen_controls_move_and_restore_without_losing_history() -> Result<()> {
    let mut fx = Fx::new()?;
    fx.cx.update_window(fx.window, |_, window, _| {
        window.toggle_fullscreen();
        window.refresh();
    })?;
    fx.capture_evidence("CGX_FULLSCREEN_PROOF", "fullscreen-rest")?;
    fx.cx.update_window(fx.window, |_, window, _| {
        window.toggle_fullscreen();
        window.refresh();
    })?;
    fx.click(common::RAIL_SCHEDULED)?;
    assert_eq!(fx.route(), app::Route::Scheduled);
    fx.cx.update_window(fx.window, |_, window, _| {
        window.toggle_fullscreen();
        window.refresh();
    })?;
    fx.advance(Duration::ZERO)?;
    fx.click((22., 22.))?;
    assert!(!fx.sidebar_open());
    fx.click((58., 23.))?;
    assert_eq!(fx.route(), app::Route::Home);
    fx.capture_evidence("CGX_FULLSCREEN_PROOF", "fullscreen")?;
    fx.cx.update_window(fx.window, |_, window, _| {
        window.toggle_fullscreen();
        window.refresh();
    })?;
    fx.advance(Duration::ZERO)?;
    fx.click_id("forward")?;
    assert_eq!(fx.route(), app::Route::Scheduled);
    fx.capture_evidence("CGX_FULLSCREEN_PROOF", "windowed-restored")?;
    Ok(())
}
