//! Rail `Sites` (`/sites`): the owned sites list the original's `AppgenPage` reads from
//! `GET /websites?limit=20` (`appgen-sites-query`), and a row's `/sites/:projectId` details
//! (`appgen-site-detail-layout`) from `GET /websites/{project_id}`.

use crate::motion::{BASIC, EASE_ENTER, EASE_EXIT, HoverFade, MODERATE, reduced};
use crate::screens::settings::button;
use crate::screens::thread::view::Clock;
use crate::{EmptySidebar, OpenSites, Shell, focus, text};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement,
    Styled, Window, div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use theme::ActiveTheme as _;

pub const DATABASE_PAGE_LIMIT: usize = 10;

/// One `/websites` item; the original's zod schema `A` requires these fields.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Site {
    pub id: String,
    pub title: String,
    pub slug: String,
    pub live_url: Option<String>,
    pub updated_at: String,
    /// `suspended` hides `Visit` and disables `Edit`.
    #[serde(default)]
    pub status: Option<String>,
}

impl Site {
    fn suspended(&self) -> bool {
        self.status.as_deref() == Some("suspended")
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Load<T = Vec<Site>> {
    #[default]
    Loading,
    Ready(T),
    Failed(String),
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Tab {
    #[default]
    Overview,
    Database,
    Plugins,
    Scheduled,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Overview, Tab::Database, Tab::Plugins, Tab::Scheduled];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Overview => "Overview",
            Tab::Database => "Database",
            Tab::Plugins => "Plugins",
            Tab::Scheduled => "Scheduled",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Tab::Overview => "site-tab-overview",
            Tab::Database => "site-tab-database",
            Tab::Plugins => "site-tab-plugins",
            Tab::Scheduled => "site-tab-scheduled",
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct DatabaseTable {
    pub name: String,
    pub row_count: u64,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DatabasePage {
    pub items: Vec<DatabaseTable>,
    pub next_cursor: Option<String>,
    pub total_pages: Option<usize>,
    pub total: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Paging {
    pub page: usize,
    pub cursor: Option<String>,
    pub history: Vec<Option<String>>,
}

impl Default for Paging {
    fn default() -> Self {
        Self {
            page: 1,
            cursor: None,
            history: Vec::new(),
        }
    }
}

impl Paging {
    pub fn push_next(&mut self, next_cursor: String) {
        self.history.push(self.cursor.take());
        self.cursor = Some(next_cursor);
        self.page = self.page.saturating_add(1);
    }

    pub fn pop_prev(&mut self) -> bool {
        let Some(prev) = self.history.pop() else {
            return false;
        };
        self.cursor = prev;
        self.page = self.page.saturating_sub(1).max(1);
        true
    }

    pub fn can_prev(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn reset(&mut self) {
        self.page = 1;
        self.cursor = None;
        self.history.clear();
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct SitePlugin {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct SiteAutomation {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub schedule: Option<String>,
    #[serde(default = "default_active")]
    pub status: String,
    #[serde(default)]
    pub last_run_at: Option<String>,
}

fn default_active() -> String {
    "active".into()
}

impl SiteAutomation {
    pub fn is_paused(&self) -> bool {
        self.status.eq_ignore_ascii_case("paused")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub message: String,
    pub is_error: bool,
}

/// The `/websites` body (`{items, cursor}`); any malformed item fails the list, like `A.parse`.
pub fn sites(body: &Value) -> Result<Vec<Site>, String> {
    Vec::<Site>::deserialize(&body["items"]).map_err(|error| error.to_string())
}

/// The `/websites/{project_id}` body: one site.
pub fn site(body: &Value) -> Result<Site, String> {
    Site::deserialize(body).map_err(|error| error.to_string())
}

pub fn database_page(body: &Value) -> Result<DatabasePage, String> {
    let items = Vec::<DatabaseTable>::deserialize(&body["items"]).map_err(|e| e.to_string())?;
    let next_cursor = body
        .get("next_cursor")
        .or_else(|| body.get("cursor"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let total = body
        .get("total")
        .and_then(Value::as_u64)
        .map(|value| value as usize);
    let total_pages = body
        .get("total_pages")
        .and_then(Value::as_u64)
        .map(|value| value.max(1) as usize)
        .or_else(|| {
            let total = total? as u64;
            let limit = body
                .get("limit")
                .and_then(Value::as_u64)
                .filter(|v| *v > 0)
                .unwrap_or(DATABASE_PAGE_LIMIT as u64);
            Some(total.div_ceil(limit).max(1) as usize)
        });
    Ok(DatabasePage {
        items,
        next_cursor,
        total_pages,
        total,
    })
}

pub fn site_plugins(body: &Value) -> Result<Vec<SitePlugin>, String> {
    let source = body.get("items").unwrap_or(body);
    Vec::<SitePlugin>::deserialize(source).map_err(|error| error.to_string())
}

pub fn site_automations(body: &Value) -> Result<Vec<SiteAutomation>, String> {
    let source = body.get("items").unwrap_or(body);
    Vec::<SiteAutomation>::deserialize(source).map_err(|error| error.to_string())
}

pub fn format_row_count(count: u64) -> String {
    let digits = count.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (len - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if count == 1 {
        format!("{out} row")
    } else {
        format!("{out} rows")
    }
}

pub enum Event {
    /// `Retry` on a failed load.
    Refresh,
    /// A row opens `/sites/:projectId`.
    Open(String),
    /// The details page's `Edit`: continue the site in a new chat.
    Edit(Site),
    SelectTab(Tab),
    RetryTab(Tab),
    DatabaseNext,
    DatabasePrev,
    RunAutomation {
        site_id: String,
        automation_id: String,
    },
    ToggleAutomation {
        site_id: String,
        automation_id: String,
        pause: bool,
    },
}

/// `/sites/:projectId`: the site the page shows instead of the list.
pub struct Detail {
    pub id: String,
    pub load: Load<Site>,
    pub tab: Tab,
    pub leaving_tab: Option<Tab>,
    tab_transition: u64,
    pub database: Load<DatabasePage>,
    pub database_paging: Paging,
    pub database_generation: u64,
    pub selected_table: Option<String>,
    pub plugins: Load<Vec<SitePlugin>>,
    pub plugins_generation: u64,
    pub automations: Load<Vec<SiteAutomation>>,
    pub automations_generation: u64,
    pub running_automations: HashSet<String>,
    pub notice: Option<Notice>,
    pub leaving_notice: Option<Notice>,
    notice_transition: u64,
}

impl Detail {
    pub fn new(id: String) -> Self {
        Self {
            id,
            load: Load::Loading,
            tab: Tab::Overview,
            leaving_tab: None,
            tab_transition: 0,
            database: Load::Loading,
            database_paging: Paging::default(),
            database_generation: 0,
            selected_table: None,
            plugins: Load::Loading,
            plugins_generation: 0,
            automations: Load::Loading,
            automations_generation: 0,
            running_automations: HashSet::new(),
            notice: None,
            leaving_notice: None,
            notice_transition: 0,
        }
    }
}

pub struct Page {
    pub load: Load,
    pub detail: Option<Detail>,
    /// Bumped per load so a stale response cannot overwrite a newer one.
    pub generation: u64,
    clock: Clock,
}

impl EventEmitter<Event> for Page {}

pub fn encode_segment(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

impl Page {
    pub fn new(clock: Clock) -> Self {
        Self {
            load: Load::Loading,
            detail: None,
            generation: 0,
            clock,
        }
    }

    pub fn detail(clock: Clock, id: String) -> Self {
        Self {
            detail: Some(Detail::new(id)),
            ..Self::new(clock)
        }
    }

    /// The path this page reads: the list, or the opened site.
    pub fn url(&self) -> String {
        match &self.detail {
            Some(detail) => format!("/websites/{}", encode_segment(&detail.id)),
            None => "/websites?limit=20".into(),
        }
    }

    pub fn database_url(&self) -> Option<String> {
        let detail = self.detail.as_ref()?;
        let mut url = format!(
            "/websites/{}/database/tables?limit={DATABASE_PAGE_LIMIT}",
            encode_segment(&detail.id)
        );
        if let Some(cursor) = &detail.database_paging.cursor {
            url.push_str("&cursor=");
            url.push_str(&encode_segment(cursor));
        }
        Some(url)
    }

    pub fn plugins_url(&self) -> Option<String> {
        let detail = self.detail.as_ref()?;
        Some(format!("/websites/{}/plugins", encode_segment(&detail.id)))
    }

    pub fn automations_url(&self) -> Option<String> {
        let detail = self.detail.as_ref()?;
        Some(format!(
            "/websites/{}/automations",
            encode_segment(&detail.id)
        ))
    }

    /// Stores a response for [`Self::url`].
    pub fn set_body(&mut self, body: Result<Value, String>) {
        match &mut self.detail {
            Some(detail) => {
                detail.load = body
                    .and_then(|b| site(&b))
                    .map_or_else(Load::Failed, Load::Ready)
            }
            None => {
                self.load = body
                    .and_then(|b| sites(&b))
                    .map_or_else(Load::Failed, Load::Ready)
            }
        }
    }

    pub fn set_loading(&mut self) {
        match &mut self.detail {
            Some(detail) => detail.load = Load::Loading,
            None => self.load = Load::Loading,
        }
    }

    pub fn select_tab(&mut self, tab: Tab) {
        if let Some(detail) = &mut self.detail
            && detail.tab != tab
        {
            detail.leaving_tab = Some(detail.tab);
            detail.tab = tab;
            detail.tab_transition = detail.tab_transition.saturating_add(1);
        }
    }

    pub fn set_database_loading(&mut self) -> Option<(u64, String)> {
        let url = self.database_url()?;
        let detail = self.detail.as_mut()?;
        detail.database_generation = detail.database_generation.saturating_add(1);
        detail.database = Load::Loading;
        detail.selected_table = None;
        Some((detail.database_generation, url))
    }

    pub fn set_database(&mut self, generation: u64, body: Result<Value, String>) {
        if let Some(detail) = &mut self.detail
            && detail.database_generation == generation
        {
            detail.database = body
                .and_then(|b| database_page(&b))
                .map_or_else(Load::Failed, Load::Ready);
        }
    }

    pub fn set_plugins_loading(&mut self) -> Option<(u64, String)> {
        let url = self.plugins_url()?;
        let detail = self.detail.as_mut()?;
        detail.plugins_generation = detail.plugins_generation.saturating_add(1);
        detail.plugins = Load::Loading;
        Some((detail.plugins_generation, url))
    }

    pub fn set_plugins(&mut self, generation: u64, body: Result<Value, String>) {
        if let Some(detail) = &mut self.detail
            && detail.plugins_generation == generation
        {
            detail.plugins = body
                .and_then(|b| site_plugins(&b))
                .map_or_else(Load::Failed, Load::Ready);
        }
    }

    pub fn set_automations_loading(&mut self) -> Option<(u64, String)> {
        let url = self.automations_url()?;
        let detail = self.detail.as_mut()?;
        detail.automations_generation = detail.automations_generation.saturating_add(1);
        detail.automations = Load::Loading;
        Some((detail.automations_generation, url))
    }

    pub fn set_automations(&mut self, generation: u64, body: Result<Value, String>) {
        if let Some(detail) = &mut self.detail
            && detail.automations_generation == generation
        {
            detail.automations = body
                .and_then(|b| site_automations(&b))
                .map_or_else(Load::Failed, Load::Ready);
        }
    }

    pub fn set_automation_running(&mut self, id: &str, running: bool) {
        if let Some(detail) = &mut self.detail {
            if running {
                detail.running_automations.insert(id.to_owned());
            } else {
                detail.running_automations.remove(id);
            }
        }
    }

    pub fn set_automation_status(&mut self, id: &str, status: &str) {
        if let Some(detail) = &mut self.detail
            && let Load::Ready(items) = &mut detail.automations
            && let Some(item) = items.iter_mut().find(|item| item.id == id)
        {
            item.status = status.to_owned();
        }
    }

    pub fn set_notice(&mut self, message: impl Into<String>, is_error: bool) {
        if let Some(detail) = &mut self.detail {
            detail.leaving_notice = detail.notice.take();
            detail.notice = Some(Notice {
                message: message.into(),
                is_error,
            });
            detail.notice_transition = detail.notice_transition.saturating_add(1);
        }
    }

    pub fn clear_notice(&mut self) {
        if let Some(detail) = &mut self.detail
            && detail.notice.is_some()
        {
            detail.leaving_notice = detail.notice.take();
            detail.notice_transition = detail.notice_transition.saturating_add(1);
        }
    }

    pub fn titles(&self) -> Vec<&str> {
        match &self.load {
            Load::Ready(sites) => sites.iter().map(|site| site.title.as_str()).collect(),
            _ => Vec::new(),
        }
    }

    fn state(&self, title: &str, description: Option<&str>, cx: &App) -> gpui::Div {
        let t = cx.theme();
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(7.))
            .pt(px(44.))
            .child(text(title.to_owned(), 16., 24., 500., t.text))
            .children(
                description.map(|value| text(value.to_owned(), 13., 18.57, 430., t.text_secondary)),
            )
    }

    fn retry(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        self.action("sites-retry", "Retry", 0, window, cx, |_, cx| {
            cx.emit(Event::Refresh)
        })
        .bg(t.text_alpha_5)
    }

    fn retry_tab(&self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let id = match tab {
            Tab::Overview => "sites-retry-overview",
            Tab::Database => "sites-retry-database",
            Tab::Plugins => "sites-retry-plugins",
            Tab::Scheduled => "sites-retry-scheduled",
        };
        self.action(id, "Retry", 0, window, cx, move |_, cx| {
            cx.emit(Event::RetryTab(tab))
        })
        .bg(t.text_alpha_5)
    }

    /// A toolbar button that runs `run` on click, `Enter` or `Space`.
    fn action(
        &self,
        id: &'static str,
        label: &'static str,
        index: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Window, &mut Context<Self>) + Clone + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        self.action_dyn(SharedString::from(id), label, index, window, cx, run)
    }

    fn action_dyn(
        &self,
        id: SharedString,
        label: &'static str,
        index: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Window, &mut Context<Self>) + Clone + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        let t = cx.theme().clone();
        let handle = focus::handle(id.clone(), index, window, cx);
        let debug_id = id.clone();
        let key = run.clone();
        focus::ring(
            button(label, t.surface, Some(t.border), &t)
                .id(id)
                .debug_selector(move || debug_id.to_string())
                .role(gpui::Role::Button)
                .aria_label(label)
                .cursor_pointer(),
            &handle,
            px(12.5),
            px(2.),
            cx,
        )
        .on_click(cx.listener(move |_, _, window, cx| run(window, cx)))
        .on_key_down(cx.listener(move |_, event: &KeyDownEvent, window, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                key(window, cx);
                cx.stop_propagation();
            }
        }))
    }

    fn row(
        &self,
        index: usize,
        site: &Site,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = cx.theme().clone();
        let mut meta = vec![updated(&site.updated_at, self.clock)];
        if site.live_url.is_none() {
            meta.push("Not published".into());
        }
        let id = SharedString::from(format!("site-{}", site.id));
        let handle = focus::handle(id.clone(), 1 + index as isize, window, cx);
        let (click, key) = (site.id.clone(), site.id.clone());
        focus::ring(
            div()
                .id(id)
                .role(gpui::Role::Link)
                .aria_label(SharedString::from(site.title.clone()))
                .cursor_pointer()
                .flex()
                .flex_col()
                .gap(px(2.))
                .py(px(10.))
                .border_b_1()
                .border_color(t.border)
                .hover(|row| row.bg(t.text_alpha_5))
                .child(text(site.title.clone(), 14., 20., 500., t.text))
                .child(text(meta.join(" · "), 13., 18., 430., t.text_secondary)),
            &handle,
            px(6.),
            px(2.),
            cx,
        )
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(Event::Open(click.clone()))))
        .on_key_down(cx.listener(move |_, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "enter" {
                cx.emit(Event::Open(key.clone()));
                cx.stop_propagation();
            }
        }))
    }

    /// The details header: `Sites` back, then `Visit` (published, not suspended) and `Edit`.
    fn detail_header(
        &self,
        site: Option<&Site>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let back = self.action("site-back", "Sites", 0, window, cx, |window, cx| {
            window.dispatch_action(Box::new(OpenSites), cx)
        });
        let mut actions = div().flex().gap(px(8.));
        if let Some(site) = site {
            if let Some(url) = site.live_url.clone().filter(|_| !site.suspended()) {
                actions = actions.child(self.action(
                    "site-visit",
                    "Visit",
                    1,
                    window,
                    cx,
                    move |_, cx| cx.open_url(&url),
                ));
            }
            let edit = site.clone();
            let button = self.action("site-edit", "Edit", 2, window, cx, move |_, cx| {
                if !edit.suspended() {
                    cx.emit(Event::Edit(edit.clone()))
                }
            });
            actions = actions.child(if site.suspended() {
                button.opacity(0.5)
            } else {
                button
            });
        }
        div()
            .flex()
            .items_center()
            .justify_between()
            .pb(px(24.))
            .child(back)
            .child(actions)
    }

    fn site_details(&self, site: &Site, cx: &App) -> gpui::Div {
        let t = cx.theme();
        let address = site.live_url.clone().unwrap_or_else(|| site.slug.clone());
        let mut meta = vec![format!("Edited {}", updated(&site.updated_at, self.clock))];
        if site.suspended() {
            meta.push("Suspended".into());
        } else if site.live_url.is_none() {
            meta.push("Not published".into());
        }
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(text(site.title.clone(), 28., 36., 600., t.text))
            .child(text(address, 14., 20., 430., t.text_secondary))
            .child(text(meta.join(" · "), 13., 18., 430., t.text_secondary))
    }

    fn tab_bar(&self, active: Tab, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let t = cx.theme().clone();
        let items: Vec<_> = Tab::ALL
            .into_iter()
            .enumerate()
            .map(|(idx, tab)| {
                let is_active = tab == active;
                let handle = focus::handle(tab.id(), 10 + idx as isize, window, cx);
                let label_color = if is_active { t.text } else { t.text_secondary };
                let label_weight = if is_active { 600. } else { 450. };
                let bg = if is_active {
                    t.text_alpha_5
                } else {
                    gpui::transparent_black()
                };
                let bar_color = if is_active {
                    t.accent
                } else {
                    gpui::transparent_black()
                };
                focus::ring(
                    div()
                        .id(tab.id())
                        .debug_selector(move || tab.id().into())
                        .role(gpui::Role::Tab)
                        .aria_label(tab.label())
                        .cursor_pointer()
                        .px(px(14.))
                        .pt(px(8.))
                        .pb(px(10.))
                        .rounded_t(px(8.))
                        .bg(bg)
                        .border_b_2()
                        .border_color(bar_color)
                        .hover(|el| el.bg(t.text_alpha_5))
                        .child(text(tab.label(), 13.5, 19., label_weight, label_color)),
                    &handle,
                    px(8.),
                    px(2.),
                    cx,
                )
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Event::SelectTab(tab))))
                .on_key_down(cx.listener(move |_, event: &KeyDownEvent, _, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        cx.emit(Event::SelectTab(tab));
                        cx.stop_propagation();
                    }
                }))
                .into_any_element()
            })
            .collect();
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .mt(px(20.))
            .border_b_1()
            .border_color(t.border)
            .children(items)
    }

    fn summary_card(
        id: &'static str,
        title: &'static str,
        subtitle: String,
        target: Tab,
        index: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        let handle = focus::handle(id, index, window, cx);
        focus::ring(
            div()
                .id(id)
                .role(gpui::Role::Button)
                .aria_label(title)
                .cursor_pointer()
                .flex_1()
                .min_w(px(160.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .p(px(14.))
                .rounded(px(10.))
                .border_1()
                .border_color(t.border)
                .hover(|el| el.bg(t.text_alpha_5))
                .child(text(title, 12.5, 18., 500., t.text_secondary))
                .child(text(subtitle, 14., 20., 500., t.text)),
            &handle,
            px(10.),
            px(2.),
            cx,
        )
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(Event::SelectTab(target))))
        .on_key_down(cx.listener(move |_, event: &KeyDownEvent, _, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                cx.emit(Event::SelectTab(target));
                cx.stop_propagation();
            }
        }))
        .into_any_element()
    }

    fn render_overview(
        &self,
        site: &Site,
        detail: &Detail,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        let db_summary = match &detail.database {
            Load::Ready(page) => match page.total {
                Some(1) => "1 table".into(),
                Some(count) => format!("{count} tables"),
                None if page.next_cursor.is_none() && !detail.database_paging.can_prev() => {
                    let count = page.items.len();
                    if count == 1 {
                        "1 table".into()
                    } else {
                        format!("{count} tables")
                    }
                }
                None => match page.total_pages {
                    Some(pages) if pages > 1 => format!("{pages} pages"),
                    _ => "View tables".into(),
                },
            },
            Load::Failed(_) => "Unable to load".into(),
            Load::Loading => "Open Database tab".into(),
        };
        let plugins_summary = match &detail.plugins {
            Load::Ready(items) => {
                let count = items.len();
                format!("{count} installed")
            }
            Load::Failed(_) => "Unable to load".into(),
            Load::Loading => "Open Plugins tab".into(),
        };
        let scheduled_summary = match &detail.automations {
            Load::Ready(items) => {
                let active = items.iter().filter(|item| !item.is_paused()).count();
                format!("{active} active of {}", items.len())
            }
            Load::Failed(_) => "Unable to load".into(),
            Load::Loading => "Open Scheduled tab".into(),
        };
        let status_label = if site.suspended() {
            "Suspended"
        } else if site.live_url.is_some() {
            "Published"
        } else {
            "Draft"
        };
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .pt(px(20.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(16.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(t.border)
                    .child(text("Status", 12.5, 18., 500., t.text_secondary))
                    .child(text(status_label, 14., 20., 500., t.text)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(12.))
                    .child(Self::summary_card(
                        "site-overview-database",
                        "Database",
                        db_summary,
                        Tab::Database,
                        20,
                        window,
                        cx,
                    ))
                    .child(Self::summary_card(
                        "site-overview-plugins",
                        "Plugins",
                        plugins_summary,
                        Tab::Plugins,
                        21,
                        window,
                        cx,
                    ))
                    .child(Self::summary_card(
                        "site-overview-scheduled",
                        "Scheduled",
                        scheduled_summary,
                        Tab::Scheduled,
                        22,
                        window,
                        cx,
                    )),
            )
            .into_any_element()
    }

    fn render_database(
        &self,
        detail: &Detail,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        match &detail.database {
            Load::Loading => self
                .state("Loading database tables", None, cx)
                .into_any_element(),
            Load::Failed(error) => self
                .state("Unable to load database tables", Some(error), cx)
                .child(self.retry_tab(Tab::Database, window, cx))
                .into_any_element(),
            Load::Ready(page) if page.items.is_empty() => self
                .state(
                    "No database tables yet",
                    Some("Tables created by this site appear here."),
                    cx,
                )
                .into_any_element(),
            Load::Ready(page) => {
                let rows: Vec<_> = page
                    .items
                    .iter()
                    .enumerate()
                    .map(|(idx, table)| {
                        let is_selected =
                            detail.selected_table.as_deref() == Some(table.name.as_str());
                        let name = table.name.clone();
                        let updated_label = table
                            .updated_at
                            .as_deref()
                            .map(|at| {
                                let label = updated(at, self.clock);
                                if label.is_empty() {
                                    String::new()
                                } else {
                                    format!("Updated {label}")
                                }
                            })
                            .unwrap_or_default();
                        let border_bottom = idx + 1 < page.items.len();
                        let row_id = SharedString::from(format!("site-db-table-{}", table.name));
                        let handle = focus::handle(row_id.clone(), 30 + idx as isize, window, cx);
                        let el = focus::ring(
                            div()
                                .id(row_id)
                                .role(gpui::Role::Button)
                                .aria_label(SharedString::from(table.name.clone()))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.))
                                .px(px(14.))
                                .py(px(12.))
                                .bg(if is_selected {
                                    t.text_alpha_5
                                } else {
                                    gpui::transparent_black()
                                })
                                .hover(|row| row.bg(t.text_alpha_5))
                                .when(border_bottom, |row| row.border_b_1().border_color(t.border))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.))
                                        .min_w_0()
                                        .child(
                                            div()
                                                .size(px(20.))
                                                .rounded(px(5.))
                                                .border_1()
                                                .border_color(t.accent)
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(text("≡", 12., 14., 600., t.accent)),
                                        )
                                        .child(text(table.name.clone(), 14., 20., 500., t.text)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(20.))
                                        .child(text(
                                            format_row_count(table.row_count),
                                            13.,
                                            18.,
                                            430.,
                                            t.text_secondary,
                                        ))
                                        .when(!updated_label.is_empty(), |d| {
                                            d.child(text(
                                                updated_label,
                                                13.,
                                                18.,
                                                430.,
                                                t.text_secondary,
                                            ))
                                        })
                                        .child(text("›", 15., 18., 430., t.text_secondary)),
                                ),
                            &handle,
                            px(6.),
                            px(2.),
                            cx,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(detail) = &mut this.detail {
                                if detail.selected_table.as_deref() == Some(name.as_str()) {
                                    detail.selected_table = None;
                                } else {
                                    detail.selected_table = Some(name.clone());
                                }
                                cx.notify();
                            }
                        }));
                        el.into_any_element()
                    })
                    .collect();
                let page_label = match page.total_pages {
                    Some(total) => format!("Page {} of {total}", detail.database_paging.page),
                    None => format!("Page {}", detail.database_paging.page),
                };
                let can_prev = detail.database_paging.can_prev();
                let can_next = page.next_cursor.is_some();
                let prev_btn = self.action("site-db-prev", "Previous", 50, window, cx, |_, cx| {
                    cx.emit(Event::DatabasePrev)
                });
                let next_btn = self.action("site-db-next", "Next", 51, window, cx, |_, cx| {
                    cx.emit(Event::DatabaseNext)
                });
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .pt(px(20.))
                    .child(text("Tables", 13., 18., 500., t.text_secondary))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .rounded(px(10.))
                            .border_1()
                            .border_color(t.border)
                            .overflow_hidden()
                            .children(rows),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .pt(px(4.))
                            .child(text(page_label, 13., 18., 430., t.text_secondary))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .child(if can_prev {
                                        prev_btn
                                    } else {
                                        prev_btn.opacity(0.4)
                                    })
                                    .child(if can_next {
                                        next_btn
                                    } else {
                                        next_btn.opacity(0.4)
                                    }),
                            ),
                    )
                    .into_any_element()
            }
        }
    }

    fn render_plugins(
        &self,
        detail: &Detail,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        match &detail.plugins {
            Load::Loading => self.state("Loading plugins", None, cx).into_any_element(),
            Load::Failed(error) => self
                .state("Unable to load plugins", Some(error), cx)
                .child(self.retry_tab(Tab::Plugins, window, cx))
                .into_any_element(),
            Load::Ready(items) if items.is_empty() => self
                .state(
                    "No plugins installed",
                    Some("Plugins connected to this site appear here."),
                    cx,
                )
                .into_any_element(),
            Load::Ready(items) => {
                let rows: Vec<_> = items
                    .iter()
                    .enumerate()
                    .map(|(idx, plugin)| {
                        let border_bottom = idx + 1 < items.len();
                        let status = if plugin.enabled {
                            "Enabled"
                        } else {
                            "Disabled"
                        };
                        let mut meta = Vec::new();
                        if let Some(version) = &plugin.version {
                            meta.push(format!("v{version}"));
                        }
                        if let Some(description) = &plugin.description {
                            meta.push(description.clone());
                        }
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.))
                            .px(px(14.))
                            .py(px(12.))
                            .when(border_bottom, |row| row.border_b_1().border_color(t.border))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .child(text(plugin.name.clone(), 14., 20., 500., t.text))
                                    .when(!meta.is_empty(), |col| {
                                        col.child(text(
                                            meta.join(" · "),
                                            13.,
                                            18.,
                                            430.,
                                            t.text_secondary,
                                        ))
                                    }),
                            )
                            .child(
                                div()
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(6.))
                                    .bg(t.text_alpha_5)
                                    .child(text(
                                        status,
                                        12.,
                                        16.,
                                        500.,
                                        if plugin.enabled {
                                            t.text
                                        } else {
                                            t.text_secondary
                                        },
                                    )),
                            )
                            .into_any_element()
                    })
                    .collect();
                let header = format!("Plugins · {} installed", items.len());
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .pt(px(20.))
                    .child(text(header, 13., 18., 500., t.text_secondary))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .rounded(px(10.))
                            .border_1()
                            .border_color(t.border)
                            .overflow_hidden()
                            .children(rows),
                    )
                    .into_any_element()
            }
        }
    }

    fn render_scheduled(
        &self,
        detail: &Detail,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        match &detail.automations {
            Load::Loading => self
                .state("Loading scheduled tasks", None, cx)
                .into_any_element(),
            Load::Failed(error) => self
                .state("Unable to load scheduled tasks", Some(error), cx)
                .child(self.retry_tab(Tab::Scheduled, window, cx))
                .into_any_element(),
            Load::Ready(items) if items.is_empty() => self
                .state(
                    "No scheduled tasks yet",
                    Some("Automations attached to this site appear here."),
                    cx,
                )
                .into_any_element(),
            Load::Ready(items) => {
                let rows: Vec<_> = items
                    .iter()
                    .enumerate()
                    .map(|(idx, automation)| {
                        let border_bottom = idx + 1 < items.len();
                        let paused = automation.is_paused();
                        let running = detail.running_automations.contains(&automation.id);
                        let mut meta = vec![if paused { "Paused" } else { "Active" }.into()];
                        if let Some(schedule) = &automation.schedule {
                            meta.push(schedule.clone());
                        }
                        if let Some(last_run) = &automation.last_run_at {
                            let label = updated(last_run, self.clock);
                            if !label.is_empty() {
                                meta.push(format!("Last run {label}"));
                            }
                        }
                        let site_id_run = detail.id.clone();
                        let auto_id_run = automation.id.clone();
                        let run_id = SharedString::from(format!("site-auto-run-{}", automation.id));
                        let run_btn = self.action_dyn(
                            run_id,
                            if running { "Running…" } else { "Run now" },
                            60 + (idx as isize) * 2,
                            window,
                            cx,
                            move |_, cx| {
                                if !running {
                                    cx.emit(Event::RunAutomation {
                                        site_id: site_id_run.clone(),
                                        automation_id: auto_id_run.clone(),
                                    });
                                }
                            },
                        );
                        let site_id_toggle = detail.id.clone();
                        let auto_id_toggle = automation.id.clone();
                        let toggle_id =
                            SharedString::from(format!("site-auto-toggle-{}", automation.id));
                        let toggle_btn = self.action_dyn(
                            toggle_id,
                            if paused { "Resume" } else { "Pause" },
                            61 + (idx as isize) * 2,
                            window,
                            cx,
                            move |_, cx| {
                                cx.emit(Event::ToggleAutomation {
                                    site_id: site_id_toggle.clone(),
                                    automation_id: auto_id_toggle.clone(),
                                    pause: !paused,
                                });
                            },
                        );
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.))
                            .px(px(14.))
                            .py(px(12.))
                            .when(border_bottom, |row| row.border_b_1().border_color(t.border))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .min_w_0()
                                    .child(text(automation.name.clone(), 14., 20., 500., t.text))
                                    .child(text(
                                        meta.join(" · "),
                                        13.,
                                        18.,
                                        430.,
                                        t.text_secondary,
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(if running {
                                        run_btn.opacity(0.6)
                                    } else {
                                        run_btn
                                    })
                                    .child(toggle_btn),
                            )
                            .into_any_element()
                    })
                    .collect();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .pt(px(20.))
                    .child(text("Scheduled", 13., 18., 500., t.text_secondary))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .rounded(px(10.))
                            .border_1()
                            .border_color(t.border)
                            .overflow_hidden()
                            .children(rows),
                    )
                    .into_any_element()
            }
        }
    }

    fn render_tab_panel(
        &self,
        tab: Tab,
        site: &Site,
        detail: &Detail,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match tab {
            Tab::Overview => self.render_overview(site, detail, window, cx),
            Tab::Database => self.render_database(detail, window, cx),
            Tab::Plugins => self.render_plugins(detail, window, cx),
            Tab::Scheduled => self.render_scheduled(detail, window, cx),
        }
    }

    fn render_notice_banner(&self, notice: &Notice, opacity: f32, cx: &App) -> AnyElement {
        let t = cx.theme();
        let border_color = if notice.is_error {
            t.text_error
        } else {
            t.border
        };
        let text_color = if notice.is_error {
            t.text_error
        } else {
            t.text
        };
        div()
            .mt(px(12.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(border_color)
            .bg(t.text_alpha_5)
            .opacity(opacity)
            .child(text(notice.message.clone(), 13., 18., 450., text_color))
            .into_any_element()
    }

    fn render_detail(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let detail = self.detail.as_ref().expect("detail present");
        let site = match &detail.load {
            Load::Ready(site) => Some(site),
            _ => None,
        };
        let header = self.detail_header(site, window, cx);
        let body = match &detail.load {
            Load::Ready(site) => {
                let is_reduced = reduced(cx);
                let tab_anim = window.use_keyed_state("site-tab-anim", cx, |_, cx| {
                    (
                        cx.background_executor().now(),
                        0u64,
                        HoverFade::settled(1.0),
                        HoverFade::settled(0.0),
                    )
                });
                let now = {
                    let epoch = tab_anim.read(cx).0;
                    cx.background_executor().now() - epoch
                };
                if tab_anim.read(cx).1 != detail.tab_transition {
                    tab_anim.update(cx, |(_, seen, enter, exit), _| {
                        *seen = detail.tab_transition;
                        if is_reduced {
                            *enter = HoverFade::settled(1.0);
                            *exit = HoverFade::settled(0.0);
                        } else {
                            *enter = HoverFade::settled(0.0);
                            enter.transition(1.0, now, MODERATE, EASE_ENTER);
                            *exit = HoverFade::settled(1.0);
                            exit.transition(0.0, now, BASIC, EASE_EXIT);
                        }
                    });
                }
                let (enter_alpha, exit_alpha, animating) = {
                    let (_, _, enter, exit) = tab_anim.read(cx);
                    (
                        enter.value(now),
                        exit.value(now),
                        enter.is_animating(now) || exit.is_animating(now),
                    )
                };
                if animating {
                    window.request_animation_frame();
                }

                let notice_anim = window.use_keyed_state("site-notice-anim", cx, |_, cx| {
                    (
                        cx.background_executor().now(),
                        0u64,
                        HoverFade::settled(1.0),
                        HoverFade::settled(0.0),
                    )
                });
                let notice_now = {
                    let epoch = notice_anim.read(cx).0;
                    cx.background_executor().now() - epoch
                };
                if notice_anim.read(cx).1 != detail.notice_transition {
                    notice_anim.update(cx, |(_, seen, enter, exit), _| {
                        *seen = detail.notice_transition;
                        if is_reduced {
                            *enter = HoverFade::settled(1.0);
                            *exit = HoverFade::settled(0.0);
                        } else {
                            *enter = HoverFade::settled(0.0);
                            enter.transition(1.0, notice_now, BASIC, EASE_ENTER);
                            *exit = HoverFade::settled(1.0);
                            exit.transition(0.0, notice_now, BASIC, EASE_EXIT);
                        }
                    });
                }
                let (notice_enter_alpha, notice_exit_alpha, notice_animating) = {
                    let (_, _, enter, exit) = notice_anim.read(cx);
                    (
                        enter.value(notice_now),
                        exit.value(notice_now),
                        enter.is_animating(notice_now) || exit.is_animating(notice_now),
                    )
                };
                if notice_animating {
                    window.request_animation_frame();
                }

                let active_panel = self.render_tab_panel(detail.tab, site, detail, window, cx);
                let leaving_panel = detail
                    .leaving_tab
                    .filter(|_| exit_alpha > 0.01 && !is_reduced)
                    .map(|tab| {
                        div()
                            .absolute()
                            .inset_0()
                            .overflow_hidden()
                            .opacity(exit_alpha)
                            .mt(px((1.0 - exit_alpha) * 6.0))
                            .child(self.render_tab_panel(tab, site, detail, window, cx))
                    });

                let notice_el = detail
                    .notice
                    .as_ref()
                    .map(|notice| self.render_notice_banner(notice, notice_enter_alpha, cx));
                let leaving_notice_el = detail
                    .leaving_notice
                    .as_ref()
                    .filter(|_| notice_exit_alpha > 0.01 && !is_reduced)
                    .map(|notice| {
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .child(self.render_notice_banner(notice, notice_exit_alpha, cx))
                    });

                let notice_slot = (notice_el.is_some() || leaving_notice_el.is_some()).then(|| {
                    div()
                        .relative()
                        .children(leaving_notice_el)
                        .children(notice_el)
                });
                let panel_slot = div().relative().children(leaving_panel).child(
                    div()
                        .relative()
                        .occlude()
                        .opacity(enter_alpha)
                        .mt(px((1.0 - enter_alpha) * 6.0))
                        .child(active_panel),
                );

                div()
                    .flex()
                    .flex_col()
                    .child(self.site_details(site, cx))
                    .child(self.tab_bar(detail.tab, window, cx))
                    .children(notice_slot)
                    .child(panel_slot)
                    .into_any_element()
            }
            Load::Failed(error) => self
                .state("Unable to load site", Some(error), cx)
                .child(self.retry(window, cx))
                .into_any_element(),
            Load::Loading => self.state("Loading site", None, cx).into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .child(header)
            .child(body)
            .into_any_element()
    }
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let body = match &self.load {
            _ if self.detail.is_some() => self.render_detail(window, cx),
            Load::Loading => self.state("Loading sites", None, cx).into_any_element(),
            Load::Failed(error) => self
                .state("Unable to load sites", Some(error), cx)
                .child(self.retry(window, cx))
                .into_any_element(),
            Load::Ready(sites) if sites.is_empty() => self
                .state(
                    "No sites yet",
                    Some(
                        "Build websites and apps with databases and sign-in—try “Build a team dashboard” or “Create an event signup page”",
                    ),
                    cx,
                )
                .into_any_element(),
            Load::Ready(sites) => {
                let rows: Vec<_> = sites
                    .iter()
                    .enumerate()
                    .map(|(index, site)| self.row(index, site, window, cx).into_any_element())
                    .collect();
                div().flex().flex_col().children(rows).into_any_element()
            }
        };
        let title = self.detail.is_none().then(|| {
            div()
                .pb(px(24.))
                .child(text("Sites", 28., 36., 600., t.text))
        });
        div()
            .id("sites-page")
            .size_full()
            .flex()
            .flex_col()
            .pt(px(30.))
            .px(px(30.))
            .bg(t.surface)
            .children(title)
            .child(
                div()
                    .id("sites-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pb(px(30.))
                    .child(body),
            )
    }
}

/// The original's `$n` last-edit label: `{m}m ago`, `{h}h ago`, `Yesterday`, else `Oct 15`.
fn updated(date: &str, clock: Clock) -> String {
    let Ok(date) = chrono::DateTime::parse_from_rfc3339(date) else {
        return String::new();
    };
    let now = clock.now();
    let seconds = (now - date.timestamp()).max(0);
    let day = |at: i64| (at + clock.utc_offset).div_euclid(86400);
    if seconds < 3600 {
        format!("{}m ago", (seconds / 60).max(1))
    } else if seconds < 86400 {
        format!("{}h ago", seconds / 3600)
    } else if day(now) - day(date.timestamp()) == 1 {
        "Yesterday".into()
    } else {
        let local = date.timestamp() + clock.utc_offset;
        chrono::DateTime::from_timestamp(local, 0)
            .map(|at| at.format("%b %-d").to_string())
            .unwrap_or_default()
    }
}

/// `/sites`: sidebar closed, the rail's `Sites` current.
pub fn shell(page: Entity<Page>, cx: &mut App) -> Entity<Shell> {
    let sidebar = cx.new(|_| EmptySidebar).into();
    cx.new(|_| {
        let mut shell = Shell::new(sidebar, page.into());
        shell.sidebar_open = false;
        shell.selected_rail = Some("sites");
        shell.chat_chrome = false;
        shell.new_tab = false;
        shell
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn updated_labels_follow_the_original_buckets() {
        // 2026-10-16T20:00:00Z, UTC clock.
        let clock = Clock {
            utc_offset: 0,
            pinned_now: Some(1_792_180_800),
            elapsed_since: None,
        };
        assert_eq!(updated("2026-10-16T19:59:30Z", clock), "1m ago");
        assert_eq!(updated("2026-10-16T17:00:00Z", clock), "3h ago");
        assert_eq!(updated("2026-10-15T10:00:00Z", clock), "Yesterday");
        assert_eq!(updated("2026-10-02T10:00:00Z", clock), "Oct 2");
    }

    #[test]
    fn a_malformed_item_fails_the_list() {
        let item = json!({"id":"a","title":"A","slug":"a","live_url":null,"updated_at":"x"});
        assert_eq!(sites(&json!({"items":[item]})).unwrap()[0].title, "A");
        assert!(sites(&json!({"items":[{"id":"a","slug":"a"}]})).is_err());
        assert!(sites(&json!({})).is_err());
    }

    #[test]
    fn format_row_count_adds_commas_and_singular_plural() {
        assert_eq!(format_row_count(0), "0 rows");
        assert_eq!(format_row_count(1), "1 row");
        assert_eq!(format_row_count(356), "356 rows");
        assert_eq!(format_row_count(1_204), "1,204 rows");
        assert_eq!(format_row_count(18_902), "18,902 rows");
        assert_eq!(format_row_count(1_000_000), "1,000,000 rows");
    }

    #[test]
    fn database_page_parses_items_cursor_and_total_pages() {
        let body = json!({
            "items": [
                {"name": "users", "row_count": 1204, "updated_at": "2026-10-15T22:58:00Z"},
                {"name": "projects", "row_count": 356}
            ],
            "next_cursor": "cursor-2",
            "total": 25,
            "limit": 10
        });
        let page = database_page(&body).unwrap();
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].name, "users");
        assert_eq!(page.items[0].row_count, 1204);
        assert_eq!(page.next_cursor.as_deref(), Some("cursor-2"));
        assert_eq!(page.total_pages, Some(3));
        assert_eq!(page.total, Some(25));
        assert!(database_page(&json!({})).is_err());
    }

    #[test]
    fn paging_forward_and_back_restores_exact_cursors() {
        let mut paging = Paging::default();
        assert_eq!(paging.page, 1);
        assert_eq!(paging.cursor, None);
        assert!(!paging.can_prev());
        assert!(!paging.pop_prev());

        paging.push_next("c2".into());
        assert_eq!(paging.page, 2);
        assert_eq!(paging.cursor.as_deref(), Some("c2"));
        assert!(paging.can_prev());

        paging.push_next("c3".into());
        assert_eq!(paging.page, 3);
        assert_eq!(paging.cursor.as_deref(), Some("c3"));

        assert!(paging.pop_prev());
        assert_eq!(paging.page, 2);
        assert_eq!(paging.cursor.as_deref(), Some("c2"));

        assert!(paging.pop_prev());
        assert_eq!(paging.page, 1);
        assert_eq!(paging.cursor, None);
        assert!(!paging.can_prev());
    }

    #[test]
    fn site_plugins_and_automations_parse_and_default_fields() {
        let plugins = site_plugins(&json!({
            "items": [
                {"id": "p1", "name": "Analytics", "version": "1.2.0"},
                {"id": "p2", "name": "Forms", "enabled": false}
            ]
        }))
        .unwrap();
        assert_eq!(plugins.len(), 2);
        assert!(plugins[0].enabled);
        assert!(!plugins[1].enabled);

        let automations = site_automations(&json!({
            "items": [
                {"id": "a1", "name": "Daily digest", "schedule": "Daily at 9:00 AM"},
                {"id": "a2", "name": "Weekly backup", "status": "paused"}
            ]
        }))
        .unwrap();
        assert_eq!(automations.len(), 2);
        assert!(!automations[0].is_paused());
        assert!(automations[1].is_paused());
    }

    #[test]
    fn stale_generation_does_not_overwrite_newer_tab_load() {
        let clock = Clock {
            utc_offset: 0,
            pinned_now: Some(1_792_180_800),
            elapsed_since: None,
        };
        let mut page = Page::detail(clock, "s1".into());
        let (gen1, _) = page.set_database_loading().unwrap();
        let (gen2, _) = page.set_database_loading().unwrap();
        page.set_database(
            gen2,
            Ok(json!({"items": [{"name": "fresh", "row_count": 1}]})),
        );
        page.set_database(
            gen1,
            Ok(json!({"items": [{"name": "stale", "row_count": 9}]})),
        );
        let detail = page.detail.unwrap();
        match detail.database {
            Load::Ready(db) => assert_eq!(db.items[0].name, "fresh"),
            other => panic!("expected Ready, got {other:?}"),
        }
    }

    #[test]
    fn urls_percent_encode_ids_and_cursors() {
        let clock = Clock {
            utc_offset: 0,
            pinned_now: Some(1_792_180_800),
            elapsed_since: None,
        };
        let mut page = Page::detail(clock, "site+1&a#b%2".into());
        assert_eq!(page.url(), "/websites/site%2B1%26a%23b%252");
        assert_eq!(
            page.plugins_url().as_deref(),
            Some("/websites/site%2B1%26a%23b%252/plugins")
        );
        assert_eq!(
            page.automations_url().as_deref(),
            Some("/websites/site%2B1%26a%23b%252/automations")
        );
        page.detail
            .as_mut()
            .unwrap()
            .database_paging
            .push_next("c+2&x#y%z".into());
        assert_eq!(
            page.database_url().as_deref(),
            Some(
                "/websites/site%2B1%26a%23b%252/database/tables?limit=10&cursor=c%2B2%26x%23y%25z"
            )
        );
    }
}
