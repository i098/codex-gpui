//! The native `/profile` page (the original's `appRoute: "/profile"`) through the real
//! `Root`: opened from Settings, it reads `GET /profiles/me/page`, and Back returns there.
use crate::common;

use anyhow::{Result, ensure};
use app::Route;
use app::host::ReplayHost;
use common::Fx;
use serde_json::Value;
use std::sync::Arc;
use ui::screens::profile::{Load, Page};

/// The recorded profile reads, with the exact headers `usage::http` sends (no `originator`).
fn host() -> Result<ReplayHost> {
    let mut recording: Value = serde_json::from_str(include_str!(
        "../../../fixtures/chatgpt-health-profile.json"
    ))?;
    for exchange in recording["exchanges"].as_array_mut().into_iter().flatten() {
        if let Some(headers) = exchange["request"]["request"]["headers"].as_object_mut() {
            headers.remove("originator");
        }
    }
    ReplayHost::from_recording(&recording.to_string())
}

fn load(fx: &Fx) -> Option<Load> {
    fx.read(|root, cx| {
        let page = root
            .shell()
            .read(cx)
            .main()
            .clone()
            .downcast::<Page>()
            .ok()?;
        Some(page.read(cx).load.clone())
    })
}

#[test]
fn profile_opens_from_settings_and_goes_back() -> Result<()> {
    let mut fx = Fx::new()?;
    let host = Arc::new(host()?);
    fx.root
        .update(&mut fx.cx, |root, cx| root.set_host(host, cx));
    fx.cx.update(ui::screens::settings::fixture_profile);
    fx.keys("cmd-,")?;
    fx.capture_evidence("CGX_PROFILE_EVIDENCE", "settings")?;
    fx.click(fx.settings_nav("Profile for Demo User")?)?;
    ensure!(fx.route() == Route::Profile, "route {:?}", fx.route());
    fx.wait("profile page", |fx| {
        matches!(load(fx), Some(Load::Ready(_)))
    })?;
    fx.capture_evidence("CGX_PROFILE_EVIDENCE", "profile")?;
    let Some(Load::Ready(page)) = load(&fx) else {
        unreachable!("waited for Ready");
    };
    ensure!(page.name() == "Demo User", "name {:?}", page.name());
    ensure!(page.summary.is_some() && page.insights.is_some());
    fx.click_id("back")?;
    ensure!(fx.route() == Route::Settings, "Back: {:?}", fx.route());
    Ok(())
}

#[test]
fn settings_search_matches_the_current_profile_name() -> Result<()> {
    use ui::screens::{computer_use::Load, settings::account};

    let mut fx = Fx::new()?;
    fx.cx.update(|cx| {
        cx.global_mut::<account::State>().profile = Load::Ready(account::Profile {
            name: format!("{} Rivera", "李".repeat(300)),
            ..Default::default()
        });
    });
    fx.keys("cmd-,")?;
    fx.capture_evidence("CGX_PROFILE_EVIDENCE", "long-name")?;
    fx.click_id("settings-search")?;
    fx.type_text("rivera")?;
    ensure!(fx.visible_id("settings-nav-Profile"));
    ensure!(!fx.visible_id("settings-nav-Account"));
    fx.type_text("x")?;
    ensure!(!fx.visible_id("settings-nav-Profile"));
    Ok(())
}
