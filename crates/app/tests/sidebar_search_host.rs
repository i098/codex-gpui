use crate::common;

use anyhow::{Context as _, Result, ensure};
use app::host::Host as _;
use common::{Fx, open_recorded_sidebar_search};
use serde_json::{Value, json};

#[test]
fn sidebar_search_host_serves_statsig_bootstrap_without_recording_search_request() -> Result<()> {
    let host = common::SidebarSearchHost::recorded()?;
    let request = app::host::Request::Http(json!({
        "url": "/wham/statsig/bootstrap",
        "method": "POST",
    }));
    let response = host.fetch(&request)?;
    ensure!(response["status"] == 200, "unexpected status: {response}");
    let body = app::host::json_body(&response)?;
    let payload: Value = serde_json::from_str(
        body["statsigPayload"]
            .as_str()
            .context("missing statsigPayload")?,
    )?;
    ensure!(
        payload["feature_gates"]["4039078146"]["value"] == true,
        "activity gate missing: {payload}"
    );
    ensure!(
        host.requests.lock().unwrap().is_empty(),
        "statsig bootstrap must not count as a /global/search request"
    );
    Ok(())
}

#[test]
fn live_sidebar_search_keeps_bell_and_skips_space_error_on_typing() -> Result<()> {
    let mut fx = Fx::with(
        "dark",
        (1440., 900.),
        Some("sessions/sidebar-math-search.jsonl"),
        |_| {},
    )?;
    open_recorded_sidebar_search(&mut fx)?;
    fx.wait("activity bell under SidebarSearchHost", |fx| {
        fx.read(|root, cx| root.sidebar().read(cx).activity_available)
    })?;
    let has_space_error = fx.read(|root, cx| {
        root.command_menu().is_some_and(|menu| {
            menu.read(cx)
                .describe()
                .iter()
                .flat_map(|(_, rows)| rows)
                .any(|(label, _)| label.contains("Could not search Space"))
        })
    });
    ensure!(
        !has_space_error,
        "live search showed Space error without a Space search failure"
    );
    Ok(())
}
