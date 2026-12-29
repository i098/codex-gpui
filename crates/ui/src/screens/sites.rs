//! Rail `Sites` (`/sites`): the owned sites list the original's `AppgenPage` reads from
//! `GET /websites?limit=20` (`appgen-sites-query`), and a row's `/sites/:projectId` details
//! (`appgen-site-detail-layout`) from `GET /websites/{project_id}`.

use crate::composer::Composer;
use crate::icon::icon;
use crate::motion::{
    BASIC, EASE_ENTER, EASE_ENTER_SNAPPY, EASE_EXIT, EASE_EXIT_SNAPPY, HoverFade, MODERATE, reduced,
};
use crate::screens::settings::{button, switch};
use crate::screens::thread::view::Clock;
use crate::{EmptySidebar, OpenSites, Shell, focus, text};
use gpui::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Entity, EventEmitter,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::time::Duration;
use theme::ActiveTheme as _;

pub const DATABASE_PAGE_LIMIT: usize = 10;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AccessMode {
    #[default]
    #[serde(alias = "invited")]
    Private,
    Workspace,
    #[serde(alias = "public")]
    Internet,
}

impl AccessMode {
    pub const ALL: [AccessMode; 3] = [
        AccessMode::Private,
        AccessMode::Workspace,
        AccessMode::Internet,
    ];

    pub fn as_wire(self) -> &'static str {
        match self {
            AccessMode::Private => "private",
            AccessMode::Workspace => "workspace",
            AccessMode::Internet => "internet",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AccessMode::Private => "Just me",
            AccessMode::Workspace => "Workspace",
            AccessMode::Internet => "Internet",
        }
    }

    pub fn description(self) -> Option<&'static str> {
        match self {
            AccessMode::Private => None,
            AccessMode::Workspace => Some("Team workspace"),
            AccessMode::Internet => Some("Anyone with the link"),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            AccessMode::Private => "site-share-mode-private",
            AccessMode::Workspace => "site-share-mode-workspace",
            AccessMode::Internet => "site-share-mode-internet",
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct SiteSharing {
    #[serde(default)]
    pub access_mode: AccessMode,
    #[serde(default)]
    pub user_count: u64,
    #[serde(default)]
    pub group_count: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteInvite {
    pub recipient: String,
    pub role: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Dialog {
    Share,
    ChangeUrl,
    Settings,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SlugCheck {
    #[default]
    Idle,
    Same,
    Checking(String),
    Available(String),
    Unavailable {
        slug: String,
        reason: String,
    },
    Invalid {
        slug: String,
        reason: String,
    },
    Failed {
        slug: String,
        error: String,
    },
}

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
    #[serde(default)]
    pub sharing: SiteSharing,
    #[serde(default = "default_true")]
    pub analytics_enabled: bool,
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

pub fn normalize_slug(input: &str) -> String {
    let mut s = input.trim().to_ascii_lowercase();
    if let Some(rest) = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
    {
        s = rest.to_owned();
    }
    if let Some((host, _)) = s.split_once('/') {
        s = host.to_owned();
    }
    for suffix in [".chatgpt.site", ".example.invalid"] {
        if let Some(prefix) = s.strip_suffix(suffix) {
            s = prefix.to_owned();
            break;
        }
    }
    s.trim().to_owned()
}

pub fn validate_slug(slug: &str) -> Result<(), &'static str> {
    if slug.is_empty() {
        return Err("Enter a site address.");
    }
    if slug.len() < 3 {
        return Err("Use at least 3 characters.");
    }
    if slug.len() > 63 {
        return Err("Use 63 characters or fewer.");
    }
    if slug.starts_with('-') || slug.ends_with('-') {
        return Err("Cannot start or end with a hyphen.");
    }
    if !slug
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err("Use only lowercase letters, numbers, and hyphens.");
    }
    Ok(())
}

pub fn validate_invite_recipient(input: &str) -> Result<String, &'static str> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Enter an email address or name.");
    }
    if trimmed.contains('@') {
        if trimmed.contains(char::is_whitespace) {
            return Err("Enter a valid email address.");
        }
        let mut parts = trimmed.split('@');
        let local = parts.next().unwrap_or_default();
        let domain = parts.next().unwrap_or_default();
        let extra = parts.next();
        if extra.is_some()
            || local.is_empty()
            || domain.is_empty()
            || !domain.contains('.')
            || domain.starts_with('.')
            || domain.ends_with('.')
        {
            return Err("Enter a valid email address.");
        }
    }
    Ok(trimmed.to_owned())
}

pub fn site_address(site: &Site) -> String {
    match &site.live_url {
        Some(url) => url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))
            .unwrap_or(url)
            .trim_end_matches('/')
            .to_owned(),
        None => format!("{}.chatgpt.site", site.slug),
    }
}

pub fn share_url(site: &Site) -> String {
    site.live_url
        .clone()
        .unwrap_or_else(|| format!("https://{}.chatgpt.site", site.slug))
}

pub fn updated_slug_live_url(
    old_live_url: Option<&str>,
    old_slug: &str,
    new_slug: &str,
) -> Option<String> {
    let old = old_live_url?;
    for scheme in ["https://", "http://"] {
        let prefix = format!("{scheme}{old_slug}.");
        if let Some(rest) = old.strip_prefix(&prefix) {
            return Some(format!("{scheme}{new_slug}.{rest}"));
        }
    }
    Some(old.to_owned())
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
    SetAccessMode {
        site_id: String,
        access_mode: AccessMode,
    },
    InvitePerson {
        site_id: String,
        recipient: String,
    },
    CheckSlug {
        site_id: String,
        slug: String,
        generation: u64,
    },
    SaveSlug {
        site_id: String,
        slug: String,
    },
    SaveTitle {
        site_id: String,
        title: String,
    },
    ToggleAnalytics {
        site_id: String,
        enabled: bool,
    },
}

struct DetailFields {
    invite_field: Entity<Composer>,
    slug_field: Entity<Composer>,
    name_field: Entity<Composer>,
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
    pub active_dialog: Option<Dialog>,
    pub leaving_dialog: Option<Dialog>,
    dialog_transition: u64,
    pub share_invites: Vec<SiteInvite>,
    pub share_saving: bool,
    pub share_status: Option<Notice>,
    pub copied: bool,
    copy_seq: u64,
    pub slug_input: String,
    pub url_check: SlugCheck,
    pub url_generation: u64,
    pub url_saving: bool,
    pub url_error: Option<String>,
    pub settings_saving: bool,
    pub settings_status: Option<Notice>,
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
            active_dialog: None,
            leaving_dialog: None,
            dialog_transition: 0,
            share_invites: Vec::new(),
            share_saving: false,
            share_status: None,
            copied: false,
            copy_seq: 0,
            slug_input: String::new(),
            url_check: SlugCheck::Idle,
            url_generation: 0,
            url_saving: false,
            url_error: None,
            settings_saving: false,
            settings_status: None,
        }
    }
}

pub struct Page {
    pub load: Load,
    pub detail: Option<Detail>,
    /// Bumped per load so a stale response cannot overwrite a newer one.
    pub generation: u64,
    clock: Clock,
    fields: Option<DetailFields>,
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
            fields: None,
        }
    }

    pub fn detail(clock: Clock, id: String) -> Self {
        Self {
            detail: Some(Detail::new(id)),
            ..Self::new(clock)
        }
    }

    pub fn detail_with_fields(clock: Clock, id: String, cx: &mut Context<Self>) -> Self {
        let invite_field =
            cx.new(|cx| Composer::embedded_field("Email or name", "", px(13.), px(18.), cx));
        let slug_field =
            cx.new(|cx| Composer::embedded_field("site-address", "", px(13.), px(18.), cx));
        let name_field =
            cx.new(|cx| Composer::embedded_field("Site name", "", px(13.), px(18.), cx));
        cx.observe(&invite_field, |_, _, cx| cx.notify()).detach();
        cx.observe(&name_field, |_, _, cx| cx.notify()).detach();
        cx.observe(&slug_field, |page: &mut Page, _, cx| {
            page.on_slug_input_changed(cx);
        })
        .detach();
        Self {
            detail: Some(Detail::new(id)),
            fields: Some(DetailFields {
                invite_field,
                slug_field,
                name_field,
            }),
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

    pub fn sharing_url(&self) -> Option<String> {
        let detail = self.detail.as_ref()?;
        Some(format!("/websites/{}/sharing", encode_segment(&detail.id)))
    }

    pub fn sharing_invites_url(&self) -> Option<String> {
        let detail = self.detail.as_ref()?;
        Some(format!(
            "/websites/{}/sharing/invites",
            encode_segment(&detail.id)
        ))
    }

    pub fn slug_availability_url(&self, slug: &str) -> Option<String> {
        let detail = self.detail.as_ref()?;
        Some(format!(
            "/websites/{}/slug/availability?slug={}",
            encode_segment(&detail.id),
            encode_segment(slug)
        ))
    }

    pub fn slug_url(&self) -> Option<String> {
        let detail = self.detail.as_ref()?;
        Some(format!("/websites/{}/slug", encode_segment(&detail.id)))
    }

    pub fn settings_url(&self) -> Option<String> {
        let detail = self.detail.as_ref()?;
        Some(format!("/websites/{}/settings", encode_segment(&detail.id)))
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

    pub fn open_dialog(&mut self, dialog: Dialog, cx: &mut Context<Self>) {
        let (slug, title) = match self.detail.as_ref().and_then(|d| match &d.load {
            Load::Ready(site) => Some((site.slug.clone(), site.title.clone())),
            _ => None,
        }) {
            Some(pair) => pair,
            None => return,
        };
        if let Some(detail) = &mut self.detail {
            if detail.active_dialog == Some(dialog) {
                return;
            }
            detail.leaving_dialog = detail.active_dialog.replace(dialog);
            detail.dialog_transition = detail.dialog_transition.saturating_add(1);
            match dialog {
                Dialog::Share => detail.share_status = None,
                Dialog::ChangeUrl => {
                    detail.url_generation = detail.url_generation.saturating_add(1);
                    detail.slug_input = slug.clone();
                    detail.url_check = SlugCheck::Same;
                    detail.url_error = None;
                }
                Dialog::Settings => detail.settings_status = None,
            }
        }
        if let Some(fields) = &self.fields {
            match dialog {
                Dialog::Share => fields
                    .invite_field
                    .update(cx, |field, cx| field.set_text("", cx)),
                Dialog::ChangeUrl => fields
                    .slug_field
                    .update(cx, |field, cx| field.set_text(&slug, cx)),
                Dialog::Settings => fields
                    .name_field
                    .update(cx, |field, cx| field.set_text(&title, cx)),
            }
        }
        cx.notify();
    }

    pub fn close_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(detail) = &mut self.detail
            && let Some(active) = detail.active_dialog.take()
        {
            detail.leaving_dialog = Some(active);
            detail.dialog_transition = detail.dialog_transition.saturating_add(1);
            if active == Dialog::ChangeUrl {
                detail.url_generation = detail.url_generation.saturating_add(1);
            }
            cx.notify();
        }
    }

    pub fn toggle_dialog(&mut self, dialog: Dialog, cx: &mut Context<Self>) {
        let is_open = self
            .detail
            .as_ref()
            .is_some_and(|detail| detail.active_dialog == Some(dialog));
        if is_open {
            self.close_dialog(cx);
        } else {
            self.open_dialog(dialog, cx);
        }
    }

    pub fn set_share_saving(&mut self, saving: bool) {
        if let Some(detail) = &mut self.detail {
            detail.share_saving = saving;
        }
    }

    pub fn set_access_mode_result(&mut self, result: Result<AccessMode, String>) {
        if let Some(detail) = &mut self.detail {
            detail.share_saving = false;
            match result {
                Ok(mode) => {
                    if let Load::Ready(site) = &mut detail.load {
                        site.sharing.access_mode = mode;
                    }
                    detail.share_status = Some(Notice {
                        message: "Sharing updated.".into(),
                        is_error: false,
                    });
                }
                Err(error) => {
                    detail.share_status = Some(Notice {
                        message: format!("Could not update sharing: {error}"),
                        is_error: true,
                    });
                }
            }
        }
    }

    pub fn set_invite_result(
        &mut self,
        result: Result<SiteInvite, String>,
        cx: &mut Context<Self>,
    ) {
        let clear_input = result.is_ok();
        if let Some(detail) = &mut self.detail {
            detail.share_saving = false;
            match result {
                Ok(invite) => {
                    let exists = detail
                        .share_invites
                        .iter()
                        .any(|item| item.recipient.eq_ignore_ascii_case(&invite.recipient));
                    if !exists {
                        detail.share_invites.push(invite);
                        if let Load::Ready(site) = &mut detail.load {
                            site.sharing.user_count = site.sharing.user_count.saturating_add(1);
                        }
                    }
                    detail.share_status = Some(Notice {
                        message: "Invitation sent.".into(),
                        is_error: false,
                    });
                }
                Err(error) => {
                    detail.share_status = Some(Notice {
                        message: format!("Could not send invite: {error}"),
                        is_error: true,
                    });
                }
            }
        }
        if clear_input && let Some(fields) = &self.fields {
            fields
                .invite_field
                .update(cx, |field, cx| field.set_text("", cx));
        }
        cx.notify();
    }

    fn submit_invite(&mut self, cx: &mut Context<Self>) {
        let raw = self
            .fields
            .as_ref()
            .map(|fields| fields.invite_field.read(cx).field_text().to_owned())
            .unwrap_or_default();
        let site_id = match self.detail.as_ref() {
            Some(detail) if !detail.share_saving => detail.id.clone(),
            _ => return,
        };
        let recipient = match validate_invite_recipient(&raw) {
            Ok(recipient) => recipient,
            Err(reason) => {
                if let Some(detail) = &mut self.detail {
                    detail.share_status = Some(Notice {
                        message: reason.into(),
                        is_error: true,
                    });
                }
                cx.notify();
                return;
            }
        };
        if let Some(detail) = &mut self.detail {
            detail.share_saving = true;
            detail.share_status = Some(Notice {
                message: "Sending invite…".into(),
                is_error: false,
            });
        }
        cx.emit(Event::InvitePerson { site_id, recipient });
        cx.notify();
    }

    fn copy_site_link(&mut self, cx: &mut Context<Self>) {
        let (url, seq) = match self.detail.as_mut() {
            Some(detail) => {
                let Load::Ready(site) = &detail.load else {
                    return;
                };
                detail.copied = true;
                detail.copy_seq = detail.copy_seq.saturating_add(1);
                detail.share_status = Some(Notice {
                    message: "Link copied.".into(),
                    is_error: false,
                });
                (share_url(site), detail.copy_seq)
            }
            None => return,
        };
        cx.write_to_clipboard(ClipboardItem::new_string(url));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            this.update(cx, |page, cx| {
                if let Some(detail) = &mut page.detail
                    && detail.copy_seq == seq
                {
                    detail.copied = false;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn set_slug_input(&mut self, raw: &str) -> Option<(String, u64, String)> {
        let normalized = normalize_slug(raw);
        let detail = self.detail.as_mut()?;
        let current_slug = match &detail.load {
            Load::Ready(site) => site.slug.clone(),
            _ => return None,
        };
        detail.slug_input = normalized.clone();
        detail.url_error = None;
        detail.url_generation = detail.url_generation.saturating_add(1);
        let generation = detail.url_generation;
        if normalized == current_slug {
            detail.url_check = SlugCheck::Same;
            return None;
        }
        if let Err(reason) = validate_slug(&normalized) {
            detail.url_check = SlugCheck::Invalid {
                slug: normalized,
                reason: reason.into(),
            };
            return None;
        }
        detail.url_check = SlugCheck::Checking(normalized.clone());
        Some((detail.id.clone(), generation, normalized))
    }

    fn on_slug_input_changed(&mut self, cx: &mut Context<Self>) {
        let is_open = self
            .detail
            .as_ref()
            .is_some_and(|detail| detail.active_dialog == Some(Dialog::ChangeUrl));
        if !is_open {
            return;
        }
        let raw = self
            .fields
            .as_ref()
            .map(|fields| fields.slug_field.read(cx).field_text().to_owned())
            .unwrap_or_default();
        let normalized = normalize_slug(&raw);
        let unchanged = self
            .detail
            .as_ref()
            .is_some_and(|detail| detail.slug_input == normalized);
        if unchanged {
            return;
        }
        let Some((site_id, generation, slug)) = self.set_slug_input(&raw) else {
            cx.notify();
            return;
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            this.update(cx, |page, cx| {
                let still_pending = page.detail.as_ref().is_some_and(|detail| {
                    detail.active_dialog == Some(Dialog::ChangeUrl)
                        && detail.url_generation == generation
                        && matches!(&detail.url_check, SlugCheck::Checking(s) if s == &slug)
                });
                if still_pending {
                    cx.emit(Event::CheckSlug {
                        site_id,
                        slug,
                        generation,
                    });
                }
            })
            .ok();
        })
        .detach();
    }

    fn check_slug_now(&mut self, cx: &mut Context<Self>) {
        let raw = self
            .fields
            .as_ref()
            .map(|fields| fields.slug_field.read(cx).field_text().to_owned())
            .unwrap_or_else(|| {
                self.detail
                    .as_ref()
                    .map(|detail| detail.slug_input.clone())
                    .unwrap_or_default()
            });
        if let Some((site_id, generation, slug)) = self.set_slug_input(&raw) {
            cx.emit(Event::CheckSlug {
                site_id,
                slug,
                generation,
            });
        }
        cx.notify();
    }

    pub fn set_slug_check(
        &mut self,
        generation: u64,
        slug: String,
        result: Result<(bool, Option<String>), String>,
    ) {
        if let Some(detail) = &mut self.detail
            && detail.url_generation == generation
        {
            detail.url_check = match result {
                Ok((true, _)) => SlugCheck::Available(slug),
                Ok((false, reason)) => SlugCheck::Unavailable {
                    slug,
                    reason: reason.unwrap_or_else(|| "Already taken".into()),
                },
                Err(error) => SlugCheck::Failed { slug, error },
            };
        }
    }

    pub fn can_save_slug(&self) -> bool {
        let Some(detail) = &self.detail else {
            return false;
        };
        if detail.url_saving {
            return false;
        }
        let Load::Ready(site) = &detail.load else {
            return false;
        };
        matches!(
            &detail.url_check,
            SlugCheck::Available(confirmed) if confirmed == &detail.slug_input && confirmed != &site.slug
        )
    }

    pub fn confirmed_slug_to_save(&self) -> Option<(String, String)> {
        if !self.can_save_slug() {
            return None;
        }
        let detail = self.detail.as_ref()?;
        Some((detail.id.clone(), detail.slug_input.clone()))
    }

    fn save_slug(&mut self, cx: &mut Context<Self>) {
        let Some((site_id, slug)) = self.confirmed_slug_to_save() else {
            return;
        };
        if let Some(detail) = &mut self.detail {
            detail.url_saving = true;
            detail.url_error = None;
        }
        cx.emit(Event::SaveSlug { site_id, slug });
        cx.notify();
    }

    pub fn set_slug_save_result(
        &mut self,
        result: Result<(String, Option<Option<String>>), String>,
        cx: &mut Context<Self>,
    ) {
        let mut updated = false;
        if let Some(detail) = &mut self.detail {
            detail.url_saving = false;
            match result {
                Ok((new_slug, live_url_override)) => {
                    if let Load::Ready(site) = &mut detail.load {
                        let old_slug = site.slug.clone();
                        site.slug = new_slug.clone();
                        site.live_url = match live_url_override {
                            Some(url) => url,
                            None => updated_slug_live_url(
                                site.live_url.as_deref(),
                                &old_slug,
                                &new_slug,
                            ),
                        };
                    }
                    detail.slug_input = new_slug;
                    detail.url_check = SlugCheck::Same;
                    detail.url_error = None;
                    detail.leaving_dialog = detail.active_dialog.take();
                    detail.dialog_transition = detail.dialog_transition.saturating_add(1);
                    detail.leaving_notice = detail.notice.take();
                    detail.notice = Some(Notice {
                        message: "URL updated.".into(),
                        is_error: false,
                    });
                    detail.notice_transition = detail.notice_transition.saturating_add(1);
                    updated = true;
                }
                Err(error) => {
                    detail.url_error = Some(format!("Could not update URL: {error}"));
                }
            }
        }
        if updated && let Some(fields) = &self.fields {
            let slug = self
                .detail
                .as_ref()
                .map(|d| d.slug_input.clone())
                .unwrap_or_default();
            fields
                .slug_field
                .update(cx, |field, cx| field.set_text(&slug, cx));
        }
        cx.notify();
    }

    fn save_title(&mut self, cx: &mut Context<Self>) {
        let raw = self
            .fields
            .as_ref()
            .map(|fields| fields.name_field.read(cx).field_text().to_owned())
            .unwrap_or_default();
        let trimmed = raw.trim().to_owned();
        if trimmed.is_empty() {
            if let Some(detail) = &mut self.detail {
                detail.settings_status = Some(Notice {
                    message: "Enter a site name.".into(),
                    is_error: true,
                });
            }
            cx.notify();
            return;
        }
        let site_id = match self.detail.as_ref() {
            Some(detail) if !detail.settings_saving => detail.id.clone(),
            _ => return,
        };
        if let Some(detail) = &mut self.detail {
            detail.settings_saving = true;
            detail.settings_status = None;
        }
        cx.emit(Event::SaveTitle {
            site_id,
            title: trimmed,
        });
        cx.notify();
    }

    fn toggle_analytics(&mut self, cx: &mut Context<Self>) {
        let (site_id, next) = match self.detail.as_ref() {
            Some(detail) if !detail.settings_saving => match &detail.load {
                Load::Ready(site) => (detail.id.clone(), !site.analytics_enabled),
                _ => return,
            },
            _ => return,
        };
        if let Some(detail) = &mut self.detail {
            detail.settings_saving = true;
            detail.settings_status = None;
        }
        cx.emit(Event::ToggleAnalytics {
            site_id,
            enabled: next,
        });
        cx.notify();
    }

    pub fn set_settings_result(&mut self, result: Result<(Option<String>, Option<bool>), String>) {
        if let Some(detail) = &mut self.detail {
            detail.settings_saving = false;
            match result {
                Ok((title, analytics_enabled)) => {
                    if let Load::Ready(site) = &mut detail.load {
                        if let Some(title) = title {
                            site.title = title;
                        }
                        if let Some(enabled) = analytics_enabled {
                            site.analytics_enabled = enabled;
                        }
                    }
                    detail.settings_status = Some(Notice {
                        message: "Site settings saved.".into(),
                        is_error: false,
                    });
                }
                Err(error) => {
                    detail.settings_status = Some(Notice {
                        message: format!("Could not save settings: {error}"),
                        is_error: true,
                    });
                }
            }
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
        let t = cx.theme().clone();
        let back = self.action("site-back", "Sites", 0, window, cx, |window, cx| {
            window.dispatch_action(Box::new(OpenSites), cx)
        });
        let mut actions = div().flex().items_center().gap(px(8.));
        if let Some(site) = site {
            let settings_handle = focus::handle("site-settings-toggle", 3, window, cx);
            let settings_btn = focus::ring(
                div()
                    .id("site-settings-toggle")
                    .debug_selector(|| "site-settings-toggle".into())
                    .role(gpui::Role::Button)
                    .aria_label("Site settings")
                    .cursor_pointer()
                    .size(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(12.5))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.surface)
                    .hover(|el| el.bg(t.text_alpha_5))
                    .child(icon("settings-general", 15., t.icon_primary)),
                &settings_handle,
                px(12.5),
                px(2.),
                cx,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_dialog(Dialog::Settings, cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    this.toggle_dialog(Dialog::Settings, cx);
                    cx.stop_propagation();
                }
            }));
            let share_handle = focus::handle("site-share-toggle", 4, window, cx);
            let share_btn = focus::ring(
                button("Share", t.surface, Some(t.border), &t)
                    .id("site-share-toggle")
                    .debug_selector(|| "site-share-toggle".into())
                    .role(gpui::Role::Button)
                    .aria_label("Share")
                    .cursor_pointer(),
                &share_handle,
                px(12.5),
                px(2.),
                cx,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_dialog(Dialog::Share, cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    this.toggle_dialog(Dialog::Share, cx);
                    cx.stop_propagation();
                }
            }));
            let mut next_actions = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(settings_btn)
                .child(share_btn);
            if let Some(url) = site.live_url.clone().filter(|_| !site.suspended()) {
                next_actions = next_actions.child(self.action(
                    "site-visit",
                    "Visit",
                    1,
                    window,
                    cx,
                    move |_, cx| cx.open_url(&url),
                ));
            }
            let edit = site.clone();
            let edit_button = self.action("site-edit", "Edit", 2, window, cx, move |_, cx| {
                if !edit.suspended() {
                    cx.emit(Event::Edit(edit.clone()))
                }
            });
            actions = next_actions.child(if site.suspended() {
                edit_button.opacity(0.5)
            } else {
                edit_button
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
        let settings_card = self.render_settings_card(site, window, cx);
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
            .child(settings_card)
            .into_any_element()
    }

    fn settings_row(label: &'static str, value: String, cx: &App) -> gpui::Div {
        let t = cx.theme();
        div()
            .flex()
            .items_center()
            .gap(px(16.))
            .child(div().w(px(84.)).flex_none().child(text(
                label,
                13.,
                18.,
                450.,
                t.text_secondary,
            )))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(text(value, 13.5, 19., 450., t.text)),
            )
    }

    fn render_settings_card(
        &self,
        site: &Site,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        let edit_btn = self.local_button(
            "site-overview-edit-settings",
            "Edit settings",
            23,
            window,
            cx,
            |this, _, cx| {
                this.open_dialog(Dialog::Settings, cx);
            },
        );
        let change_url_btn = self.local_button(
            "site-overview-change-url",
            "Change URL",
            24,
            window,
            cx,
            |this, _, cx| {
                this.open_dialog(Dialog::ChangeUrl, cx);
            },
        );
        let share_btn = self.local_button(
            "site-overview-share",
            "Share",
            25,
            window,
            cx,
            |this, _, cx| {
                this.open_dialog(Dialog::Share, cx);
            },
        );
        div()
            .id("site-settings-card")
            .debug_selector(|| "site-settings-card".into())
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(16.))
            .rounded(px(10.))
            .border_1()
            .border_color(t.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(text("Site settings", 15., 20., 600., t.text))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(change_url_btn)
                            .child(share_btn)
                            .child(edit_btn),
                    ),
            )
            .child(Self::settings_row("Name", site.title.clone(), cx))
            .child(Self::settings_row("URL", site_address(site), cx))
            .child(Self::settings_row(
                "Access",
                site.sharing.access_mode.label().into(),
                cx,
            ))
            .child(Self::settings_row(
                "Analytics",
                if site.analytics_enabled {
                    "On".into()
                } else {
                    "Off".into()
                },
                cx,
            ))
            .into_any_element()
    }

    fn local_button(
        &self,
        id: &'static str,
        label: &'static str,
        index: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + Clone + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        let t = cx.theme().clone();
        let handle = focus::handle(id, index, window, cx);
        let key = run.clone();
        focus::ring(
            button(label, t.surface, Some(t.border), &t)
                .id(id)
                .debug_selector(move || id.to_owned())
                .role(gpui::Role::Button)
                .aria_label(label)
                .cursor_pointer(),
            &handle,
            px(12.5),
            px(2.),
            cx,
        )
        .on_click(cx.listener(move |this, _, window, cx| run(this, window, cx)))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                key(this, window, cx);
                cx.stop_propagation();
            }
        }))
    }

    fn render_dialog(
        &self,
        dialog: Dialog,
        site: &Site,
        detail: &Detail,
        alpha: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let content = match dialog {
            Dialog::Share => self.render_share_dialog(site, detail, window, cx),
            Dialog::ChangeUrl => self.render_url_dialog(site, detail, window, cx),
            Dialog::Settings => self.render_settings_dialog(site, detail, window, cx),
        };
        div()
            .opacity(alpha.clamp(0.0, 1.0))
            .mt(px((1.0 - alpha.clamp(0.0, 1.0)) * -6.0))
            .child(content)
            .into_any_element()
    }

    fn render_share_dialog(
        &self,
        site: &Site,
        detail: &Detail,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        let close_btn = self.local_button(
            "site-share-close",
            "Close",
            70,
            window,
            cx,
            |this, _, cx| {
                this.close_dialog(cx);
            },
        );
        let mode_rows: Vec<_> = AccessMode::ALL
            .into_iter()
            .enumerate()
            .map(|(idx, mode)| {
                let selected = site.sharing.access_mode == mode;
                let disabled = detail.share_saving;
                let site_id = detail.id.clone();
                let site_id_key = detail.id.clone();
                let handle = focus::handle(mode.id(), 71 + idx as isize, window, cx);
                focus::ring(
                    div()
                        .id(mode.id())
                        .debug_selector(move || mode.id().to_owned())
                        .role(gpui::Role::RadioButton)
                        .aria_label(mode.label())
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .px(px(8.))
                        .py(px(7.))
                        .rounded(px(8.))
                        .bg(if selected {
                            t.text_alpha_5
                        } else {
                            gpui::transparent_black()
                        })
                        .hover(|el| el.bg(t.text_alpha_5))
                        .when(disabled, |el| el.opacity(0.6))
                        .child(
                            div()
                                .size(px(16.))
                                .rounded_full()
                                .border_1()
                                .border_color(if selected { t.accent } else { t.border_strong })
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(selected, |circle| {
                                    circle.child(div().size(px(8.)).rounded_full().bg(t.accent))
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(text(mode.label(), 13.5, 18., 500., t.text))
                                .when_some(mode.description(), |row, desc| {
                                    row.child(text(desc, 12.5, 18., 430., t.text_secondary))
                                }),
                        ),
                    &handle,
                    px(8.),
                    px(2.),
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !disabled && site_mode_differs(this, mode) {
                        this.set_share_saving(true);
                        cx.emit(Event::SetAccessMode {
                            site_id: site_id.clone(),
                            access_mode: mode,
                        });
                        cx.notify();
                    }
                }))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        if !disabled && site_mode_differs(this, mode) {
                            this.set_share_saving(true);
                            cx.emit(Event::SetAccessMode {
                                site_id: site_id_key.clone(),
                                access_mode: mode,
                            });
                            cx.notify();
                        }
                        cx.stop_propagation();
                    }
                }))
                .into_any_element()
            })
            .collect();
        let invite_btn = self.local_button(
            "site-share-invite-send",
            "Invite",
            75,
            window,
            cx,
            |this, _, cx| {
                this.submit_invite(cx);
            },
        );
        let change_url_btn = self.local_button(
            "site-share-change-url",
            "Change URL",
            76,
            window,
            cx,
            |this, _, cx| {
                this.open_dialog(Dialog::ChangeUrl, cx);
            },
        );
        let copy_label = if detail.copied { "Copied" } else { "Copy link" };
        let copy_btn = self.local_button(
            "site-share-copy-link",
            copy_label,
            77,
            window,
            cx,
            |this, _, cx| {
                this.copy_site_link(cx);
            },
        );
        let invite_input = self.fields.as_ref().map(|fields| {
            div()
                .id("site-share-invite-input")
                .debug_selector(|| "site-share-invite-input".into())
                .flex_1()
                .min_w_0()
                .h(px(32.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .border_1()
                .border_color(t.border_subtle)
                .bg(t.surface)
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key.as_str() == "enter" {
                        this.submit_invite(cx);
                        cx.stop_propagation();
                    }
                }))
                .child(fields.invite_field.clone())
        });
        div()
            .id("site-share-dialog")
            .debug_selector(|| "site-share-dialog".into())
            .role(gpui::Role::Dialog)
            .w(px(380.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(18.))
            .rounded(px(14.))
            .border_1()
            .border_color(t.border_strong)
            .bg(t.background_elevated_primary_opaque)
            .occlude()
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(text("Share site", 17., 22., 600., t.text))
                            .child(text(
                                "Choose who can view this site",
                                13.,
                                18.,
                                430.,
                                t.text_secondary,
                            )),
                    )
                    .child(close_btn),
            )
            .child(
                div()
                    .id("site-share-modes")
                    .role(gpui::Role::RadioGroup)
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(mode_rows),
            )
            .child(div().h(px(1.)).bg(t.border))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(text("Invite people", 13., 18., 500., t.text_secondary))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .children(invite_input)
                            .child(if detail.share_saving {
                                invite_btn.opacity(0.6)
                            } else {
                                invite_btn
                            }),
                    )
                    .children(detail.share_invites.iter().map(|invite| {
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(6.))
                            .child(text(invite.recipient.clone(), 12.5, 18., 500., t.text))
                            .child(text(invite.role.clone(), 12., 18., 430., t.text_secondary))
                    })),
            )
            .child(div().h(px(1.)).bg(t.border))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(text("URL", 13., 18., 500., t.text_secondary))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .child(div().flex_1().min_w_0().child(text(
                                site_address(site),
                                13.5,
                                19.,
                                450.,
                                t.text,
                            )))
                            .child(change_url_btn),
                    )
                    .child(div().flex().items_center().child(copy_btn)),
            )
            .when_some(detail.share_status.clone(), |d, status| {
                let color = if status.is_error {
                    t.text_error
                } else {
                    t.text_secondary
                };
                d.child(text(status.message, 12.5, 18., 450., color))
            })
            .into_any_element()
    }

    fn render_url_dialog(
        &self,
        site: &Site,
        detail: &Detail,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        let can_save = self.can_save_slug();
        let (dot_color, status_text) = match &detail.url_check {
            SlugCheck::Idle => (t.text_tertiary, "Enter a site address".to_owned()),
            SlugCheck::Same => (t.text_tertiary, "Current URL".to_owned()),
            SlugCheck::Checking(_) => (t.accent, "Checking availability…".to_owned()),
            SlugCheck::Available(_) => (t.text_success, "Available".to_owned()),
            SlugCheck::Unavailable { reason, .. } => (t.text_error, reason.clone()),
            SlugCheck::Invalid { reason, .. } => (t.text_error, reason.clone()),
            SlugCheck::Failed { error, .. } => (t.text_error, error.clone()),
        };
        let close_btn =
            self.local_button("site-url-close", "Close", 80, window, cx, |this, _, cx| {
                this.close_dialog(cx);
            });
        let check_btn =
            self.local_button("site-url-check", "Check", 81, window, cx, |this, _, cx| {
                this.check_slug_now(cx);
            });
        let cancel_btn = self.local_button(
            "site-url-cancel",
            "Cancel",
            82,
            window,
            cx,
            |this, _, cx| {
                this.close_dialog(cx);
            },
        );
        let save_btn = self.local_button(
            "site-url-save",
            if detail.url_saving {
                "Saving…"
            } else {
                "Save URL"
            },
            83,
            window,
            cx,
            |this, _, cx| {
                this.save_slug(cx);
            },
        );
        let slug_input = self.fields.as_ref().map(|fields| {
            div()
                .id("site-url-input")
                .debug_selector(|| "site-url-input".into())
                .flex_1()
                .min_w_0()
                .h(px(34.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .border_1()
                .border_color(t.accent)
                .bg(t.surface)
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key.as_str() == "enter" {
                        if this.can_save_slug() {
                            this.save_slug(cx);
                        } else {
                            this.check_slug_now(cx);
                        }
                        cx.stop_propagation();
                    }
                }))
                .child(fields.slug_field.clone())
        });
        div()
            .id("site-url-dialog")
            .debug_selector(|| "site-url-dialog".into())
            .role(gpui::Role::Dialog)
            .w(px(360.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(18.))
            .rounded(px(14.))
            .border_1()
            .border_color(t.border_strong)
            .bg(t.background_elevated_primary_opaque)
            .occlude()
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(text("Change URL", 17., 22., 600., t.text))
                            .child(text(site_address(site), 13., 18., 430., t.text_secondary)),
                    )
                    .child(close_btn),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .children(slug_input)
                    .child(check_btn),
            )
            .child(
                div()
                    .id("site-url-status")
                    .debug_selector(|| "site-url-status".into())
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().size(px(8.)).rounded_full().bg(dot_color))
                    .child(text(status_text, 13., 18., 450., dot_color)),
            )
            .when_some(detail.url_error.clone(), |d, error| {
                d.child(text(error, 12.5, 18., 450., t.text_error))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.))
                    .pt(px(4.))
                    .child(cancel_btn)
                    .child(if can_save {
                        save_btn
                    } else {
                        save_btn.opacity(0.45)
                    }),
            )
            .into_any_element()
    }

    fn render_settings_dialog(
        &self,
        site: &Site,
        detail: &Detail,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme().clone();
        let close_btn = self.local_button(
            "site-settings-close",
            "Close",
            90,
            window,
            cx,
            |this, _, cx| {
                this.close_dialog(cx);
            },
        );
        let save_name_btn = self.local_button(
            "site-settings-save-name",
            if detail.settings_saving {
                "Saving…"
            } else {
                "Save"
            },
            91,
            window,
            cx,
            |this, _, cx| {
                this.save_title(cx);
            },
        );
        let change_url_btn = self.local_button(
            "site-settings-change-url",
            "Change URL",
            92,
            window,
            cx,
            |this, _, cx| {
                this.open_dialog(Dialog::ChangeUrl, cx);
            },
        );
        let share_btn = self.local_button(
            "site-settings-open-share",
            "Share",
            93,
            window,
            cx,
            |this, _, cx| {
                this.open_dialog(Dialog::Share, cx);
            },
        );
        let analytics_handle = focus::handle("site-analytics-toggle", 94, window, cx);
        let analytics_switch = focus::ring(
            div()
                .id("site-analytics-toggle")
                .debug_selector(|| "site-analytics-toggle".into())
                .role(gpui::Role::Switch)
                .aria_label("Analytics")
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(text(
                    if site.analytics_enabled { "On" } else { "Off" },
                    13.,
                    18.,
                    450.,
                    t.text_secondary,
                ))
                .child(switch(
                    "site-analytics-switch",
                    site.analytics_enabled,
                    detail.settings_saving,
                    &t,
                )),
            &analytics_handle,
            px(8.),
            px(2.),
            cx,
        )
        .on_click(cx.listener(|this, _, _, cx| this.toggle_analytics(cx)))
        .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                this.toggle_analytics(cx);
                cx.stop_propagation();
            }
        }));
        let name_input = self.fields.as_ref().map(|fields| {
            div()
                .id("site-settings-name-input")
                .debug_selector(|| "site-settings-name-input".into())
                .flex_1()
                .min_w_0()
                .h(px(32.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .border_1()
                .border_color(t.border_subtle)
                .bg(t.surface)
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key.as_str() == "enter" {
                        this.save_title(cx);
                        cx.stop_propagation();
                    }
                }))
                .child(fields.name_field.clone())
        });
        div()
            .id("site-settings-dialog")
            .debug_selector(|| "site-settings-dialog".into())
            .role(gpui::Role::Dialog)
            .w(px(380.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .p(px(18.))
            .rounded(px(14.))
            .border_1()
            .border_color(t.border_strong)
            .bg(t.background_elevated_primary_opaque)
            .occlude()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(text("Site settings", 17., 22., 600., t.text))
                    .child(close_btn),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(text("Name", 13., 18., 500., t.text_secondary))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .children(name_input)
                            .child(if detail.settings_saving {
                                save_name_btn.opacity(0.6)
                            } else {
                                save_name_btn
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .min_w_0()
                            .child(text("URL", 13., 18., 500., t.text_secondary))
                            .child(text(site_address(site), 13.5, 19., 450., t.text)),
                    )
                    .child(change_url_btn),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(text("Access", 13., 18., 500., t.text_secondary))
                            .child(text(
                                site.sharing.access_mode.label(),
                                13.5,
                                19.,
                                450.,
                                t.text,
                            )),
                    )
                    .child(share_btn),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(text("Analytics", 13., 18., 500., t.text_secondary))
                    .child(analytics_switch),
            )
            .when_some(detail.settings_status.clone(), |d, status| {
                let color = if status.is_error {
                    t.text_error
                } else {
                    t.text_secondary
                };
                d.child(text(status.message, 12.5, 18., 450., color))
            })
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
                    .relative()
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

    fn render_dialog_layer(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let detail = self.detail.as_ref()?;
        let Load::Ready(site) = &detail.load else {
            return None;
        };
        let is_reduced = reduced(cx);
        let dialog_anim = window.use_keyed_state("site-dialog-anim", cx, |_, cx| {
            (
                cx.background_executor().now(),
                0u64,
                HoverFade::settled(0.0),
                HoverFade::settled(0.0),
            )
        });
        let dialog_now = {
            let epoch = dialog_anim.read(cx).0;
            cx.background_executor().now() - epoch
        };
        if dialog_anim.read(cx).1 != detail.dialog_transition {
            let has_active = detail.active_dialog.is_some();
            let has_leaving = detail.leaving_dialog.is_some();
            dialog_anim.update(cx, |(_, seen, enter, exit), _| {
                *seen = detail.dialog_transition;
                if is_reduced {
                    *enter = HoverFade::settled(if has_active { 1.0 } else { 0.0 });
                    *exit = HoverFade::settled(0.0);
                } else {
                    *enter = HoverFade::settled(0.0);
                    if has_active {
                        enter.transition(1.0, dialog_now, MODERATE, EASE_ENTER_SNAPPY);
                    }
                    *exit = HoverFade::settled(if has_leaving { 1.0 } else { 0.0 });
                    if has_leaving {
                        exit.transition(0.0, dialog_now, BASIC, EASE_EXIT_SNAPPY);
                    }
                }
            });
        }
        let (dialog_enter_alpha, dialog_exit_alpha, dialog_animating) = {
            let (_, _, enter, exit) = dialog_anim.read(cx);
            (
                enter.value(dialog_now),
                exit.value(dialog_now),
                enter.is_animating(dialog_now) || exit.is_animating(dialog_now),
            )
        };
        if dialog_animating {
            window.request_animation_frame();
        }
        let t = cx.theme().clone();
        let show_leaving_dialog = detail
            .leaving_dialog
            .filter(|_| dialog_exit_alpha > 0.01 && !is_reduced);
        let active_dialog_el = detail
            .active_dialog
            .map(|dialog| self.render_dialog(dialog, site, detail, dialog_enter_alpha, window, cx));
        let leaving_dialog_el = show_leaving_dialog.map(|dialog| {
            div().absolute().child(self.render_dialog(
                dialog,
                site,
                detail,
                dialog_exit_alpha,
                window,
                cx,
            ))
        });
        let backdrop_alpha = if detail.active_dialog.is_some() {
            dialog_enter_alpha
        } else {
            dialog_exit_alpha
        };
        (active_dialog_el.is_some() || leaving_dialog_el.is_some()).then(|| {
            div()
                .id("site-dialog-backdrop")
                .debug_selector(|| "site-dialog-backdrop".into())
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(t.dialog_overlay.opacity(backdrop_alpha.clamp(0.0, 1.0)))
                .on_click(cx.listener(|this, _, _, cx| this.close_dialog(cx)))
                .child(
                    div()
                        .id("site-dialog-shell")
                        .relative()
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .children(leaving_dialog_el)
                        .children(active_dialog_el),
                )
                .into_any_element()
        })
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
        let dialog_layer = self.render_dialog_layer(window, cx);
        div()
            .id("sites-page")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .pt(px(30.))
            .px(px(30.))
            .bg(t.surface)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key.as_str() == "escape"
                    && this
                        .detail
                        .as_ref()
                        .is_some_and(|detail| detail.active_dialog.is_some())
                {
                    this.close_dialog(cx);
                    cx.stop_propagation();
                }
            }))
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
            .children(dialog_layer)
    }
}

fn site_mode_differs(page: &Page, mode: AccessMode) -> bool {
    page.detail.as_ref().is_some_and(
        |detail| matches!(&detail.load, Load::Ready(site) if site.sharing.access_mode != mode),
    )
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
        assert_eq!(
            page.sharing_url().as_deref(),
            Some("/websites/site%2B1%26a%23b%252/sharing")
        );
        assert_eq!(
            page.sharing_invites_url().as_deref(),
            Some("/websites/site%2B1%26a%23b%252/sharing/invites")
        );
        assert_eq!(
            page.slug_availability_url("my+site&x=1").as_deref(),
            Some("/websites/site%2B1%26a%23b%252/slug/availability?slug=my%2Bsite%26x%3D1")
        );
        assert_eq!(
            page.slug_url().as_deref(),
            Some("/websites/site%2B1%26a%23b%252/slug")
        );
        assert_eq!(
            page.settings_url().as_deref(),
            Some("/websites/site%2B1%26a%23b%252/settings")
        );
    }

    #[test]
    fn access_mode_parses_wire_names_and_aliases() {
        for (raw, expected) in [
            ("private", AccessMode::Private),
            ("invited", AccessMode::Private),
            ("workspace", AccessMode::Workspace),
            ("internet", AccessMode::Internet),
            ("public", AccessMode::Internet),
        ] {
            let parsed: AccessMode = serde_json::from_value(json!(raw)).unwrap();
            assert_eq!(parsed, expected);
        }
        for mode in AccessMode::ALL {
            let wire = serde_json::to_value(mode).unwrap();
            assert_eq!(wire, json!(mode.as_wire()));
            let round: AccessMode = serde_json::from_value(wire).unwrap();
            assert_eq!(round, mode);
        }
    }

    #[test]
    fn slug_normalize_and_validate_enforce_invariants_across_seeded_cases() {
        assert_eq!(
            normalize_slug("  HTTPS://My-Site.ChatGPT.Site/path "),
            "my-site"
        );
        assert_eq!(normalize_slug("http://demo-1.example.invalid/"), "demo-1");
        assert!(validate_slug("abc").is_ok());
        assert!(validate_slug("ab").is_err());
        assert!(validate_slug(&"a".repeat(63)).is_ok());
        assert!(validate_slug(&"a".repeat(64)).is_err());
        assert!(validate_slug("-abc").is_err());
        assert!(validate_slug("abc-").is_err());
        assert!(validate_slug("ab_c").is_err());

        let alphabet: &[u8] =
            b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_/. :";
        let mut seed: u64 = 0x5eed_9830_c0de_1234;
        for _ in 0..512 {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let len = ((seed >> 32) % 72) as usize;
            let mut raw = String::with_capacity(len + 24);
            if seed & 1 == 0 {
                raw.push_str("https://");
            }
            for _ in 0..len {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let idx = ((seed >> 40) as usize) % alphabet.len();
                raw.push(alphabet[idx] as char);
            }
            if seed & 2 == 0 {
                raw.push_str(".chatgpt.site/sub");
            }
            let once = normalize_slug(&raw);
            let twice = normalize_slug(&once);
            assert_eq!(once, twice, "normalize_slug must be idempotent for {raw:?}");
            if validate_slug(&once).is_ok() {
                assert!((3..=63).contains(&once.len()), "{once:?}");
                assert!(!once.starts_with('-') && !once.ends_with('-'), "{once:?}");
                assert!(
                    once.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                    "{once:?}"
                );
            }
        }
    }

    #[test]
    fn slug_save_gate_and_stale_check_guard_hold_across_all_transitions() {
        let clock = Clock {
            utc_offset: 0,
            pinned_now: Some(1_792_180_800),
            elapsed_since: None,
        };
        let mut page = Page::detail(clock, "s1".into());
        page.set_body(Ok(json!({
            "id": "s1",
            "title": "Launch page",
            "slug": "launch",
            "live_url": "https://launch.example.invalid",
            "updated_at": "2026-10-15T23:00:00Z"
        })));
        assert!(!page.can_save_slug());

        let (_, g1, s1) = page.set_slug_input("alpha").unwrap();
        assert!(!page.can_save_slug());
        let (_, g2, s2) = page.set_slug_input("bravo").unwrap();
        page.set_slug_check(g2, s2.clone(), Ok((true, None)));
        assert!(page.can_save_slug());
        assert_eq!(
            page.confirmed_slug_to_save(),
            Some(("s1".into(), "bravo".into()))
        );

        page.set_slug_check(g1, s1, Ok((false, Some("Taken".into()))));
        assert!(page.can_save_slug());

        let (_, g3, s3) = page.set_slug_input("charlie").unwrap();
        assert!(!page.can_save_slug());
        page.set_slug_check(g3, s3, Ok((false, Some("Already taken".into()))));
        assert!(!page.can_save_slug());
        assert!(page.confirmed_slug_to_save().is_none());

        assert!(page.set_slug_input("launch").is_none());
        assert!(!page.can_save_slug());
    }

    #[test]
    fn invite_recipient_validation_and_live_url_update_handle_edge_cases() {
        assert_eq!(
            validate_invite_recipient("  maya@example.com ").unwrap(),
            "maya@example.com"
        );
        assert_eq!(
            validate_invite_recipient("Alex Rivera").unwrap(),
            "Alex Rivera"
        );
        assert!(validate_invite_recipient("   ").is_err());
        assert!(validate_invite_recipient("bad@").is_err());
        assert!(validate_invite_recipient("@example.com").is_err());
        assert!(validate_invite_recipient("a@b").is_err());
        assert!(validate_invite_recipient("a@b@c.com").is_err());
        assert!(validate_invite_recipient("a b@example.com").is_err());
        assert_eq!(
            updated_slug_live_url(
                Some("https://launch.example.invalid/home"),
                "launch",
                "my-portfolio"
            )
            .as_deref(),
            Some("https://my-portfolio.example.invalid/home")
        );
        assert_eq!(updated_slug_live_url(None, "launch", "my-portfolio"), None);
    }
}
