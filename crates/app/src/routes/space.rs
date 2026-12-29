use crate::chatgpt::{self, Gate};
use crate::*;
use gpui::Div;
use ui::screens::space::{
    self, Retry, Space, SpacePage, Spaces, document::ShareRequest, library::Action,
};

mod library;
mod realtime;

/// The original's `space-list-v2` query reads at most this many pages (`FDr`).
const MAX_PAGES: usize = 20;

fn plan_has_pages(plan: &str) -> bool {
    !matches!(
        plan,
        "" | "unknown"
            | "self_serve_business_usage_based"
            | "enterprise_cbp_usage_based"
            | "enterprise_cbp_automation"
    )
}

pub(super) fn actions(root: Div, cx: &mut Context<Root>) -> Div {
    root.on_action(
        cx.listener(|this, _: &ui::OpenSpace, window, cx| this.navigate(Route::Space, window, cx)),
    )
}

pub(super) fn page(root: &mut Root, window: &mut Window, cx: &mut Context<Root>) -> Entity<Shell> {
    let (shell, page) = space::shell(cx);
    cx.subscribe(&page, |root, page, _: &Retry, cx| load(root, page, cx))
        .detach();
    cx.subscribe(&page, |root, page, _: &space::PageRetry, cx| {
        load_pages(root, page, cx)
    })
    .detach();
    cx.subscribe(&page, |root, page, _: &space::CreatePage, cx| {
        create(root, page, cx)
    })
    .detach();
    cx.subscribe(&page, |root, page, action: &Action, cx| {
        library::on_action(root, page, action, cx)
    })
    .detach();
    cx.subscribe_in(&page, window, |root, _, open: &OpenPage, window, cx| {
        root.open_page(open.clone(), false, window, cx)
    })
    .detach();
    load(root, page.clone(), cx);
    load_pages(root, page.clone(), cx);
    root.space_page = Some(page);
    shell
}

fn page_view(
    root: &Root,
    open: OpenPage,
    focus_title: bool,
    cx: &mut Context<Root>,
) -> Entity<PageView> {
    let id = open.id.clone();
    let view = cx.new(|cx| PageView::new(open.id, open.title, focus_title, cx));
    cx.subscribe(&view, |root, view, share: &ShareRequest, cx| {
        on_share(root, view, share.page_id.clone(), share.email.clone(), cx)
    })
    .detach();
    cx.observe(&view, |root, view, cx| root.sync_page_title(&view, cx))
        .detach();
    realtime::open(root, view.downgrade(), id, cx);
    view
}

fn load(root: &Root, page: Entity<SpacePage>, cx: &mut Context<Root>) {
    page.update(cx, |page, cx| page.set_spaces(Spaces::Loading, cx));
    let host = root.host.clone();
    let page = page.downgrade();
    cx.spawn(async move |_, cx| {
        let spaces = cx.background_spawn(async move { list(&*host) }).await;
        let spaces = spaces.map_or_else(
            |error| {
                eprintln!("codex-gpui: cannot load spaces: {error:#}");
                Spaces::Failed
            },
            Spaces::Ready,
        );
        page.update(cx, |page, cx| page.set_spaces(spaces, cx)).ok();
    })
    .detach();
}

/// `GET /pages?surface=private&limit=50`, following `next_cursor`, newest `last_used_at` first.
fn load_pages(root: &Root, page: Entity<SpacePage>, cx: &mut Context<Root>) {
    page.update(cx, |page, cx| page.set_pages(space::Pages::Loading, cx));
    let host = root.host.clone();
    let page = page.downgrade();
    cx.spawn(async move |_, cx| {
        let pages = cx.background_spawn(async move { pages(&*host) }).await;
        let pages = pages.map_or_else(
            |error| {
                eprintln!("codex-gpui: cannot load pages: {error:#}");
                space::Pages::Failed
            },
            space::Pages::Ready,
        );
        page.update(cx, |page, cx| page.set_pages(pages, cx)).ok();
    })
    .detach();
}

fn pages(host: &dyn host::Host) -> Result<Vec<space::Page>> {
    let mut items = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        query.append_pair("surface", "private");
        if let Some(cursor) = &cursor {
            query.append_pair("cursor", cursor);
        }
        let url = format!("/pages?{}", query.append_pair("limit", "50").finish());
        let body = host::json_body(&host.fetch(&request("GET", &url, None))?)?;
        items.extend(body["items"].as_array().cloned().unwrap_or_default());
        cursor = body["next_cursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    // shortcut: RFC 3339 strings in one format sort by time; a page with no `last_used_at` sorts last.
    items.sort_by(|a, b| b["last_used_at"].as_str().cmp(&a["last_used_at"].as_str()));
    Ok(items
        .iter()
        .filter_map(|item| {
            Some(space::Page {
                id: item["page_id"].as_str().or(item["id"].as_str())?.to_owned(),
                title: item["title"].as_str().unwrap_or_default().to_owned(),
                document_type: item["document_type"].as_str().map(str::to_owned),
            })
        })
        .collect())
}

/// `POST /pages` as the original's create flow sends it (`app-initial-6350d04672d0.js`, the
/// `idempotency_key:S,initial_blocks:[]` literal): a private, untitled, empty Page. The server
/// answers `metadata.page_id`; `idempotency_key` is the client's local page id.
// shortcut: no parent Page and no realtime edge headers; sub-pages come with #1598.
fn create_page(host: &dyn host::Host, idempotency_key: &str) -> Result<space::Page> {
    let body = json!({
        "destination": "personal_file_drive",
        "idempotency_key": idempotency_key,
        "initial_blocks": [],
        "title": "",
    });
    let created = host::json_body(&host.fetch(&request("POST", "/pages", Some(body)))?)?;
    let id = created["metadata"]["page_id"]
        .as_str()
        .context("POST /pages answered no metadata.page_id")?;
    Ok(space::Page {
        id: id.to_owned(),
        title: String::new(),
        document_type: created["metadata"]["document_type"]
            .as_str()
            .map(str::to_owned),
    })
}

impl Root {
    /// The original's `pagesEnabled` with a space account: ChatGPT sign-in, a plan with Pages
    /// and gate `2200939124`.
    /// Blocks on HTTP: call off the UI thread.
    pub(crate) fn pages_enabled(host: &dyn host::Host, account: Option<&Account>) -> bool {
        let Some(Account::Chatgpt { plan_type, .. }) = account else {
            return false;
        };
        if !plan_has_pages(plan_type) {
            return false;
        }
        let Some(identity) = host.identity() else {
            return false;
        };
        host.fetch(&chatgpt::bootstrap_request(
            &identity.device_id,
            Some(&identity),
        ))
        .and_then(|response| chatgpt::payload(host::json_body(&response)?))
        .is_ok_and(|payload| Gate::Pages.enabled(&payload))
    }

    /// `New page`: creates a private Page and opens it in place of the `New tab` tab, with the
    /// cursor in its title.
    pub(crate) fn new_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.creating_page, true) {
            return;
        }
        let host = self.host.clone();
        cx.spawn_in(window, async move |this, cx| {
            let key = uuid::Uuid::new_v4().to_string();
            let created = cx
                .background_spawn(async move { create_page(&*host, &key) })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.creating_page = false;
                match created {
                    Ok(created) => {
                        let open = OpenPage {
                            id: created.id.clone(),
                            title: created.title.clone(),
                        };
                        if let Some(space) = &this.space_page {
                            space.update(cx, |space, cx| space.page_created(created, cx));
                        }
                        this.open_page(open, true, window, cx);
                    }
                    Err(error) => {
                        eprintln!("codex-gpui: cannot create page: {error:#}");
                        this.toast(Toast::danger("Could not create page"), cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn open_page(
        &mut self,
        open: OpenPage,
        created: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let layout = self.workspace_layout();
        if created {
            self.tabs.retain(|side| *side != SidePanel::NewTab);
            self.new_tab = None;
        }
        let shown = self.tabs.iter().copied().find(|side| {
            matches!(side, SidePanel::Page(key) if self
                .page_tab(*key)
                .is_some_and(|page| page.read(cx).document.id == open.id))
        });
        let side = shown.unwrap_or_else(|| {
            let key = self.next_page;
            self.next_page += 1;
            let view = page_view(self, open, created, cx);
            self.pages.push((key, view));
            self.tabs.push(SidePanel::Page(key));
            SidePanel::Page(key)
        });
        self.side = Some(side);
        self.workspace_layout = match layout {
            WorkspaceLayout::Chat if self.space_tabs => WorkspaceLayout::Full,
            WorkspaceLayout::Chat => WorkspaceLayout::Split,
            layout => layout,
        };
        if matches!(self.state.route, Route::Thread(_) | Route::Space) {
            self.sync(window, cx);
        }
    }

    fn sync_page_title(&self, view: &Entity<PageView>, cx: &mut Context<Self>) {
        let document = &view.read(cx).document;
        let (page, label) = (document.reopen(), document.tab_title());
        let index = self.tabs.iter().position(
            |side| matches!(side, SidePanel::Page(key) if self.page_tab(*key) == Some(view)),
        );
        if let (Some(index), Some(split)) = (index, &self.split) {
            split.update(cx, |split, cx| split.set_tab_label(index, label, cx));
        }
        if let Some(space) = &self.space_page {
            space.update(cx, |space, cx| space.rename_page(page, cx));
        }
    }
}

fn create(root: &Root, page: Entity<SpacePage>, cx: &mut Context<Root>) {
    let host = root.host.clone();
    let page = page.downgrade();
    cx.spawn(async move |_, cx| {
        let created = cx
            .background_spawn(async move { create_page(&*host, &uuid::Uuid::new_v4().to_string()) })
            .await;
        page.update(cx, |page, cx| match created {
            Ok(created) => page.page_created(created, cx),
            Err(error) => {
                eprintln!("codex-gpui: cannot create page: {error:#}");
                page.create_failed(cx);
            }
        })
        .ok();
    })
    .detach();
}

/// `GET /spaces/v2?limit=100`, following `next_cursor`, newest `updated_at` first.
fn on_share(
    root: &Root,
    view: Entity<PageView>,
    page_id: String,
    email: String,
    cx: &mut Context<Root>,
) {
    let host = root.host.clone();
    let view = view.downgrade();
    cx.spawn(async move |_, cx| {
        let result = cx
            .background_spawn({
                let email = email.clone();
                async move { share_page(&*host, &page_id, &email) }
            })
            .await;
        let outcome = match result {
            Ok(()) => Ok(email),
            Err(error) => {
                eprintln!("codex-gpui: cannot share page: {error:#}");
                Err("Could not send invite".to_owned())
            }
        };
        view.update(cx, |view, cx| view.set_share_result(outcome, cx))
            .ok();
    })
    .detach();
}

fn share_page(host: &dyn host::Host, page_id: &str, email: &str) -> Result<()> {
    ensure!(
        (1..=200).contains(&page_id.len())
            && page_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._~-".contains(&b)),
        "invalid Page ID"
    );
    let email = email.trim();
    ensure!(
        email.contains('@') && !email.contains(char::is_whitespace),
        "invalid email address"
    );
    let body = json!({"email": email, "role": "editor"});
    host::json_body(&host.fetch(&request(
        "POST",
        &format!("/pages/{page_id}/share"),
        Some(body),
    ))?)?;
    Ok(())
}

fn list(host: &dyn host::Host) -> Result<Vec<Space>> {
    let mut items = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        if let Some(cursor) = &cursor {
            query.append_pair("cursor", cursor);
        }
        let url = format!("/spaces/v2?{}", query.append_pair("limit", "100").finish());
        let body = host::json_body(&host.fetch(&request("GET", &url, None))?)?;
        items.extend(body["items"].as_array().cloned().unwrap_or_default());
        cursor = body["next_cursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    // shortcut: RFC 3339 strings in one format sort by time; parse them if the backend mixes offsets.
    items.sort_by(|a, b| b["updated_at"].as_str().cmp(&a["updated_at"].as_str()));
    Ok(items
        .iter()
        .filter_map(|item| {
            Some(Space {
                id: item["id"].as_str()?.to_owned(),
                name: [&item["title"], &item["name"]]
                    .into_iter()
                    .find_map(|v| v.as_str().filter(|s| !s.is_empty()))
                    .unwrap_or_default()
                    .to_owned(),
            })
        })
        .collect())
}

fn request(method: &str, url: &str, body: Option<Value>) -> host::Request {
    let mut request = json!({
        "url": url,
        "method": method,
        "headers": {
            "OAI-Language": "en-US",
            "X-OpenAI-Attach-Auth": "1",
            "X-OpenAI-Attach-Desktop-Surface": "1",
            "X-OpenAI-Attach-Integrity-State": "1",
            "originator": "Codex Desktop"
        },
        "returnErrorResponse": true
    });
    if let Some(body) = body {
        request["body"] = body.to_string().into();
        request["headers"]["Content-Type"] = "application/json".into();
    }
    host::Request::Http(request)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Recorder(Mutex<Vec<Value>>);

    impl host::Host for Recorder {
        fn fetch(&self, request: &host::Request) -> Result<Value> {
            let host::Request::Http(http) = request else {
                panic!("unexpected local request");
            };
            self.0.lock().unwrap().push(http.clone());
            Ok(
                json!({"status": 200, "body": r#"{"metadata":{"page_id":"p1","document_type":"page"}}"#}),
            )
        }
    }

    struct PagesGateOn;

    impl host::Host for PagesGateOn {
        fn identity(&self) -> Option<host::Identity> {
            Some(host::Identity {
                account_id: "workspace".into(),
                user_id: "user".into(),
                device_id: "device".into(),
            })
        }

        fn fetch(&self, _: &host::Request) -> Result<Value> {
            let payload = json!({"feature_gates": {"2200939124": {"value": true}}});
            let body = json!({"statsigPayload": payload.to_string()});
            Ok(json!({"status": 200, "body": body.to_string()}))
        }
    }

    #[test]
    fn new_page_needs_a_chatgpt_account_on_a_plan_that_has_pages() {
        let shown_on = |plan: &str| {
            let account = Account::Chatgpt {
                email: None,
                plan_type: plan.into(),
            };
            Root::pages_enabled(&PagesGateOn, Some(&account))
        };
        for plan in ["free", "plus", "promax", "business", "enterprise"] {
            assert!(shown_on(plan), "issue 1723: New page is missing on {plan}");
        }
        for plan in [
            "self_serve_business_usage_based",
            "enterprise_cbp_usage_based",
            "enterprise_cbp_automation",
            "unknown",
        ] {
            assert!(!shown_on(plan), "issue 1723: New page shows on {plan}");
        }
        assert!(!Root::pages_enabled(&PagesGateOn, Some(&Account::ApiKey)));
        assert!(!Root::pages_enabled(&PagesGateOn, None));
    }

    #[test]
    fn create_page_posts_the_original_body() -> Result<()> {
        let host = Recorder(Mutex::default());
        let page = create_page(&host, "local-1")?;
        let sent = host.0.lock().unwrap();
        assert_eq!(sent[0]["method"], "POST");
        assert_eq!(sent[0]["url"], "/pages");
        let body: Value = serde_json::from_str(sent[0]["body"].as_str().unwrap())?;
        assert_eq!(
            body,
            json!({
                "destination": "personal_file_drive",
                "idempotency_key": "local-1",
                "initial_blocks": [],
                "title": "",
            })
        );
        assert_eq!(page.id, "p1");
        assert_eq!(page.label(), "Untitled");
        assert_eq!(page.document_type.as_deref(), Some("page"));
        Ok(())
    }

    #[test]
    fn share_page_validates_and_posts_editor_invite() -> Result<()> {
        let host = Recorder(Mutex::default());
        assert!(share_page(&host, "p1/../bad", "maya@example.com").is_err());
        assert!(share_page(&host, "p1", "not-an-email").is_err());
        assert!(host.0.lock().unwrap().is_empty());

        share_page(&host, "p1", "  maya@example.com  ")?;
        let sent = host.0.lock().unwrap();
        assert_eq!(sent[0]["method"], "POST");
        assert_eq!(sent[0]["url"], "/pages/p1/share");
        let body: Value = serde_json::from_str(sent[0]["body"].as_str().unwrap())?;
        assert_eq!(body, json!({"email": "maya@example.com", "role": "editor"}));
        Ok(())
    }
}
