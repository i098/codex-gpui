//! Settings ▸ Teams (`settings.teams`): the workspace's teams from the ChatGPT backend
//! (`/accounts/{account_id}/teams`). List the teams, create one and edit its name and
//! description, and open a team on its Activity and Members tabs, where a member can remove
//! people, transfer ownership, leave or delete the team. The app installs [`State`] and
//! answers its [`Action`]s.
mod activity;

use super::{
    Layer,
    account_page::{Kind, action, frame, paragraph, status},
    description, settings_row_content,
    worktrees::card,
};
use crate::{
    composer::{Composer, popover},
    confirmation::{Confirmation, Outcome},
    icon::icon,
    motion::{self, HoverFade},
    screens::{
        computer_use::Load,
        thread::view::menu::{ContextMenu, Item},
    },
    text,
};
pub use activity::Activity;
use gpui::{
    AnyElement, App, AppContext as _, BorrowAppContext as _, Context, Entity, Focusable as _,
    Global, InteractiveElement, IntoElement, ParentElement, Point, Render, SharedString,
    StatefulInteractiveElement, Styled, StyledImage as _, Window, anchored, deferred, div,
    prelude::FluentBuilder as _, px,
};
use serde_json::Value;
use std::{
    collections::HashSet,
    sync::Arc,
    time::{Duration, Instant},
};
use theme::{ActiveTheme as _, Theme};

#[derive(Clone, Debug, PartialEq)]
pub struct Team {
    pub id: String,
    pub name: String,
    pub description: String,
    pub avatar_id: Option<String>,
    pub avatar_url: Option<String>,
}

impl Team {
    pub fn from_value(item: &Value) -> Option<Self> {
        Some(Self {
            id: item["id"].as_str()?.to_owned(),
            name: item["name"].as_str()?.to_owned(),
            description: item["description"].as_str().unwrap_or_default().to_owned(),
            avatar_id: activity::avatar_id(item),
            avatar_url: activity::avatar_url(item),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub email: Option<String>,
    pub owner: bool,
    pub user: bool,
    pub service: bool,
    pub avatar_url: Option<String>,
}

impl Member {
    pub fn from_value(item: &Value) -> Option<Self> {
        let id = item["principal_id"].as_str()?;
        let email = item["email"].as_str().map(str::to_owned);
        Some(Self {
            id: id.to_owned(),
            name: item["display_name"]
                .as_str()
                .or(email.as_deref())
                .unwrap_or(id)
                .to_owned(),
            email,
            owner: item["role"] == "owner",
            user: item["principal_type"].as_str().is_none_or(|t| t == "user"),
            service: item["is_service_account"] == true,
            avatar_url: activity::avatar_url(item),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SharedKind {
    #[default]
    All,
    Sites,
    Tasks,
    Spaces,
    ScheduledTasks,
    Plugins,
}

impl SharedKind {
    pub const ALL: [SharedKind; 6] = [
        SharedKind::All,
        SharedKind::Sites,
        SharedKind::Tasks,
        SharedKind::Spaces,
        SharedKind::ScheduledTasks,
        SharedKind::Plugins,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SharedKind::All => "All",
            SharedKind::Sites => "Sites",
            SharedKind::Tasks => "Tasks",
            SharedKind::Spaces => "Spaces",
            SharedKind::ScheduledTasks => "Scheduled tasks",
            SharedKind::Plugins => "Plugins",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SharedItem {
    pub id: String,
    pub kind: SharedKind,
    pub title: String,
    pub subtitle: Option<String>,
}

impl SharedItem {
    pub fn from_site(item: &Value, team_id: &str) -> Option<Self> {
        if !belongs_to_team(item, team_id) {
            return None;
        }
        let id = item["id"].as_str()?;
        let title = non_empty(item, &["title", "name", "slug"]).unwrap_or(id);
        let subtitle = non_empty(item, &["live_url", "slug"]).map(str::to_owned);
        Some(Self {
            id: id.to_owned(),
            kind: SharedKind::Sites,
            title: title.to_owned(),
            subtitle,
        })
    }

    pub fn from_task(item: &Value, team_id: &str) -> Option<Self> {
        if !belongs_to_team(item, team_id) {
            return None;
        }
        let id = item["id"].as_str()?;
        let title = non_empty(item, &["title", "name"]).unwrap_or("Untitled task");
        let subtitle = non_empty(item, &["repository", "status"]).map(str::to_owned);
        Some(Self {
            id: id.to_owned(),
            kind: SharedKind::Tasks,
            title: title.to_owned(),
            subtitle,
        })
    }

    pub fn from_space(item: &Value, team_id: &str) -> Option<Self> {
        if !belongs_to_team(item, team_id) {
            return None;
        }
        let id = item["id"].as_str()?;
        let title = non_empty(item, &["title", "name"]).unwrap_or("Untitled space");
        let subtitle = non_empty(item, &["description"]).map(str::to_owned);
        Some(Self {
            id: id.to_owned(),
            kind: SharedKind::Spaces,
            title: title.to_owned(),
            subtitle,
        })
    }

    pub fn from_automation(item: &Value, team_id: &str) -> Option<Self> {
        let value = item
            .get("automation")
            .filter(|nested| !nested.is_null())
            .unwrap_or(item);
        if !belongs_to_team(value, team_id) && !belongs_to_team(item, team_id) {
            return None;
        }
        let id = value["id"].as_str()?;
        let title = non_empty(value, &["title", "name"]).unwrap_or("Untitled task");
        let subtitle = non_empty(value, &["prompt", "schedule"]).map(str::to_owned);
        Some(Self {
            id: id.to_owned(),
            kind: SharedKind::ScheduledTasks,
            title: title.to_owned(),
            subtitle,
        })
    }

    pub fn from_plugin(item: &Value, team_id: &str) -> Option<Self> {
        if !belongs_to_team(item, team_id) {
            return None;
        }
        let id = item["id"].as_str()?;
        let title = non_empty(item, &["name", "title"]).unwrap_or(id);
        let subtitle = non_empty(item, &["description", "summary"]).map(str::to_owned);
        Some(Self {
            id: id.to_owned(),
            kind: SharedKind::Plugins,
            title: title.to_owned(),
            subtitle,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SharedResources {
    pub items: Vec<SharedItem>,
    pub unavailable: Vec<String>,
}

fn non_empty<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|key| {
        value[*key]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    })
}

fn array_has_team(value: &Value, team_id: &str) -> bool {
    value.as_array().is_some_and(|items| {
        items.iter().any(|entry| {
            entry.as_str() == Some(team_id)
                || entry["id"].as_str() == Some(team_id)
                || entry["team_id"].as_str() == Some(team_id)
        })
    })
}

fn belongs_to_team(value: &Value, team_id: &str) -> bool {
    let target = team_id.trim();
    if target.is_empty() {
        return false;
    }
    value["team_id"].as_str() == Some(target)
        || value["owner_team_id"].as_str() == Some(target)
        || value["team"]["id"].as_str() == Some(target)
        || value["sharing"]["team_id"].as_str() == Some(target)
        || array_has_team(&value["shared_with_teams"], target)
        || array_has_team(&value["sharing"]["teams"], target)
        || array_has_team(&value["team_ids"], target)
}

pub fn filter_shared<'a>(
    items: &'a [SharedItem],
    kind: SharedKind,
    query: &str,
) -> Vec<&'a SharedItem> {
    let needle = query.trim().to_lowercase();
    items
        .iter()
        .filter(|item| kind == SharedKind::All || item.kind == kind)
        .filter(|item| {
            if needle.is_empty() {
                return true;
            }
            item.title.to_lowercase().contains(&needle)
                || item
                    .subtitle
                    .as_deref()
                    .is_some_and(|subtitle| subtitle.to_lowercase().contains(&needle))
        })
        .collect()
}

pub fn parse_member_ids(input: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for raw in input.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_owned()) {
            result.push(trimmed.to_owned());
        }
    }
    result
}

#[derive(Clone, Default)]
pub struct Detail {
    pub team_id: String,
    pub members: Load<Vec<Member>>,
    pub me: Option<String>,
    pub can_transfer: bool,
    pub pending: bool,
    pub error: Option<String>,
    pub exited: bool,
    pub add_seq: u64,
    pub activity: Load<Vec<Activity>>,
    pub cursor: Option<String>,
    pub loading_more: bool,
    pub shared: Load<SharedResources>,
}

#[derive(Clone, Debug)]
pub enum Action {
    Refresh,
    Create {
        name: String,
        description: String,
    },
    Edit {
        id: String,
        name: String,
        description: String,
    },
    Open {
        id: String,
    },
    ReloadShared,
    Join {
        id: String,
    },
    AddMembers {
        members: Vec<String>,
    },
    MoreActivity,
    Remove {
        member: String,
    },
    Transfer {
        member: String,
    },
    Delete,
}

pub type Dispatch = Arc<dyn Fn(Action, &mut App) + Send + Sync>;

#[derive(Clone, Default)]
pub struct State {
    pub available: bool,
    pub can_create: bool,
    pub teams: Load<Vec<Team>>,
    pub saving: bool,
    pub error: Option<String>,
    pub detail: Option<Detail>,
    pub join_team_id: Option<String>,
    pub join_pending: bool,
    pub join_error: Option<String>,
    pub joined_team_id: Option<String>,
    pub dispatch: Option<Dispatch>,
}
impl Global for State {}

pub fn request_join(id: String, cx: &mut App) {
    let trimmed = id.trim().to_owned();
    if trimmed.is_empty() {
        return;
    }
    if cx.has_global::<State>() {
        cx.update_global::<State, _>(|state, _| {
            state.join_team_id = Some(trimmed);
            state.join_error = None;
            state.joined_team_id = None;
        });
    }
}

pub fn dispatch(action: Action, cx: &mut App) {
    if let Some(dispatch) = cx.try_global::<State>().and_then(|s| s.dispatch.clone()) {
        dispatch(action, cx);
    }
}

pub fn available(cx: &App) -> bool {
    cx.try_global::<State>()
        .is_some_and(|state| state.available)
}

pub fn render(window: &mut Window, cx: &mut App) -> AnyElement {
    window
        .use_keyed_state("teams-settings", cx, |window, cx| {
            let shared_search =
                cx.new(|cx| Composer::settings_search("Search shared resources", cx));
            cx.observe(&shared_search, |_, _, cx| cx.notify()).detach();
            cx.observe_global::<State>(|this: &mut Teams, cx| {
                let state = cx.try_global::<State>().cloned();
                let now = this.motion_now(cx);
                let reduced = motion::reduced(cx);
                if this.submitted && state.as_ref().is_some_and(|state| !state.saving) {
                    this.submitted = false;
                    if state.as_ref().is_some_and(|state| state.error.is_none()) {
                        this.begin_close_form(now, reduced);
                    }
                }
                if let Some(detail) = state.as_ref().and_then(|s| s.detail.as_ref()) {
                    if this
                        .open
                        .as_ref()
                        .is_some_and(|team| team.id == detail.team_id)
                        && detail.add_seq > this.seen_add_seq
                    {
                        this.seen_add_seq = detail.add_seq;
                        this.begin_close_add_form(now, reduced);
                    }
                    if detail.exited
                        && this
                            .open
                            .as_ref()
                            .is_some_and(|team| team.id == detail.team_id)
                    {
                        this.begin_close_detail(now, reduced);
                    }
                }
                if let Some(joined_id) = state.as_ref().and_then(|s| s.joined_team_id.clone())
                    && this.join_form.as_ref().is_some_and(|form| form.submitted)
                {
                    let team = state
                        .as_ref()
                        .and_then(|s| match &s.teams {
                            Load::Ready(teams) => teams.iter().find(|t| t.id == joined_id).cloned(),
                            _ => None,
                        })
                        .unwrap_or_else(|| Team {
                            id: joined_id.clone(),
                            name: joined_id,
                            description: String::new(),
                            avatar_id: None,
                            avatar_url: None,
                        });
                    this.begin_close_join_form(now, reduced);
                    this.open = Some(team);
                    this.detail_exiting = false;
                    this.tab = Tab::Shared;
                    this.displayed_tab = Tab::Shared;
                    this.tab_exiting = false;
                    this.seen_add_seq = 0;
                    this.shared_filter = SharedKind::All;
                    this.displayed_shared_filter = SharedKind::All;
                    this.shared_exiting = false;
                    start_enter(&mut this.detail_fade, now, reduced, motion::MODERATE);
                    start_enter(&mut this.tab_fade, now, reduced, motion::BASIC);
                    start_enter(&mut this.shared_fade, now, reduced, motion::BASIC);
                }
                cx.notify();
            })
            .detach();
            dispatch(Action::Refresh, cx);
            let mut this = Teams {
                epoch: cx.background_executor().now(),
                form: None,
                submitted: false,
                add_form: None,
                seen_add_seq: 0,
                join_form: None,
                open: None,
                detail_fade: HoverFade::settled(0.0),
                detail_exiting: false,
                tab: Tab::Shared,
                displayed_tab: Tab::Shared,
                tab_fade: HoverFade::settled(1.0),
                tab_exiting: false,
                shared_filter: SharedKind::All,
                displayed_shared_filter: SharedKind::All,
                shared_fade: HoverFade::settled(1.0),
                shared_exiting: false,
                shared_search,
                confirmation: None,
                confirm_fade: HoverFade::settled(0.0),
                confirm_closing: false,
                menu: None,
                menu_fade: HoverFade::settled(0.0),
                last_menu: None,
                closing_menu: None,
                layer: Layer::default(),
            };
            if let Some(pending_id) = cx
                .try_global::<State>()
                .and_then(|s| s.join_team_id.clone())
            {
                this.open_join_form(Some(&pending_id), window, cx);
            }
            this
        })
        .into_any_element()
}

fn start_enter(fade: &mut HoverFade, now: Duration, reduced: bool, duration: Duration) {
    if reduced {
        *fade = HoverFade::settled(1.0);
        return;
    }
    *fade = HoverFade::settled(0.0);
    fade.transition(1.0, now, duration, motion::EASE_ENTER);
}

fn start_exit(fade: &mut HoverFade, now: Duration, reduced: bool, duration: Duration) {
    if reduced {
        *fade = HoverFade::settled(0.0);
        return;
    }
    fade.transition(0.0, now, duration, motion::EASE_EXIT);
}

struct Form {
    id: Option<String>,
    name: Entity<Composer>,
    description: Entity<Composer>,
    empty_name: bool,
    closing: bool,
    fade: HoverFade,
}

struct AddMembersForm {
    input: Entity<Composer>,
    empty: bool,
    closing: bool,
    fade: HoverFade,
}

struct JoinForm {
    input: Entity<Composer>,
    empty: bool,
    submitted: bool,
    closing: bool,
    fade: HoverFade,
}

#[derive(Clone)]
struct MenuSnapshot {
    position: Point<gpui::Pixels>,
    items: Vec<(SharedString, bool)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tab {
    Shared,
    Activity,
    Members,
}

struct Teams {
    epoch: Instant,
    form: Option<Form>,
    submitted: bool,
    add_form: Option<AddMembersForm>,
    seen_add_seq: u64,
    join_form: Option<JoinForm>,
    open: Option<Team>,
    detail_fade: HoverFade,
    detail_exiting: bool,
    tab: Tab,
    displayed_tab: Tab,
    tab_fade: HoverFade,
    tab_exiting: bool,
    shared_filter: SharedKind,
    displayed_shared_filter: SharedKind,
    shared_fade: HoverFade,
    shared_exiting: bool,
    shared_search: Entity<Composer>,
    confirmation: Option<Entity<Confirmation>>,
    confirm_fade: HoverFade,
    confirm_closing: bool,
    menu: Option<ContextMenu>,
    menu_fade: HoverFade,
    last_menu: Option<MenuSnapshot>,
    closing_menu: Option<MenuSnapshot>,
    layer: Layer,
}

impl Teams {
    fn motion_now(&self, cx: &App) -> Duration {
        cx.background_executor().now() - self.epoch
    }

    fn begin_close_form(&mut self, now: Duration, reduced: bool) {
        let Some(form) = &mut self.form else { return };
        if reduced {
            self.form = None;
            return;
        }
        form.closing = true;
        start_exit(&mut form.fade, now, false, motion::MODERATE);
    }

    fn begin_close_add_form(&mut self, now: Duration, reduced: bool) {
        let Some(form) = &mut self.add_form else {
            return;
        };
        if reduced {
            self.add_form = None;
            return;
        }
        form.closing = true;
        start_exit(&mut form.fade, now, false, motion::MODERATE);
    }

    fn begin_close_join_form(&mut self, now: Duration, reduced: bool) {
        let Some(form) = &mut self.join_form else {
            return;
        };
        form.submitted = false;
        if reduced {
            self.join_form = None;
            return;
        }
        form.closing = true;
        start_exit(&mut form.fade, now, false, motion::MODERATE);
    }

    fn begin_close_detail(&mut self, now: Duration, reduced: bool) {
        if reduced {
            self.open = None;
            self.detail_exiting = false;
            return;
        }
        self.detail_exiting = true;
        start_exit(&mut self.detail_fade, now, false, motion::BASIC);
    }

    fn open_form(&mut self, team: Option<&Team>, window: &mut Window, cx: &mut Context<Self>) {
        if team.is_none()
            && !cx
                .try_global::<State>()
                .is_some_and(|state| state.can_create)
        {
            return;
        }
        let field = |placeholder, label, value: &str, cx: &mut Context<Self>| {
            cx.new(|cx| Composer::settings_compact_field(placeholder, value, cx).field_label(label))
        };
        let (name, description) = team.map_or(("", ""), |t| (&t.name, &t.description));
        let name = field("Team name", "Name", name, cx);
        let description = field(
            "Description—what does your team work on?",
            "Description",
            description,
            cx,
        );
        window.focus(&name.focus_handle(cx), cx);
        let now = self.motion_now(cx);
        let mut fade = HoverFade::settled(0.0);
        start_enter(&mut fade, now, motion::reduced(cx), motion::MODERATE);
        self.form = Some(Form {
            id: team.map(|t| t.id.clone()),
            name,
            description,
            empty_name: false,
            closing: false,
            fade,
        });
        if cx.has_global::<State>() {
            cx.update_global::<State, _>(|state, _| state.error = None);
        }
        cx.notify();
    }

    fn open_add_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            Composer::settings_compact_field("user-id-1, user-id-2", "", cx)
                .field_label("Member IDs")
        });
        window.focus(&input.focus_handle(cx), cx);
        let now = self.motion_now(cx);
        let mut fade = HoverFade::settled(0.0);
        start_enter(&mut fade, now, motion::reduced(cx), motion::MODERATE);
        self.add_form = Some(AddMembersForm {
            input,
            empty: false,
            closing: false,
            fade,
        });
        cx.notify();
    }

    fn submit_add_members(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &mut self.add_form else {
            return;
        };
        if form.closing {
            return;
        }
        let raw = form.input.read(cx).field_text().to_owned();
        let members = parse_member_ids(&raw);
        form.empty = members.is_empty();
        if form.empty {
            cx.notify();
            return;
        }
        dispatch(Action::AddMembers { members }, cx);
        cx.notify();
    }

    fn open_join_form(
        &mut self,
        initial: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            Composer::settings_compact_field("Team ID", initial.unwrap_or_default(), cx)
                .field_label("Team ID")
        });
        window.focus(&input.focus_handle(cx), cx);
        let now = self.motion_now(cx);
        let mut fade = HoverFade::settled(0.0);
        start_enter(&mut fade, now, motion::reduced(cx), motion::MODERATE);
        self.join_form = Some(JoinForm {
            input,
            empty: false,
            submitted: false,
            closing: false,
            fade,
        });
        if cx.has_global::<State>() {
            cx.update_global::<State, _>(|state, _| {
                state.join_error = None;
                state.joined_team_id = None;
            });
        }
        cx.notify();
    }

    fn submit_join(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &mut self.join_form else {
            return;
        };
        if form.closing
            || cx
                .try_global::<State>()
                .is_some_and(|state| state.join_pending)
        {
            return;
        }
        let id = form.input.read(cx).field_text().trim().to_owned();
        form.empty = id.is_empty();
        if form.empty {
            cx.notify();
            return;
        }
        form.submitted = true;
        dispatch(Action::Join { id }, cx);
        cx.notify();
    }

    fn select_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.tab == tab && !self.tab_exiting {
            return;
        }
        let now = self.motion_now(cx);
        let reduced = motion::reduced(cx);
        self.tab = tab;
        if reduced || self.displayed_tab == tab {
            self.displayed_tab = tab;
            self.tab_exiting = false;
            start_enter(&mut self.tab_fade, now, reduced, motion::BASIC);
        } else {
            self.tab_exiting = true;
            start_exit(&mut self.tab_fade, now, false, motion::BASIC);
        }
        cx.notify();
    }

    fn select_shared_filter(&mut self, filter: SharedKind, cx: &mut Context<Self>) {
        if self.shared_filter == filter && !self.shared_exiting {
            return;
        }
        let now = self.motion_now(cx);
        let reduced = motion::reduced(cx);
        self.shared_filter = filter;
        if reduced || self.displayed_shared_filter == filter {
            self.displayed_shared_filter = filter;
            self.shared_exiting = false;
            start_enter(&mut self.shared_fade, now, reduced, motion::BASIC);
        } else {
            self.shared_exiting = true;
            start_exit(&mut self.shared_fade, now, false, motion::BASIC);
        }
        cx.notify();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &mut self.form else { return };
        if form.closing || cx.try_global::<State>().is_some_and(|state| state.saving) {
            return;
        }
        if form.id.is_none()
            && !cx
                .try_global::<State>()
                .is_some_and(|state| state.can_create)
        {
            return;
        }
        let name = form.name.read(cx).field_text().trim().to_owned();
        let description = form.description.read(cx).field_text().trim().to_owned();
        form.empty_name = name.is_empty();
        if form.empty_name {
            cx.notify();
            return;
        }
        self.submitted = true;
        let id = form.id.clone();
        dispatch(
            match id {
                Some(id) => Action::Edit {
                    id,
                    name,
                    description,
                },
                None => Action::Create { name, description },
            },
            cx,
        );
        cx.notify();
    }

    fn form_view(
        &self,
        form: &Form,
        progress: f32,
        state: &State,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let field = |label: &'static str, editor: &Entity<Composer>| {
            div()
                .debug_selector(move || format!("teams-field-{label}"))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(text(label, 13., 18., 500., t.text))
                .child(editor.clone())
        };
        let (title, submit) = if form.id.is_some() {
            ("Edit team", "Save changes")
        } else {
            ("Create a team", "Create")
        };
        let body = div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .p(px(16.))
            .child(text(title, 16., 22., 500., t.text))
            .child(field("Name", &form.name))
            .when(form.empty_name, |d| {
                d.child(status("Enter a team name", true, t))
            })
            .child(field("Description", &form.description))
            .children(state.error.clone().map(|message| status(message, true, t)))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        action("teams-cancel", "Cancel", Kind::Secondary, false, t).on_click(
                            cx.listener(|this, _, _, cx| {
                                let now = this.motion_now(cx);
                                this.begin_close_form(now, motion::reduced(cx));
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        action("teams-save", submit, Kind::Primary, state.saving, t)
                            .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
                    ),
            );
        animated_box(progress, card(vec![body], Some(&self.layer), t))
    }

    fn join_form_view(
        &self,
        form: &JoinForm,
        progress: f32,
        state: &State,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let body = div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .p(px(16.))
            .child(text("Join a team", 16., 22., 500., t.text))
            .child(
                div()
                    .debug_selector(|| "teams-join-field".into())
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(text("Team ID", 13., 18., 500., t.text))
                    .child(form.input.clone()),
            )
            .when(form.empty, |d| d.child(status("Enter a team ID", true, t)))
            .children(
                state
                    .join_error
                    .clone()
                    .map(|message| status(message, true, t)),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        action("teams-join-cancel", "Cancel", Kind::Secondary, false, t).on_click(
                            cx.listener(|this, _, _, cx| {
                                if cx.has_global::<State>() {
                                    cx.update_global::<State, _>(|state, _| {
                                        state.join_team_id = None;
                                        state.join_error = None;
                                    });
                                }
                                let now = this.motion_now(cx);
                                this.begin_close_join_form(now, motion::reduced(cx));
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        action(
                            "teams-join-submit",
                            "Join team",
                            Kind::Primary,
                            state.join_pending,
                            t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.submit_join(cx))),
                    ),
            );
        animated_box(progress, card(vec![body], Some(&self.layer), t))
    }

    fn add_members_view(
        &self,
        form: &AddMembersForm,
        progress: f32,
        detail: &Detail,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(16.))
            .child(text("Add members", 15., 20., 500., t.text))
            .child(
                div()
                    .debug_selector(|| "teams-add-members-field".into())
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(text("User IDs", 13., 18., 500., t.text))
                    .child(form.input.clone()),
            )
            .when(form.empty, |d| {
                d.child(status("Enter at least one member ID", true, t))
            })
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        action("teams-add-cancel", "Cancel", Kind::Secondary, false, t).on_click(
                            cx.listener(|this, _, _, cx| {
                                let now = this.motion_now(cx);
                                this.begin_close_add_form(now, motion::reduced(cx));
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        action("teams-add-submit", "Add", Kind::Primary, detail.pending, t)
                            .on_click(cx.listener(|this, _, _, cx| this.submit_add_members(cx))),
                    ),
            );
        animated_box(progress, card(vec![body], Some(&self.layer), t))
    }

    fn list_view(&self, teams: &[Team], t: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        if teams.is_empty() {
            return div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(8.))
                .child(text("No teams yet", 16., 22., 500., t.text))
                .child(paragraph(
                    "Bring people together to share chats, spaces, and scheduled tasks",
                    t,
                ));
        }
        let rows = teams
            .iter()
            .enumerate()
            .map(|(index, team)| {
                let edit = team.clone();
                let open = team.clone();
                let detail = (!team.description.is_empty())
                    .then(|| description(&team.description, t).into_any_element());
                let avatar_label = team.avatar_id.as_deref().unwrap_or(&team.name);
                let row = div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .pl(px(16.))
                    .child(avatar_disc(
                        team.avatar_url.as_deref(),
                        avatar_label,
                        28.,
                        t,
                    ))
                    .child(
                        div().flex_1().min_w_0().child(
                            settings_row_content(
                                team.name.clone(),
                                detail,
                                action(
                                    format!("teams-edit-{index}"),
                                    "Edit",
                                    Kind::Secondary,
                                    false,
                                    t,
                                )
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.open_form(Some(&edit), window, cx)
                                }))
                                .into_any_element(),
                                t,
                            )
                            .pl_0(),
                        ),
                    )
                    .id(format!("teams-row-{index}"))
                    .debug_selector(move || format!("teams-row-{index}"))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.open_team(open.clone(), cx)));
                div().child(row)
            })
            .collect();
        div().child(card(rows, Some(&self.layer), t))
    }

    fn open_team(&mut self, team: Team, cx: &mut Context<Self>) {
        let now = self.motion_now(cx);
        let reduced = motion::reduced(cx);
        dispatch(
            Action::Open {
                id: team.id.clone(),
            },
            cx,
        );
        self.open = Some(team);
        self.detail_exiting = false;
        self.tab = Tab::Shared;
        self.displayed_tab = Tab::Shared;
        self.tab_exiting = false;
        self.shared_filter = SharedKind::All;
        self.displayed_shared_filter = SharedKind::All;
        self.shared_exiting = false;
        self.add_form = None;
        self.seen_add_seq = 0;
        start_enter(&mut self.detail_fade, now, reduced, motion::MODERATE);
        start_enter(&mut self.tab_fade, now, reduced, motion::BASIC);
        start_enter(&mut self.shared_fade, now, reduced, motion::BASIC);
        cx.notify();
    }

    fn tabs(&self, t: &Theme, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        div()
            .id("teams-tabs")
            .role(gpui::Role::TabList)
            .aria_label("Team sections")
            .flex()
            .gap(px(4.))
            .children(
                [
                    (Tab::Shared, "Shared"),
                    (Tab::Activity, "Activity"),
                    (Tab::Members, "Members"),
                ]
                .map(|(tab, label)| {
                    let selected = self.tab == tab;
                    let id = format!("teams-tab-{}", label.to_lowercase());
                    div()
                        .id(SharedString::from(id.clone()))
                        .debug_selector(move || id.clone())
                        .role(gpui::Role::Tab)
                        .aria_selected(selected)
                        .h(px(36.))
                        .px(px(16.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .cursor_pointer()
                        .when(selected, |d| d.bg(t.ghost_hover))
                        .when(!selected, |d| d.hover(|s| s.bg(t.ghost_hover.opacity(0.5))))
                        .child(text(
                            label,
                            13.,
                            18.571_428,
                            500.,
                            if selected { t.text } else { t.text_secondary },
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_tab(tab, cx);
                        }))
                }),
            )
    }

    fn shared_view(
        &self,
        detail: &Detail,
        progress: f32,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let filters = div()
            .id("teams-shared-filter")
            .role(gpui::Role::TabList)
            .aria_label("Shared resource types")
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .children(SharedKind::ALL.into_iter().map(|kind| {
                let selected = self.shared_filter == kind;
                let id = format!(
                    "teams-shared-filter-{}",
                    kind.label().to_lowercase().replace(' ', "-")
                );
                div()
                    .id(SharedString::from(id.clone()))
                    .debug_selector(move || id.clone())
                    .role(gpui::Role::Tab)
                    .aria_selected(selected)
                    .h(px(28.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .border_1()
                    .border_color(if selected { t.text } else { t.border })
                    .cursor_pointer()
                    .when(selected, |d| d.bg(t.ghost_hover))
                    .when(!selected, |d| d.hover(|s| s.bg(t.ghost_hover.opacity(0.5))))
                    .child(text(
                        kind.label(),
                        12.,
                        16.,
                        500.,
                        if selected { t.text } else { t.text_secondary },
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_shared_filter(kind, cx);
                    }))
            }));

        let search = div()
            .debug_selector(|| "teams-shared-search".into())
            .w_full()
            .max_w(px(320.))
            .child(self.shared_search.clone());

        let query = self.shared_search.read(cx).field_text().to_owned();
        let body = match &detail.shared {
            Load::Loading => div().child(status("Loading shared resources…", false, t)),
            Load::Failed(_) => div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(12.))
                .child(status("Unable to load shared resources", true, t))
                .child(
                    action("teams-shared-retry", "Retry", Kind::Secondary, false, t)
                        .on_click(cx.listener(|_, _, _, cx| dispatch(Action::ReloadShared, cx))),
                ),
            Load::Ready(resources) => {
                let filtered =
                    filter_shared(&resources.items, self.displayed_shared_filter, &query);
                let partial = (!resources.unavailable.is_empty()).then(|| {
                    status(
                        format!("Could not load: {}", resources.unavailable.join(", ")),
                        false,
                        t,
                    )
                });
                let list = if resources.items.is_empty() {
                    div().child(status("No shared resources yet", false, t))
                } else if filtered.is_empty() {
                    div().child(status("No matching resources", false, t))
                } else {
                    let count = match filtered.len() {
                        1 => "1 resource".to_owned(),
                        n => format!("{n} resources"),
                    };
                    let rows = filtered
                        .into_iter()
                        .map(|item| {
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.))
                                .px(px(16.))
                                .py(px(12.))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .child(text(
                                            item.title.clone(),
                                            13.,
                                            18.571_428,
                                            500.,
                                            t.text,
                                        ))
                                        .children(
                                            item.subtitle
                                                .as_deref()
                                                .map(|line| description(line, t)),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .px(px(8.))
                                        .py(px(2.))
                                        .rounded_full()
                                        .border_1()
                                        .border_color(t.border)
                                        .child(text(
                                            item.kind.label(),
                                            11.,
                                            14.,
                                            500.,
                                            t.text_secondary,
                                        )),
                                )
                        })
                        .collect();
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(status(count, false, t))
                        .child(card(rows, Some(&self.layer), t))
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .children(partial)
                    .child(animated_box(progress, list))
            }
        };

        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(filters)
                    .child(search),
            )
            .child(body)
    }

    fn members_view(
        &self,
        detail: &Detail,
        add_progress: f32,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let members = match &detail.members {
            Load::Loading => return div().child(status("Loading members…", false, t)),
            Load::Failed(_) => return self.retry("Unable to load members", t, cx),
            Load::Ready(members) => members,
        };
        let count = match members.len() {
            1 => "1 member".to_owned(),
            n => format!("{n} members"),
        };
        let (me, last) = viewer(detail, members);
        let owner = me.is_some_and(|me| me.owner);
        let add_button = me.map(|_| {
            action(
                "teams-add-members",
                "Add members",
                Kind::Primary,
                detail.pending,
                t,
            )
            .when(!detail.pending, |b| {
                b.cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| this.open_add_form(window, cx)))
            })
        });
        let add_panel = self
            .add_form
            .as_ref()
            .map(|form| self.add_members_view(form, add_progress, detail, t, cx));
        let roster = if members.is_empty() {
            div().child(status("No members yet", false, t))
        } else {
            let rows = members
                .iter()
                .enumerate()
                .map(|(index, member)| {
                    let badge = member.owner.then(|| {
                        div()
                            .flex_none()
                            .px(px(6.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(t.border)
                            .child(text("Owner", 12., 16., 500., t.text_secondary))
                    });
                    let menu = (me.is_some() && member.user).then(|| {
                        let yourself = me.is_some_and(|me| me.id == member.id);
                        let transfer = detail.can_transfer && owner && !yourself && !member.service;
                        let remove = if yourself {
                            "Leave team"
                        } else {
                            "Remove member"
                        };
                        let removable = !(member.owner && (!yourself || !last));
                        let subject = member.id.clone();
                        let pending = detail.pending;
                        div()
                            .id(("teams-member-actions", index))
                            .debug_selector(move || format!("teams-member-actions-{index}"))
                            .role(gpui::Role::Button)
                            .aria_label("Member actions")
                            .flex_none()
                            .size(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.))
                            .when(pending, |d| d.opacity(0.5))
                            .when(!pending, |d| {
                                d.cursor_pointer().hover(|s| s.bg(t.ghost_hover))
                            })
                            .child(icon("thread-chat-actions", 16., t.text_tertiary))
                            .on_click(cx.listener(
                                move |this, event: &gpui::ClickEvent, window, cx| {
                                    if pending {
                                        return;
                                    }
                                    let mut items = Vec::with_capacity(2);
                                    if transfer {
                                        items.push(Item::new(
                                            "transfer",
                                            "Transfer ownership",
                                            true,
                                        ));
                                    }
                                    items.push(Item::new("remove", remove, removable));
                                    let now = this.motion_now(cx);
                                    this.closing_menu = None;
                                    this.last_menu = Some(MenuSnapshot {
                                        position: event.position(),
                                        items: items
                                            .iter()
                                            .filter(|item| !item.separator)
                                            .map(|item| (item.label.clone(), item.enabled))
                                            .collect(),
                                    });
                                    start_enter(
                                        &mut this.menu_fade,
                                        now,
                                        motion::reduced(cx),
                                        motion::BASIC,
                                    );
                                    this.menu = Some(ContextMenu::open(
                                        items,
                                        subject.clone(),
                                        event.position(),
                                        window,
                                        cx,
                                    ));
                                    cx.notify();
                                },
                            ))
                    });
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(16.))
                        .py(px(12.))
                        .child(avatar_disc(
                            member.avatar_url.as_deref(),
                            &member.name,
                            28.,
                            t,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(text(
                                            member.name.clone(),
                                            13.,
                                            18.571_428,
                                            500.,
                                            t.text,
                                        ))
                                        .children(badge),
                                )
                                .children(
                                    member.email.as_deref().map(|email| description(email, t)),
                                ),
                        )
                        .children(menu)
                })
                .collect();
            div().child(card(rows, Some(&self.layer), t))
        };
        let buttons = me.map(|me| {
            let yourself = me.id.clone();
            let leave_blocked = owner && !last;
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    action(
                        "teams-delete",
                        "Delete team",
                        Kind::Danger,
                        !owner || detail.pending,
                        t,
                    )
                    .when(owner && !detail.pending, |b| {
                        b.cursor_pointer().on_click(
                            cx.listener(|this, _, window, cx| this.confirm_delete(window, cx)),
                        )
                    }),
                )
                .child(
                    action(
                        "teams-leave",
                        "Leave team",
                        Kind::Secondary,
                        leave_blocked || detail.pending,
                        t,
                    )
                    .when(!leave_blocked && !detail.pending, |b| {
                        b.cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.confirm_remove(&yourself, window, cx)
                            }))
                    }),
                )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(status(count, false, t))
                    .children(add_button),
            )
            .children(add_panel)
            .children(detail.error.clone().map(|error| status(error, true, t)))
            .child(roster)
            .children(buttons)
    }

    fn activate_menu(
        &mut self,
        id: &'static str,
        member: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            "transfer" => {
                let Some(name) = self.member(&member, cx).map(|m| m.name) else {
                    return;
                };
                self.confirm(
                    format!("Make {name} the team owner?"),
                    "You’ll stay in the team as a member. Any shared connections the new owner can’t access will be disabled for the whole team.",
                    "Transfer ownership",
                    false,
                    Action::Transfer { member },
                    window,
                    cx,
                );
            }
            "remove" => self.confirm_remove(&member, window, cx),
            _ => {}
        }
    }

    fn member(&self, id: &str, cx: &App) -> Option<Member> {
        let detail = cx.try_global::<State>()?.detail.as_ref()?;
        let Load::Ready(members) = &detail.members else {
            return None;
        };
        members.iter().find(|m| m.id == id).cloned()
    }

    fn confirm_remove(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(detail) = cx.try_global::<State>().and_then(|s| s.detail.clone()) else {
            return;
        };
        let Load::Ready(members) = &detail.members else {
            return;
        };
        let Some(member) = members.iter().find(|m| m.id == id) else {
            return;
        };
        let (me, last) = viewer(&detail, members);
        let yourself = me.is_some_and(|me| me.id == member.id);
        if last && !me.is_some_and(|me| me.owner) {
            cx.update_global::<State, _>(|state, _| {
                if let Some(detail) = &mut state.detail {
                    detail.error = Some("You don't have permission to delete this team".into());
                }
            });
            return;
        }
        let name = &member.name;
        let (title, description, label, action) = match (last, yourself) {
            (true, true) => (
                "Leave team?".to_owned(),
                "You’re the last member of this team. You can delete the team instead.".to_owned(),
                "Delete team",
                Action::Delete,
            ),
            (true, false) => (
                format!("Remove {name}?"),
                format!("{name} is the last member of this team. You can delete the team instead."),
                "Delete team",
                Action::Delete,
            ),
            (false, true) => (
                "Leave team?".to_owned(),
                "You’ll lose access granted by this team. Access through other memberships is unchanged.".to_owned(),
                "Leave team",
                Action::Remove { member: member.id.clone() },
            ),
            (false, false) => (
                format!("Remove {name}?"),
                "Access granted through other memberships is unchanged".to_owned(),
                "Remove member",
                Action::Remove { member: member.id.clone() },
            ),
        };
        self.confirm(title, description, label, true, action, window, cx);
    }

    fn confirm_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(team) = &self.open else { return };
        let title = format!("Delete {}?", team.name);
        self.confirm(
            title,
            "This team will be permanently deleted",
            "Delete team",
            true,
            Action::Delete,
            window,
            cx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn confirm(
        &mut self,
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
        label: &'static str,
        destructive: bool,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dialog = cx.new(|cx| {
            let dialog = Confirmation::new(title, description, label, window, cx).settings_style();
            if destructive {
                dialog.destructive()
            } else {
                dialog
            }
        });
        cx.subscribe(&dialog, move |this, _, outcome, cx| {
            if *outcome == Outcome::Confirm {
                dispatch(action.clone(), cx);
            }
            let now = this.motion_now(cx);
            if motion::reduced(cx) {
                this.confirmation = None;
                this.confirm_closing = false;
            } else {
                this.confirm_closing = true;
                start_exit(&mut this.confirm_fade, now, false, motion::BASIC);
            }
            cx.notify();
        })
        .detach();
        let now = self.motion_now(cx);
        start_enter(
            &mut self.confirm_fade,
            now,
            motion::reduced(cx),
            motion::BASIC,
        );
        self.confirm_closing = false;
        window.focus(&dialog.focus_handle(cx), cx);
        self.confirmation = Some(dialog);
        cx.notify();
    }

    fn activity_view(&self, detail: &Detail, t: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let items = match &detail.activity {
            Load::Loading => return div().child(status("Loading activity…", false, t)),
            Load::Failed(_) => return self.retry("Team activity could not be loaded", t, cx),
            Load::Ready(items) if items.is_empty() && detail.cursor.is_none() => {
                return div().child(status("No activity yet", false, t));
            }
            Load::Ready(items) => items,
        };
        let now = chrono::Local::now();
        let mut days: Vec<(chrono::NaiveDate, Vec<&Activity>)> = Vec::new();
        for item in items {
            let Some(day) = local(&item.created_at).map(|time| time.date_naive()) else {
                continue;
            };
            match days.last_mut() {
                Some((last, group)) if *last == day => group.push(item),
                _ => days.push((day, vec![item])),
            }
        }
        let groups = days.into_iter().map(|(day, group)| {
            let rows = group
                .into_iter()
                .map(|item| {
                    let time = local(&item.created_at)
                        .map(|time| time.format("%-I:%M %p").to_string())
                        .unwrap_or_default();
                    let label = item.actor_name.as_deref().unwrap_or("?");
                    div()
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap(px(16.))
                        .px(px(16.))
                        .py(px(12.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_start()
                                .gap(px(10.))
                                .child(avatar_disc(item.actor_avatar_url.as_deref(), label, 24., t))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .child(
                                            text(
                                                item.message.clone(),
                                                13.,
                                                18.571_428,
                                                500.,
                                                t.text,
                                            )
                                            .whitespace_normal(),
                                        )
                                        .children(
                                            item.details.iter().map(|line| description(line, t)),
                                        ),
                                ),
                        )
                        .child(text(time, 12., 16., 430., t.text_secondary).flex_none())
                })
                .collect();
            div()
                .flex()
                .flex_col()
                .child(div().px(px(16.)).pb(px(8.)).child(text(
                    day_label(day, now.date_naive()),
                    14.,
                    20.,
                    430.,
                    t.text_secondary,
                )))
                .child(card(rows, Some(&self.layer), t))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(24.))
            .children(groups)
            .when(detail.cursor.is_some(), |d| {
                d.child(
                    div().flex().justify_center().child(
                        action(
                            "teams-activity-more",
                            "Load more",
                            Kind::Secondary,
                            detail.loading_more,
                            t,
                        )
                        .on_click(cx.listener(|_, _, _, cx| dispatch(Action::MoreActivity, cx))),
                    ),
                )
            })
    }

    fn closing_menu_overlay(
        &self,
        snapshot: &MenuSnapshot,
        progress: f32,
        t: &Theme,
    ) -> AnyElement {
        let rows = snapshot.items.iter().map(|(label, enabled)| {
            div()
                .h(px(28.5625))
                .px(px(8.))
                .rounded(px(12.))
                .flex()
                .items_center()
                .child(
                    text(
                        label.clone(),
                        13.,
                        18.5714,
                        430.,
                        if *enabled { t.text } else { t.text_tertiary },
                    )
                    .flex_1(),
                )
        });
        let popup = animated_box(
            progress,
            popover(t, 220., |d| d.children(rows)).ml_0().pl_0(),
        );
        deferred(anchored().position(snapshot.position).child(popup)).into_any_element()
    }

    /// An error line and Retry, which reopens the team.
    fn retry(&self, message: &'static str, t: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(12.))
            .child(status(message, true, t))
            .child(
                action("teams-detail-retry", "Retry", Kind::Secondary, false, t).on_click(
                    cx.listener(|this, _, _, cx| {
                        if let Some(team) = this.open.clone() {
                            this.open_team(team, cx);
                        }
                    }),
                ),
            )
    }

    fn detail_view(
        &self,
        team: &Team,
        state: &State,
        motion: DetailMotion,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let back = action("teams-back", "Teams", Kind::Secondary, false, t).on_click(cx.listener(
            |this, _, _, cx| {
                let now = this.motion_now(cx);
                this.begin_close_detail(now, motion::reduced(cx));
                cx.notify();
            },
        ));
        let detail = state
            .detail
            .as_ref()
            .filter(|detail| detail.team_id == team.id)
            .cloned()
            .unwrap_or_default();
        let panel = match self.displayed_tab {
            Tab::Shared => self.shared_view(&detail, motion.shared, t, cx),
            Tab::Activity => self.activity_view(&detail, t, cx),
            Tab::Members => self.members_view(&detail, motion.add, t, cx),
        };
        let avatar_label = team.avatar_id.as_deref().unwrap_or(&team.name);
        animated_box(
            motion.detail,
            div()
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(back)
                        .child(avatar_disc(
                            team.avatar_url.as_deref(),
                            avatar_label,
                            32.,
                            t,
                        )),
                )
                .child(self.tabs(t, cx))
                .child(animated_box(motion.tab, panel)),
        )
    }
}

struct DetailMotion {
    tab: f32,
    shared: f32,
    add: f32,
    detail: f32,
}

fn animated_box(progress: f32, child: impl IntoElement) -> gpui::Div {
    let clamped = progress.clamp(0.0, 1.0);
    div()
        .opacity(clamped)
        .mt(px((1.0 - clamped) * 6.0))
        .child(child)
}

fn initials(label: &str) -> String {
    let mut chars = label
        .split(|c: char| c.is_whitespace() || c == '@' || c == '.' || c == '-' || c == '_')
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.chars().find(|c| c.is_alphanumeric()));
    let first = chars.next();
    let second = chars.next();
    match (first, second) {
        (Some(a), Some(b)) => format!("{}{}", a.to_uppercase(), b.to_uppercase()),
        (Some(a), None) => {
            let mut single = label.chars().filter(|c| c.is_alphanumeric());
            let _ = single.next();
            match single.next() {
                Some(b) => format!("{}{}", a.to_uppercase(), b.to_uppercase()),
                None => a.to_uppercase().to_string(),
            }
        }
        (None, _) => "?".to_owned(),
    }
}

fn avatar_disc(url: Option<&str>, label: &str, size: f32, t: &Theme) -> gpui::Div {
    let fallback_text = initials(label);
    let fallback_color = t.text_secondary;
    let fallback_bg = t.primary_soft_alpha;
    let font_size = (size * 0.42).max(10.);
    let disc = div()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .bg(fallback_bg);
    match url {
        Some(url) => disc.child(
            gpui::img(SharedString::from(url.to_owned()))
                .size_full()
                .object_fit(gpui::ObjectFit::Cover)
                .with_fallback(move || {
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(fallback_bg)
                        .child(text(
                            fallback_text.clone(),
                            font_size,
                            font_size,
                            500.,
                            fallback_color,
                        ))
                        .into_any_element()
                }),
        ),
        None => disc.child(text(
            fallback_text,
            font_size,
            font_size,
            500.,
            fallback_color,
        )),
    }
}

/// The signed-in member, and whether the team has one person left (`jr`'s `D` and `A`).
fn viewer<'a>(detail: &Detail, members: &'a [Member]) -> (Option<&'a Member>, bool) {
    let me = detail
        .me
        .as_deref()
        .and_then(|me| members.iter().find(|m| m.user && m.id == me));
    (me, members.iter().filter(|m| m.user).count() == 1)
}

fn local(time: &str) -> Option<chrono::DateTime<chrono::Local>> {
    chrono::DateTime::parse_from_rfc3339(time)
        .ok()
        .map(|time| time.with_timezone(&chrono::Local))
}

/// `Fn`: `Today`, `Yesterday, Nov 24`, else the weekday and date, with the year when it differs.
fn day_label(day: chrono::NaiveDate, today: chrono::NaiveDate) -> String {
    use chrono::Datelike as _;
    if day == today {
        "Today".into()
    } else if today.pred_opt() == Some(day) {
        day.format("Yesterday, %b %-d").to_string()
    } else if day.year() == today.year() {
        day.format("%A, %b %-d").to_string()
    } else {
        day.format("%A, %b %-d, %Y").to_string()
    }
}

impl Render for Teams {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let state = cx.try_global::<State>().cloned().unwrap_or_default();
        let now = self.motion_now(cx);
        let reduced = motion::reduced(cx);
        let mut animating = false;

        let form_progress = if let Some(form) = &self.form {
            if form.fade.is_animating(now) {
                animating = true;
            } else if form.closing {
                let page = cx.entity();
                window.defer(cx, move |_, cx| {
                    page.update(cx, |this, cx| {
                        if this.form.as_ref().is_some_and(|f| f.closing) {
                            this.form = None;
                            cx.notify();
                        }
                    });
                });
            }
            form.fade.value(now)
        } else {
            0.0
        };

        let join_progress = if let Some(form) = &self.join_form {
            if form.fade.is_animating(now) {
                animating = true;
            } else if form.closing {
                let page = cx.entity();
                window.defer(cx, move |_, cx| {
                    page.update(cx, |this, cx| {
                        if this.join_form.as_ref().is_some_and(|f| f.closing) {
                            this.join_form = None;
                            cx.notify();
                        }
                    });
                });
            }
            form.fade.value(now)
        } else {
            0.0
        };

        let add_progress = if let Some(form) = &self.add_form {
            if form.fade.is_animating(now) {
                animating = true;
            } else if form.closing {
                let page = cx.entity();
                window.defer(cx, move |_, cx| {
                    page.update(cx, |this, cx| {
                        if this.add_form.as_ref().is_some_and(|f| f.closing) {
                            this.add_form = None;
                            cx.notify();
                        }
                    });
                });
            }
            form.fade.value(now)
        } else {
            0.0
        };

        if self.tab_fade.is_animating(now) {
            animating = true;
        } else if self.tab_exiting {
            self.displayed_tab = self.tab;
            self.tab_exiting = false;
            start_enter(&mut self.tab_fade, now, reduced, motion::BASIC);
            animating = !reduced;
        }
        let tab_progress = self.tab_fade.value(now);

        if self.shared_fade.is_animating(now) {
            animating = true;
        } else if self.shared_exiting {
            self.displayed_shared_filter = self.shared_filter;
            self.shared_exiting = false;
            start_enter(&mut self.shared_fade, now, reduced, motion::BASIC);
            animating = !reduced;
        }
        let shared_progress = self.shared_fade.value(now);

        if self.detail_fade.is_animating(now) {
            animating = true;
        } else if self.detail_exiting {
            let page = cx.entity();
            window.defer(cx, move |_, cx| {
                page.update(cx, |this, cx| {
                    if this.detail_exiting {
                        this.open = None;
                        this.detail_exiting = false;
                        cx.notify();
                    }
                });
            });
        }
        let detail_progress = if self.open.is_some() {
            self.detail_fade.value(now)
        } else {
            1.0
        };

        if self.confirm_fade.is_animating(now) {
            animating = true;
        } else if self.confirm_closing && self.confirmation.is_some() {
            let page = cx.entity();
            window.defer(cx, move |_, cx| {
                page.update(cx, |this, cx| {
                    if this.confirm_closing {
                        this.confirmation = None;
                        this.confirm_closing = false;
                        cx.notify();
                    }
                });
            });
        }

        if self.menu.is_none()
            && let Some(snapshot) = self.last_menu.take()
            && !reduced
        {
            self.closing_menu = Some(snapshot);
            start_exit(&mut self.menu_fade, now, false, motion::BASIC);
            animating = true;
        }
        if self.menu.is_some() || self.closing_menu.is_some() {
            if self.menu_fade.is_animating(now) {
                animating = true;
            } else if self.menu.is_none() && self.closing_menu.is_some() {
                let page = cx.entity();
                window.defer(cx, move |_, cx| {
                    page.update(cx, |this, cx| {
                        if this.menu.is_none() && this.closing_menu.is_some() {
                            this.closing_menu = None;
                            cx.notify();
                        }
                    });
                });
            }
        }
        let menu_progress = self.menu_fade.value(now);

        if self.open.is_none()
            && self.join_form.is_none()
            && self.form.is_none()
            && let Some(pending_id) = state.join_team_id.clone()
        {
            let page = cx.entity();
            window.defer(cx, move |window, cx| {
                page.update(cx, |this, cx| {
                    if this.open.is_none() && this.join_form.is_none() && this.form.is_none() {
                        this.open_join_form(Some(&pending_id), window, cx);
                    }
                });
            });
        }

        if animating {
            window.request_animation_frame();
        }

        if let Some(team) = self.open.clone() {
            let intro = (!team.description.is_empty())
                .then(|| paragraph(team.description.clone(), &t))
                .into_iter()
                .collect();
            let content = self.detail_view(
                &team,
                &state,
                DetailMotion {
                    tab: tab_progress,
                    shared: shared_progress,
                    add: add_progress,
                    detail: detail_progress,
                },
                &t,
                cx,
            );
            let menu = self
                .menu
                .as_ref()
                .map(|menu| {
                    div()
                        .opacity(menu_progress.clamp(0.0, 1.0))
                        .child(menu.overlay(
                            "teams-member-menu",
                            "Member actions",
                            |this| &mut this.menu,
                            Self::activate_menu,
                            window,
                            cx,
                        ))
                        .into_any_element()
                })
                .or_else(|| {
                    self.closing_menu
                        .as_ref()
                        .map(|snapshot| self.closing_menu_overlay(snapshot, menu_progress, &t))
                });
            let dialog = self.confirmation.as_ref().map(|dialog| {
                let viewport = window.viewport_size();
                let progress = self.confirm_fade.value(now).clamp(0.0, 1.0);
                deferred(
                    gpui::anchored()
                        .position(gpui::point(px(0.), px(0.)))
                        .child(
                            div()
                                .relative()
                                .w(viewport.width)
                                .h(viewport.height)
                                .opacity(progress)
                                .child(dialog.clone()),
                        ),
                )
            });
            return div()
                .size_full()
                .child(frame(
                    "teams-detail",
                    team.name,
                    intro,
                    content,
                    None,
                    &self.layer,
                    window,
                    &t,
                ))
                .children(dialog)
                .children(menu)
                .into_any_element();
        }
        let content = match (&state.teams, &self.form, &self.join_form) {
            (_, Some(form), _) => self.form_view(form, form_progress, &state, &t, cx),
            (_, None, Some(form)) => self.join_form_view(form, join_progress, &state, &t, cx),
            (Load::Loading, _, _) => div().child(status("Loading…", false, &t)),
            (Load::Failed(_), _, _) => div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(12.))
                .child(status("Unable to load teams", true, &t))
                .child(
                    action("teams-retry", "Retry", Kind::Secondary, false, &t)
                        .on_click(cx.listener(|_, _, _, cx| dispatch(Action::Refresh, cx))),
                ),
            (Load::Ready(teams), None, None) => {
                let list = self.list_view(teams, &t, cx);
                let create = action(
                    "teams-create",
                    "Create team",
                    Kind::Primary,
                    !state.can_create,
                    &t,
                )
                .when(state.can_create, |b| {
                    b.cursor_pointer().on_click(
                        cx.listener(|this, _, window, cx| this.open_form(None, window, cx)),
                    )
                });
                let join = action("teams-join", "Join team", Kind::Secondary, false, &t)
                    .cursor_pointer()
                    .on_click(
                        cx.listener(|this, _, window, cx| this.open_join_form(None, window, cx)),
                    );
                div()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(div().flex().gap(px(8.)).child(create).child(join))
                    .when(!state.can_create, |d| {
                        d.child(status(
                            "Only workspace owners and admins can create teams",
                            false,
                            &t,
                        ))
                    })
                    .child(list)
            }
        };
        frame(
            "teams-page",
            "Teams",
            vec![paragraph(
                "Manage the teams you belong to in this workspace",
                &t,
            )],
            content,
            None,
            &self.layer,
            window,
            &t,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn team_needs_id_and_name_and_defaults_description() {
        let item = json!({"id": "t1", "name": "Core", "avatar": null, "created_at": "x"});
        assert_eq!(
            Team::from_value(&item),
            Some(Team {
                id: "t1".into(),
                name: "Core".into(),
                description: String::new(),
                avatar_id: None,
                avatar_url: None,
            })
        );
        assert_eq!(Team::from_value(&json!({"name": "x"})), None);
        assert_eq!(Team::from_value(&json!({"id": "x"})), None);
    }

    #[test]
    fn team_and_member_avatars_accept_http_urls_and_ignore_invalid() {
        let team = Team::from_value(&json!({
            "id": "t1",
            "name": "Core",
            "avatar": {"avatar_id": "fox", "url": "https://cdn.example/fox.png"}
        }))
        .unwrap();
        assert_eq!(team.avatar_id.as_deref(), Some("fox"));
        assert_eq!(
            team.avatar_url.as_deref(),
            Some("https://cdn.example/fox.png")
        );

        let member = Member::from_value(&json!({
            "principal_id": "u1",
            "display_name": "Ada",
            "picture_url": "https://cdn.example/ada.png"
        }))
        .unwrap();
        assert_eq!(
            member.avatar_url.as_deref(),
            Some("https://cdn.example/ada.png")
        );

        let bad_member = Member::from_value(&json!({
            "principal_id": "u2",
            "avatar_url": "ftp://cdn.example/u2.png"
        }))
        .unwrap();
        assert_eq!(bad_member.avatar_url, None);
    }

    #[test]
    fn member_name_falls_back_to_email_then_id() {
        let member = |v| Member::from_value(&v).map(|m| (m.name, m.owner));
        assert_eq!(
            member(json!({"principal_id": "u1", "email": "a@x", "role": "owner"})),
            Some(("a@x".into(), true))
        );
        assert_eq!(
            member(json!({"principal_id": "u1"})),
            Some(("u1".into(), false))
        );
        assert_eq!(member(json!({"email": "a@x"})), None);
    }

    #[test]
    fn parse_member_ids_trims_splits_and_deduplicates() {
        assert_eq!(
            parse_member_ids(" u1, u2; u1\n  u3\tu2 , "),
            vec!["u1", "u2", "u3"]
        );
        assert!(parse_member_ids(" , ; \n ").is_empty());
    }

    #[test]
    fn shared_item_parsers_match_team_only_and_reject_other_teams() {
        assert_eq!(
            SharedItem::from_site(
                &json!({"id": "s1", "title": "Docs", "slug": "docs", "team_id": "t1"}),
                "t1"
            ),
            Some(SharedItem {
                id: "s1".into(),
                kind: SharedKind::Sites,
                title: "Docs".into(),
                subtitle: Some("docs".into()),
            })
        );
        assert_eq!(
            SharedItem::from_site(&json!({"id": "s2", "title": "Personal", "slug": "p"}), "t1"),
            None
        );
        assert_eq!(
            SharedItem::from_task(
                &json!({"id": "k1", "title": "Fix", "team": {"id": "t1"}}),
                "t1"
            )
            .map(|i| i.kind),
            Some(SharedKind::Tasks)
        );
        assert_eq!(
            SharedItem::from_space(
                &json!({"id": "sp1", "name": "Ops", "sharing": {"teams": [{"id": "t1"}]}}),
                "t1"
            )
            .map(|i| i.title),
            Some("Ops".into())
        );
        assert_eq!(
            SharedItem::from_automation(
                &json!({"automation": {"id": "a1", "title": "Daily", "team_id": "t1"}}),
                "t1"
            )
            .map(|i| i.kind),
            Some(SharedKind::ScheduledTasks)
        );
        assert_eq!(
            SharedItem::from_plugin(
                &json!({"id": "p1", "name": "Linear", "team_ids": ["t1", "t2"]}),
                "t1"
            )
            .map(|i| i.title),
            Some("Linear".into())
        );
        assert_eq!(
            SharedItem::from_site(&json!({"id": "s3", "team_id": ""}), ""),
            None
        );
    }

    #[test]
    fn filter_shared_matches_every_kind_and_query_combination() {
        let items = vec![
            SharedItem {
                id: "1".into(),
                kind: SharedKind::Sites,
                title: "Team Portal".into(),
                subtitle: Some("docs.example".into()),
            },
            SharedItem {
                id: "2".into(),
                kind: SharedKind::Tasks,
                title: "Audit Auth".into(),
                subtitle: Some("codex-gpui".into()),
            },
            SharedItem {
                id: "3".into(),
                kind: SharedKind::Spaces,
                title: "Planning".into(),
                subtitle: Some("Q4 portal notes".into()),
            },
            SharedItem {
                id: "4".into(),
                kind: SharedKind::ScheduledTasks,
                title: "Nightly Digest".into(),
                subtitle: Some("weekdays".into()),
            },
            SharedItem {
                id: "5".into(),
                kind: SharedKind::Plugins,
                title: "GitHub Sync".into(),
                subtitle: None,
            },
        ];
        let queries = ["", "  portal ", "AUTH", "sync", "missing"];
        for kind in SharedKind::ALL {
            for query in queries {
                let needle = query.trim().to_lowercase();
                let expected: Vec<&str> = items
                    .iter()
                    .filter(|item| kind == SharedKind::All || item.kind == kind)
                    .filter(|item| {
                        needle.is_empty()
                            || item.title.to_lowercase().contains(&needle)
                            || item
                                .subtitle
                                .as_deref()
                                .is_some_and(|s| s.to_lowercase().contains(&needle))
                    })
                    .map(|item| item.id.as_str())
                    .collect();
                let actual: Vec<&str> = filter_shared(&items, kind, query)
                    .into_iter()
                    .map(|item| item.id.as_str())
                    .collect();
                assert_eq!(actual, expected);
            }
        }
    }

    #[test]
    fn initials_builds_two_character_fallback() {
        assert_eq!(initials("Ada Lovelace"), "AL");
        assert_eq!(initials("Core"), "CO");
        assert_eq!(initials("a"), "A");
        assert_eq!(initials("a@b.com"), "AB");
        assert_eq!(initials("   "), "?");
    }

    #[test]
    fn enter_and_exit_transitions_animate_and_respect_reduced_motion() {
        let mut fade = HoverFade::settled(0.0);
        start_enter(&mut fade, Duration::ZERO, false, motion::MODERATE);
        assert!(fade.is_animating(Duration::from_millis(50)));
        assert!(fade.value(Duration::from_millis(50)) > 0.0);
        assert_eq!(fade.value(motion::MODERATE), 1.0);

        start_exit(&mut fade, motion::MODERATE, false, motion::MODERATE);
        assert!(fade.is_animating(Duration::from_millis(250)));
        assert!(fade.value(Duration::from_millis(250)) < 1.0);
        assert_eq!(fade.value(Duration::from_millis(400)), 0.0);

        start_enter(&mut fade, Duration::ZERO, true, motion::MODERATE);
        assert!(!fade.is_animating(Duration::ZERO));
        assert_eq!(fade.value(Duration::ZERO), 1.0);

        start_exit(&mut fade, Duration::ZERO, true, motion::MODERATE);
        assert!(!fade.is_animating(Duration::ZERO));
        assert_eq!(fade.value(Duration::ZERO), 0.0);
    }

    #[test]
    fn day_labels_follow_the_original() {
        let day = |s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let today = day("2026-11-25");
        assert_eq!(day_label(today, today), "Today");
        assert_eq!(day_label(day("2026-11-24"), today), "Yesterday, Nov 24");
        assert_eq!(day_label(day("2026-11-02"), today), "Monday, Nov 2");
        assert_eq!(
            day_label(day("2025-12-31"), today),
            "Wednesday, Dec 31, 2025"
        );
    }
}
