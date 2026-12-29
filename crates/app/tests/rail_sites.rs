//! Rail `Sites` (docs/flows.md section 14.1 row 7) through the real `Root`: the click opens
//! `/sites` and the page lists `GET /websites?limit=20` from the host; a row opens
//! `/sites/:projectId` from `GET /websites/{project_id}`.
#[path = "common/mod.rs"]
mod common;

use anyhow::{Result, ensure};
use app::Route;
use app::host::ReplayHost;
use common::Fx;
use std::sync::Arc;
use std::time::Duration;
use ui::screens::sites::{AccessMode, Detail, Dialog, Load, Site, SlugCheck, Tab};

/// The rail's pinned `Sites` item (refs/home/dark@1280x832.spec.json).
const RAIL_SITES: (f32, f32) = (26., 343.);
/// The first site row, the details header's `Edit` and `Sites` (sidebar closed, 1280 wide).
const FIRST_ROW: (f32, f32) = (300., 165.);
const EDIT: (f32, f32) = (1222., 88.);
const SITES_BACK: (f32, f32) = (110., 88.);
const LAUNCH: &str = "site-000000000000000000000001";

fn load(fx: &Fx) -> Option<Load> {
    fx.read(|root, cx| root.sites_page().map(|page| page.read(cx).load.clone()))
}

fn detail(fx: &Fx) -> Option<Load<Site>> {
    fx.read(|root, cx| {
        let page = root.sites_page()?.read(cx);
        page.detail.as_ref().map(|Detail { load, .. }| load.clone())
    })
}

/// A refused read shows `Unable to load sites`; a host that answers lists the owned sites.
#[test]
fn rail_sites() -> Result<()> {
    let mut fx = Fx::new()?;
    fx.click(RAIL_SITES)?;
    ensure!(fx.route() == Route::Sites, "route {:?}", fx.route());
    ensure!(fx.shell(|s| s.selected_rail == Some("sites") && s.can_go_back && !s.new_tab));
    fx.wait("refused read", |fx| {
        matches!(load(fx), Some(Load::Failed(_)))
    })?;
    let host = ReplayHost::from_recording(include_str!("../../../fixtures/space-sites.json"))?;
    fx.root
        .update(&mut fx.cx, |root, cx| root.set_host(Arc::new(host), cx));
    fx.wait("sites listed", |fx| {
        matches!(load(fx), Some(Load::Ready(_)))
    })?;
    let titles = fx.read(|root, cx| {
        root.sites_page()
            .map(|page| page.read(cx).titles().join(", "))
            .unwrap_or_default()
    });
    ensure!(titles == "Launch page, Team handbook", "titles {titles:?}");
    fx.click_id("back")?;
    ensure!(fx.route() == Route::Home, "Back: {:?}", fx.route());
    Ok(())
}

/// A row opens the site's details; `Edit` continues it in a new chat that mentions the site;
/// the `Sites` button returns to the list.
#[test]
fn site_row_opens_details() -> Result<()> {
    let mut fx = Fx::new()?;
    let host = ReplayHost::from_recording(include_str!("../../../fixtures/site-detail.json"))?;
    fx.root
        .update(&mut fx.cx, |root, cx| root.set_host(Arc::new(host), cx));
    fx.click(RAIL_SITES)?;
    fx.wait("sites listed", |fx| {
        matches!(load(fx), Some(Load::Ready(_)))
    })?;
    fx.capture_evidence("CGX_SITES_SHOTS", "sites-list")?;
    fx.click(FIRST_ROW)?;
    ensure!(
        fx.route() == Route::Site(LAUNCH.into()),
        "route {:?}",
        fx.route()
    );
    ensure!(fx.shell(|s| s.selected_rail == Some("sites") && s.can_go_back));
    fx.wait(
        "site loaded",
        |fx| matches!(detail(fx), Some(Load::Ready(site)) if site.title == "Launch page"),
    )?;
    fx.capture_evidence("CGX_SITES_SHOTS", "site-detail")?;
    fx.click(SITES_BACK)?;
    ensure!(fx.route() == Route::Sites, "Sites: {:?}", fx.route());
    fx.click_id("back")?;
    ensure!(
        fx.route() == Route::Site(LAUNCH.into()),
        "Back: {:?}",
        fx.route()
    );
    fx.wait("site reloaded", |fx| {
        matches!(detail(fx), Some(Load::Ready(_)))
    })?;
    fx.click(EDIT)?;
    ensure!(fx.route() == Route::Home, "Edit: {:?}", fx.route());
    let prompt = fx.composer_text()?;
    ensure!(
        prompt == format!("[@Launch page](sites-project://{LAUNCH}) "),
        "prompt {prompt:?}"
    );
    Ok(())
}

#[test]
fn site_detail_tabs_paging_and_actions() -> Result<()> {
    let mut fx = Fx::new()?;
    let host = ReplayHost::from_recording(include_str!("../../../fixtures/site-detail-tabs.json"))?;
    fx.root
        .update(&mut fx.cx, |root, cx| root.set_host(Arc::new(host), cx));
    fx.click(RAIL_SITES)?;
    fx.wait("sites listed", |fx| {
        matches!(load(fx), Some(Load::Ready(_)))
    })?;
    fx.click(FIRST_ROW)?;
    fx.wait(
        "site loaded",
        |fx| matches!(detail(fx), Some(Load::Ready(site)) if site.title == "Launch page"),
    )?;
    ensure!(fx.read(|root, cx| {
        root.sites_page()
            .and_then(|page| page.read(cx).detail.as_ref().map(|d| d.tab))
            == Some(Tab::Overview)
    }));
    fx.capture_evidence("CGX_SITES_SHOTS", "site-detail-overview")?;

    fx.click_id("site-tab-database")?;
    fx.wait("database page 1 loaded", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(|d| {
                    matches!(&d.database, Load::Ready(db) if db.items.len() == 3 && d.database_paging.page == 1)
                })
        })
    })?;
    fx.capture_evidence("CGX_SITES_SHOTS", "site-detail-database")?;

    fx.click_id("site-db-next")?;
    fx.wait("database page 2 loaded", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(|d| {
                    matches!(&d.database, Load::Ready(db) if db.items.len() == 1 && db.items[0].name == "audit_logs" && d.database_paging.page == 2)
                })
        })
    })?;

    fx.click_id("site-db-prev")?;
    fx.wait("database page 1 restored", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(|d| {
                    matches!(&d.database, Load::Ready(db) if db.items.len() == 3 && db.items[0].name == "users" && d.database_paging.page == 1)
                })
        })
    })?;

    fx.click_id("site-tab-plugins")?;
    fx.wait("plugins loaded", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(|d| matches!(&d.plugins, Load::Ready(items) if items.len() == 2))
        })
    })?;
    fx.capture_evidence("CGX_SITES_SHOTS", "site-detail-plugins")?;

    fx.click_id("site-tab-scheduled")?;
    fx.wait("automations loaded", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(|d| matches!(&d.automations, Load::Ready(items) if items.len() == 1))
        })
    })?;
    fx.capture_evidence("CGX_SITES_SHOTS", "site-detail-scheduled")?;

    fx.click_id("site-auto-run-auto-1")?;
    fx.wait("run notice shown", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .and_then(|d| d.notice.as_ref())
                .is_some_and(|n| !n.is_error && n.message == "Scheduled task started.")
        })
    })?;

    fx.click_id("site-auto-toggle-auto-1")?;
    fx.wait("automation paused", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(
                    |d| matches!(&d.automations, Load::Ready(items) if items[0].is_paused()),
                )
        })
    })?;

    fx.click_id("site-auto-toggle-auto-1")?;
    fx.wait("automation resumed", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(
                    |d| matches!(&d.automations, Load::Ready(items) if !items[0].is_paused()),
                )
        })
    })?;

    Ok(())
}

#[test]
fn site_detail_share_url_and_settings() -> Result<()> {
    let mut fx = Fx::new()?;
    let host =
        ReplayHost::from_recording(include_str!("../../../fixtures/site-detail-share.json"))?;
    fx.root
        .update(&mut fx.cx, |root, cx| root.set_host(Arc::new(host), cx));
    fx.click(RAIL_SITES)?;
    fx.wait("sites listed", |fx| {
        matches!(load(fx), Some(Load::Ready(_)))
    })?;
    fx.click(FIRST_ROW)?;
    fx.wait(
        "site loaded",
        |fx| matches!(detail(fx), Some(Load::Ready(site)) if site.title == "Launch page"),
    )?;

    ensure!(
        fx.cx
            .debug_bounds(fx.window, "site-settings-card")?
            .is_some()
    );
    fx.click_id("site-share-toggle")?;
    fx.wait("share dialog open", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(|d| d.active_dialog == Some(Dialog::Share))
        })
    })?;
    fx.advance(Duration::from_millis(250))?;
    fx.capture_evidence("CGX_SITES_SHOTS", "site-share-dialog")?;

    fx.click_id("site-share-mode-workspace")?;
    fx.wait("workspace access saved", |fx| {
        matches!(detail(fx), Some(Load::Ready(site)) if site.sharing.access_mode == AccessMode::Workspace)
    })?;
    fx.click_id("site-share-mode-internet")?;
    fx.wait("internet access saved", |fx| {
        matches!(detail(fx), Some(Load::Ready(site)) if site.sharing.access_mode == AccessMode::Internet)
    })?;

    fx.click_id("site-share-invite-input")?;
    fx.type_text("bad@")?;
    fx.click_id("site-share-invite-send")?;
    fx.wait("invalid invite error", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .and_then(|d| d.share_status.as_ref())
                .is_some_and(|n| n.is_error && n.message == "Enter a valid email address.")
        })
    })?;
    fx.click_id("site-share-invite-input")?;
    fx.keys("cmd-a backspace")?;
    fx.type_text("maya@example.com")?;
    fx.click_id("site-share-invite-send")?;
    fx.wait("invite added", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(|d| {
                    d.share_invites.len() == 1 && d.share_invites[0].recipient == "maya@example.com"
                })
        })
    })?;

    fx.click_id("site-share-copy-link")?;
    fx.wait("link copied", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(|d| d.copied)
        })
    })?;
    fx.click_id("site-share-close")?;
    fx.wait("share dialog closed", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(|d| d.active_dialog.is_none())
        })
    })?;

    fx.click_id("site-settings-toggle")?;
    fx.wait("settings dialog open", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(|d| d.active_dialog == Some(Dialog::Settings))
        })
    })?;
    fx.advance(Duration::from_millis(250))?;
    fx.capture_evidence("CGX_SITES_SHOTS", "site-settings-dialog")?;

    fx.click_id("site-settings-name-input")?;
    fx.keys("cmd-a backspace")?;
    fx.click_id("site-settings-save-name")?;
    fx.wait("blank title error", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .and_then(|d| d.settings_status.as_ref())
                .is_some_and(|n| n.is_error && n.message == "Enter a site name.")
        })
    })?;
    fx.click_id("site-settings-name-input")?;
    fx.keys("cmd-a backspace")?;
    fx.type_text("My Portfolio Site")?;
    fx.click_id("site-settings-save-name")?;
    fx.wait(
        "title updated",
        |fx| matches!(detail(fx), Some(Load::Ready(site)) if site.title == "My Portfolio Site"),
    )?;
    fx.click_id("site-analytics-toggle")?;
    fx.wait(
        "analytics toggled off",
        |fx| matches!(detail(fx), Some(Load::Ready(site)) if !site.analytics_enabled),
    )?;

    fx.click_id("site-settings-change-url")?;
    fx.wait("change url dialog open", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(|d| d.active_dialog == Some(Dialog::ChangeUrl))
        })
    })?;

    fx.click_id("site-url-input")?;
    fx.keys("cmd-a backspace")?;
    fx.type_text("taken-name")?;
    fx.advance(Duration::from_millis(250))?;
    fx.wait("taken slug detected", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(|d| {
                    matches!(&d.url_check, SlugCheck::Unavailable { slug, reason } if slug == "taken-name" && reason == "Already taken")
                })
        })
    })?;
    fx.click_id("site-url-save")?;
    ensure!(fx.read(|root, cx| {
        root.sites_page()
            .and_then(|page| page.read(cx).detail.as_ref())
            .is_some_and(|d| {
                !d.url_saving
                    && d.url_error.is_none()
                    && matches!(&d.load, Load::Ready(site) if site.slug == "launch")
            })
    }));

    fx.click_id("site-url-input")?;
    fx.keys("cmd-a backspace")?;
    fx.type_text("my-portfolio")?;
    fx.advance(Duration::from_millis(250))?;
    fx.wait("available slug detected", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(|d| matches!(&d.url_check, SlugCheck::Available(slug) if slug == "my-portfolio"))
        })
    })?;
    fx.capture_evidence("CGX_SITES_SHOTS", "site-url-dialog")?;

    fx.click_id("site-url-save")?;
    fx.wait("slug updated and dialog closed", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(|d| {
                    d.active_dialog.is_none()
                        && matches!(&d.load, Load::Ready(site) if site.slug == "my-portfolio" && site.live_url.as_deref() == Some("https://my-portfolio.example.invalid"))
                })
        })
    })?;

    fx.click_id("site-share-toggle")?;
    fx.wait("share dialog reopened", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(|d| d.active_dialog == Some(Dialog::Share))
        })
    })?;
    fx.click_id("site-share-close")?;
    fx.wait("share dialog closed again", |fx| {
        fx.read(|root, cx| {
            root.sites_page()
                .and_then(|page| page.read(cx).detail.as_ref())
                .is_some_and(|d| d.active_dialog.is_none())
        })
    })?;

    Ok(())
}
