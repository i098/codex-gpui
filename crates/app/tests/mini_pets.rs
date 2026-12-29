//! Settings ▸ Mini & Pets through the real `Root`: pick a pet, open Customize, and pick
//! `None`, which hides the preview as the original does.
#[path = "common/mod.rs"]
mod common;

use anyhow::{Context as _, Result, ensure};
use common::Fx;

#[test]
fn proxy() {
    common::proxy_child();
}

fn shot(fx: &mut Fx, name: &str) -> Result<()> {
    fx.capture_evidence("CGX_MINI_PETS_EVIDENCE", name)
}

#[test]
fn choose_customize_and_hide() -> Result<()> {
    let mut fx = Fx::new()?;
    let link = app::deep_link::parse("codex://pets/install").context("link")?;
    let root = fx.root.clone();
    fx.cx.update_window(fx.window, |_, window, cx| {
        root.update(cx, |root, cx| root.open_deep_link(&link, window, cx));
    })?;
    fx.wait("pet grid", |fx| fx.visible_id("pets-tile-dewey"))?;
    ensure!(
        fx.visible_id("pets-customize"),
        "the default pet shows its preview"
    );
    shot(&mut fx, "page")?;

    fx.click_id("pets-tile-dewey")?;
    fx.click_id("pets-customize")?;
    fx.wait("Customize dialog", |fx| {
        fx.visible_id("pets-customize-dialog")
    })?;
    shot(&mut fx, "customize")?;
    fx.keys("escape")?;
    fx.wait("dialog closed", |fx| {
        !fx.visible_id("pets-customize-dialog")
    })?;

    fx.click_id("pets-tile-none")?;
    fx.wait("preview hidden", |fx| !fx.visible_id("pets-customize"))?;
    shot(&mut fx, "none")?;
    Ok(())
}
