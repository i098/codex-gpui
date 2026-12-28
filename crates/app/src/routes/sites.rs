use crate::host::Request;
use crate::*;
use gpui::Div;
use ui::OpenSites;
use ui::screens::sites::{self, Event, Load, Page, Tab};

pub(super) fn actions(root: Div, cx: &mut Context<Root>) -> Div {
    root.on_action(
        cx.listener(|this, _: &OpenSites, window, cx| this.navigate(Route::Sites, window, cx)),
    )
}

/// `/sites`, or a row's `/sites/:projectId` when `site` is set.
pub(super) fn page(
    root: &mut Root,
    site: Option<String>,
    window: &mut Window,
    cx: &mut Context<Root>,
) -> Entity<Shell> {
    let clock = root.clock.unwrap_or(crate::Clock {
        utc_offset: crate::utc_offset(),
        pinned_now: None,
        elapsed_since: None,
    });
    let page = cx.new(|_| match site {
        Some(id) => Page::detail(clock, id),
        None => Page::new(clock),
    });
    cx.subscribe_in(&page, window, |this, page, event: &Event, window, cx| {
        match event {
            Event::Refresh => this.load_sites(page.clone(), cx),
            Event::Open(id) => this.navigate(Route::Site(id.clone()), window, cx),
            // The original's `Edit` continues the site in a chat that mentions it.
            Event::Edit(site) => this.plugin_prefill(
                &format!("[@{}](sites-project://{}) ", site.title, site.id),
                window,
                cx,
            ),
            Event::SelectTab(tab) => {
                page.update(cx, |page, cx| {
                    page.select_tab(*tab);
                    page.clear_notice();
                    cx.notify();
                });
                this.ensure_site_tab_loaded(page.clone(), *tab, false, cx);
            }
            Event::RetryTab(tab) => {
                this.ensure_site_tab_loaded(page.clone(), *tab, true, cx);
            }
            Event::DatabaseNext => {
                let next_cursor =
                    page.read(cx)
                        .detail
                        .as_ref()
                        .and_then(|detail| match &detail.database {
                            Load::Ready(db) => db.next_cursor.clone(),
                            _ => None,
                        });
                if let Some(cursor) = next_cursor {
                    page.update(cx, |page, cx| {
                        if let Some(detail) = &mut page.detail {
                            detail.database_paging.push_next(cursor);
                        }
                        cx.notify();
                    });
                    this.load_site_database(page.clone(), cx);
                }
            }
            Event::DatabasePrev => {
                let moved = page.update(cx, |page, cx| {
                    let moved = page
                        .detail
                        .as_mut()
                        .is_some_and(|detail| detail.database_paging.pop_prev());
                    if moved {
                        cx.notify();
                    }
                    moved
                });
                if moved {
                    this.load_site_database(page.clone(), cx);
                }
            }
            Event::RunAutomation {
                site_id,
                automation_id,
            } => this.run_site_automation(page.clone(), site_id.clone(), automation_id.clone(), cx),
            Event::ToggleAutomation {
                site_id,
                automation_id,
                pause,
            } => this.toggle_site_automation(
                page.clone(),
                site_id.clone(),
                automation_id.clone(),
                *pause,
                cx,
            ),
        }
    })
    .detach();
    root.load_sites(page.clone(), cx);
    root.sites_page = Some(page.clone());
    sites::shell(page, cx)
}

/// The original's sites queries (`appgen-sites-query`): the owned list's first page, or one site.
fn request(url: String) -> Request {
    http_request("GET", url)
}

fn http_request(method: &str, url: String) -> Request {
    Request::Http(json!({
        "url": url,
        "method": method,
        "headers": {
            "OAI-Language": "en-US",
            "X-OpenAI-Attach-Auth": "1",
            "X-OpenAI-Attach-Desktop-Surface": "1",
            "X-OpenAI-Attach-Integrity-State": "1",
            "originator": "Codex Desktop",
        },
        "returnErrorResponse": true,
    }))
}

impl Root {
    pub(crate) fn load_sites(&self, page: Entity<Page>, cx: &mut Context<Self>) {
        let (generation, url) = page.update(cx, |page, cx| {
            page.generation += 1;
            page.set_loading();
            cx.notify();
            (page.generation, page.url())
        });
        let host = self.host.clone();
        let read = cx.background_spawn(async move {
            host.fetch(&request(url))
                .and_then(|response| host::json_body(&response))
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |_, cx| {
            let body = read.await;
            page.update(cx, |page, cx| {
                if page.generation == generation {
                    page.set_body(body);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn ensure_site_tab_loaded(
        &self,
        page: Entity<Page>,
        tab: Tab,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        let needs_load = page
            .read(cx)
            .detail
            .as_ref()
            .is_some_and(|detail| match tab {
                Tab::Overview => false,
                Tab::Database => force || !matches!(detail.database, Load::Ready(_)),
                Tab::Plugins => force || !matches!(detail.plugins, Load::Ready(_)),
                Tab::Scheduled => force || !matches!(detail.automations, Load::Ready(_)),
            });
        if !needs_load {
            return;
        }
        match tab {
            Tab::Overview => {}
            Tab::Database => self.load_site_database(page, cx),
            Tab::Plugins => self.load_site_plugins(page, cx),
            Tab::Scheduled => self.load_site_automations(page, cx),
        }
    }

    fn load_site_database(&self, page: Entity<Page>, cx: &mut Context<Self>) {
        let Some((generation, url)) = page.update(cx, |page, cx| {
            let next = page.set_database_loading();
            cx.notify();
            next
        }) else {
            return;
        };
        let host = self.host.clone();
        let read = cx.background_spawn(async move {
            host.fetch(&request(url))
                .and_then(|response| host::json_body(&response))
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |_, cx| {
            let body = read.await;
            page.update(cx, |page, cx| {
                page.set_database(generation, body);
                cx.notify();
            });
        })
        .detach();
    }

    fn load_site_plugins(&self, page: Entity<Page>, cx: &mut Context<Self>) {
        let Some((generation, url)) = page.update(cx, |page, cx| {
            let next = page.set_plugins_loading();
            cx.notify();
            next
        }) else {
            return;
        };
        let host = self.host.clone();
        let read = cx.background_spawn(async move {
            host.fetch(&request(url))
                .and_then(|response| host::json_body(&response))
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |_, cx| {
            let body = read.await;
            page.update(cx, |page, cx| {
                page.set_plugins(generation, body);
                cx.notify();
            });
        })
        .detach();
    }

    fn load_site_automations(&self, page: Entity<Page>, cx: &mut Context<Self>) {
        let Some((generation, url)) = page.update(cx, |page, cx| {
            let next = page.set_automations_loading();
            cx.notify();
            next
        }) else {
            return;
        };
        let host = self.host.clone();
        let read = cx.background_spawn(async move {
            host.fetch(&request(url))
                .and_then(|response| host::json_body(&response))
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |_, cx| {
            let body = read.await;
            page.update(cx, |page, cx| {
                page.set_automations(generation, body);
                cx.notify();
            });
        })
        .detach();
    }

    fn run_site_automation(
        &self,
        page: Entity<Page>,
        site_id: String,
        automation_id: String,
        cx: &mut Context<Self>,
    ) {
        let url = format!(
            "/websites/{}/automations/{}/run",
            sites::encode_segment(&site_id),
            sites::encode_segment(&automation_id)
        );
        let id = automation_id.clone();
        page.update(cx, |page, cx| {
            page.set_automation_running(&id, true);
            page.clear_notice();
            cx.notify();
        });
        let host = self.host.clone();
        let run = cx.background_spawn(async move {
            host.fetch(&http_request("POST", url))
                .and_then(|response| host::json_body(&response))
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |_, cx| {
            let result = run.await;
            page.update(cx, |page, cx| {
                page.set_automation_running(&automation_id, false);
                match result {
                    Ok(_) => page.set_notice("Scheduled task started.", false),
                    Err(error) => {
                        page.set_notice(format!("Could not start scheduled task: {error}"), true)
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_site_automation(
        &self,
        page: Entity<Page>,
        site_id: String,
        automation_id: String,
        pause: bool,
        cx: &mut Context<Self>,
    ) {
        let action = if pause { "pause" } else { "resume" };
        let url = format!(
            "/websites/{}/automations/{}/{action}",
            sites::encode_segment(&site_id),
            sites::encode_segment(&automation_id)
        );
        let host = self.host.clone();
        let run = cx.background_spawn(async move {
            host.fetch(&http_request("POST", url))
                .and_then(|response| host::json_body(&response))
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |_, cx| {
            let result = run.await;
            page.update(cx, |page, cx| {
                match result {
                    Ok(_) => {
                        let next_status = if pause { "paused" } else { "active" };
                        page.set_automation_status(&automation_id, next_status);
                        let msg = if pause {
                            "Scheduled task paused."
                        } else {
                            "Scheduled task resumed."
                        };
                        page.set_notice(msg, false);
                    }
                    Err(error) => {
                        page.set_notice(format!("Could not update scheduled task: {error}"), true)
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
