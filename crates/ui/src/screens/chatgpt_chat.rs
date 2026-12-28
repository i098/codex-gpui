use crate::composer::{Composer, Submission};
use crate::motion::{BASIC, EASE_IN_OUT, HoverFade};
use crate::{Shell, focus, text};
use gpui::{
    AnyView, App, AppContext as _, Context, Entity, EventEmitter, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    div, prelude::FluentBuilder as _, px,
};
use serde_json::Value;
use std::collections::HashSet;
use std::time::Duration;
use theme::ActiveTheme as _;

#[derive(Clone, Debug, PartialEq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub id: String,
    pub role: Role,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectOption {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub gizmo_id: Option<String>,
    pub current_node: Option<String>,
    pub messages: Vec<Message>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Load {
    #[default]
    Loading,
    Ready(Conversation),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub text: String,
    pub error: bool,
}

pub struct Refresh;
pub struct Branch;
pub struct Share;
pub struct LoadProjects;
pub struct AssignProject(pub Option<String>);
pub struct SendPrompt(pub Submission);

impl EventEmitter<Refresh> for Page {}
impl EventEmitter<Branch> for Page {}
impl EventEmitter<Share> for Page {}
impl EventEmitter<LoadProjects> for Page {}
impl EventEmitter<AssignProject> for Page {}
impl EventEmitter<SendPrompt> for Page {}

const CONTENT_WIDTH: f32 = 728.;
const MENU_DURATION: Duration = Duration::from_millis(160);

pub fn parse_conversation(id: &str, body: &Value) -> Result<Conversation, String> {
    if !body.is_object() {
        return Err("conversation response is not an object".to_owned());
    }
    let title = body["title"]
        .as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or("New chat")
        .to_owned();
    let gizmo_id = body["gizmo_id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let current_node = body["current_node"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let mut messages = Vec::new();
    if let (Some(mapping), Some(leaf)) = (body["mapping"].as_object(), current_node.as_deref()) {
        let mut cursor = Some(leaf);
        let mut seen = HashSet::new();
        while let Some(node_id) = cursor {
            if !seen.insert(node_id.to_owned()) {
                break;
            }
            let Some(node) = mapping.get(node_id) else {
                break;
            };
            let msg = &node["message"];
            if msg.is_object() && msg["metadata"]["is_visually_hidden_from_conversation"] != true {
                let role = match msg["author"]["role"].as_str() {
                    Some("user") => Some(Role::User),
                    Some("assistant") => {
                        let recipient = msg["recipient"].as_str();
                        if recipient.is_none() || recipient == Some("all") {
                            Some(Role::Assistant)
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                if let Some(role) = role {
                    let content = extract_text(&msg["content"]);
                    if !content.is_empty() {
                        let msg_id = msg["id"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .unwrap_or(node_id)
                            .to_owned();
                        messages.push(Message {
                            id: msg_id,
                            role,
                            text: content,
                        });
                    }
                }
            }
            cursor = node["parent"].as_str().filter(|s| !s.is_empty());
        }
        messages.reverse();
    }
    Ok(Conversation {
        id: id.to_owned(),
        title,
        gizmo_id,
        current_node,
        messages,
    })
}

fn extract_text(content: &Value) -> String {
    if let Some(parts) = content["parts"].as_array() {
        return parts
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_owned();
    }
    content["text"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_owned()
}

pub fn parse_branch_id(body: &Value) -> Result<String, String> {
    body["conversation_id"]
        .as_str()
        .or_else(|| body["id"].as_str())
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "branch response did not include a conversation id".to_owned())
}

pub fn parse_share_url(body: &Value) -> Result<String, String> {
    if let Some(url) = body["share_url"].as_str().filter(|u| !u.is_empty()) {
        return Ok(url.to_owned());
    }
    if let Some(id) = body["share_id"]
        .as_str()
        .or_else(|| body["id"].as_str())
        .filter(|id| !id.is_empty())
    {
        return Ok(format!("https://chatgpt.com/share/{id}"));
    }
    Err("share response did not include a share URL".to_owned())
}

pub fn parse_projects(body: &Value) -> Vec<ProjectOption> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let list = body["items"]
        .as_array()
        .or_else(|| body["gizmos"].as_array())
        .or_else(|| body.as_array());
    for entry in list.into_iter().flatten() {
        let gizmo = if entry["gizmo"].is_object() {
            &entry["gizmo"]
        } else if entry["resource"]["gizmo"].is_object() {
            &entry["resource"]["gizmo"]
        } else {
            entry
        };
        let Some(id) = gizmo["id"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        if !seen.insert(id.to_owned()) {
            continue;
        }
        let name = gizmo["display"]["name"]
            .as_str()
            .or_else(|| gizmo["name"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Untitled project")
            .to_owned();
        out.push(ProjectOption {
            id: id.to_owned(),
            name,
        });
    }
    out
}

pub struct Page {
    pub conversation_id: String,
    pub load: Load,
    pub generation: u64,
    pub projects: Vec<ProjectOption>,
    pub projects_loaded: bool,
    pub project_menu_open: bool,
    project_menu_fade: HoverFade,
    pub notice: Option<Notice>,
    notice_fade: HoverFade,
    epoch: std::time::Instant,
    pub busy: bool,
    pub composer: Entity<Composer>,
    streaming_message_id: Option<String>,
}

impl Page {
    pub fn new(conversation_id: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let page_entity = cx.entity().downgrade();
        let composer = cx.new(|cx| {
            let mut composer = Composer::thread(window, cx);
            composer.set_placeholder("Ask ChatGPT", cx);
            composer.on_submit(move |submission, _, cx| {
                let submission = submission.clone();
                page_entity
                    .update(cx, |_, cx| cx.emit(SendPrompt(submission)))
                    .ok();
            });
            composer
        });
        Self {
            conversation_id,
            load: Load::Loading,
            generation: 0,
            projects: Vec::new(),
            projects_loaded: false,
            project_menu_open: false,
            project_menu_fade: HoverFade::settled(0.0),
            notice: None,
            notice_fade: HoverFade::settled(0.0),
            epoch: cx.background_executor().now(),
            busy: false,
            composer,
            streaming_message_id: None,
        }
    }

    fn elapsed(&self, cx: &App) -> Duration {
        cx.background_executor()
            .now()
            .saturating_duration_since(self.epoch)
    }

    pub fn current_node(&self) -> Option<String> {
        match &self.load {
            Load::Ready(conv) => conv
                .current_node
                .clone()
                .or_else(|| conv.messages.last().map(|m| m.id.clone())),
            _ => None,
        }
    }

    pub fn conversation(&self) -> Option<&Conversation> {
        match &self.load {
            Load::Ready(conv) => Some(conv),
            _ => None,
        }
    }

    pub fn show_notice(&mut self, text: impl Into<String>, error: bool, cx: &mut Context<Self>) {
        let now = self.elapsed(cx);
        self.notice = Some(Notice {
            text: text.into(),
            error,
        });
        self.notice_fade.transition(1.0, now, BASIC, EASE_IN_OUT);
        cx.notify();
    }

    pub fn clear_notice(&mut self, cx: &mut Context<Self>) {
        let now = self.elapsed(cx);
        self.notice_fade.transition(0.0, now, BASIC, EASE_IN_OUT);
        cx.notify();
    }

    pub fn toggle_project_menu(&mut self, cx: &mut Context<Self>) {
        let now = self.elapsed(cx);
        self.project_menu_open = !self.project_menu_open;
        let target = if self.project_menu_open { 1.0 } else { 0.0 };
        self.project_menu_fade
            .transition(target, now, MENU_DURATION, EASE_IN_OUT);
        if self.project_menu_open && !self.projects_loaded {
            cx.emit(LoadProjects);
        }
        cx.notify();
    }

    pub fn close_project_menu(&mut self, cx: &mut Context<Self>) {
        if !self.project_menu_open {
            return;
        }
        let now = self.elapsed(cx);
        self.project_menu_open = false;
        self.project_menu_fade
            .transition(0.0, now, MENU_DURATION, EASE_IN_OUT);
        cx.notify();
    }

    pub fn set_projects(&mut self, projects: Vec<ProjectOption>, cx: &mut Context<Self>) {
        self.projects = projects;
        self.projects_loaded = true;
        cx.notify();
    }

    pub fn set_project_id(&mut self, gizmo_id: Option<String>, cx: &mut Context<Self>) {
        if let Load::Ready(conv) = &mut self.load {
            conv.gizmo_id = gizmo_id;
        }
        cx.notify();
    }

    pub fn begin_user_message(&mut self, prompt: &str, reply_id: String, cx: &mut Context<Self>) {
        if let Load::Ready(conv) = &mut self.load {
            let user_id = format!("{reply_id}:user");
            conv.messages.push(Message {
                id: user_id,
                role: Role::User,
                text: prompt.to_owned(),
            });
            conv.messages.push(Message {
                id: reply_id.clone(),
                role: Role::Assistant,
                text: String::new(),
            });
            self.streaming_message_id = Some(reply_id);
            cx.notify();
        }
    }

    pub fn update_streaming_reply(&mut self, reply: &str, cx: &mut Context<Self>) {
        let Some(target) = self.streaming_message_id.as_deref() else {
            return;
        };
        if let Load::Ready(conv) = &mut self.load
            && let Some(msg) = conv.messages.iter_mut().find(|m| m.id == target)
        {
            msg.text = reply.to_owned();
            cx.notify();
        }
    }

    pub fn finish_streaming_reply(
        &mut self,
        message_id: Option<String>,
        reply: &str,
        cx: &mut Context<Self>,
    ) {
        let target = self.streaming_message_id.take();
        if let Load::Ready(conv) = &mut self.load {
            if let Some(target) = target
                && let Some(msg) = conv.messages.iter_mut().find(|m| m.id == target)
            {
                if let Some(new_id) = message_id.clone() {
                    msg.id = new_id;
                }
                msg.text = reply.to_owned();
            }
            if let Some(new_id) = message_id {
                conv.current_node = Some(new_id);
            }
        }
        cx.notify();
    }

    fn current_project_label(&self) -> SharedString {
        if let Load::Ready(conv) = &self.load
            && let Some(gizmo_id) = conv.gizmo_id.as_deref()
        {
            if let Some(proj) = self.projects.iter().find(|p| p.id == gizmo_id) {
                return proj.name.clone().into();
            }
            return "Project".into();
        }
        "Project".into()
    }

    fn action_button(
        &self,
        id: &'static str,
        label: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_press: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui::AnyElement {
        let t = cx.theme().clone();
        let handle = focus::handle(id, 0, window, cx);
        let on_press_key = std::rc::Rc::new(on_press);
        let on_press_click = on_press_key.clone();
        let btn = div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .role(gpui::Role::Button)
            .aria_label(label.clone())
            .tab_index(0)
            .h(px(28.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .border_1()
            .border_color(t.border)
            .bg(t.surface)
            .hover(|s| s.bg(t.ghost_hover))
            .cursor_pointer()
            .child(text(label, 13., 18., 500., t.text));
        focus::ring(btn, &handle, px(8.), px(2.), cx)
            .on_click(cx.listener(move |this, _, _, cx| on_press_click(this, cx)))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    on_press_key(this, cx);
                    cx.stop_propagation();
                }
            }))
            .into_any_element()
    }

    fn header(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = cx.theme().clone();
        let title: SharedString = match &self.load {
            Load::Ready(conv) => conv.title.clone().into(),
            Load::Loading => "Loading conversation...".into(),
            Load::Failed(_) => "Conversation".into(),
        };
        let project_label: SharedString = format!("{} ▾", self.current_project_label()).into();
        let branch_btn =
            self.action_button("chatgpt-branch", "Branch".into(), window, cx, |this, cx| {
                if !this.busy {
                    cx.emit(Branch);
                }
            });
        let share_btn =
            self.action_button("chatgpt-share", "Share".into(), window, cx, |this, cx| {
                if !this.busy {
                    cx.emit(Share);
                }
            });
        let project_btn =
            self.action_button("chatgpt-project", project_label, window, cx, |this, cx| {
                this.toggle_project_menu(cx);
            });
        div()
            .id("chatgpt-chat-header")
            .w_full()
            .h(px(46.))
            .px(px(20.))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .border_b_1()
            .border_color(t.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(text(title, 15., 20., 600., t.text)),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(branch_btn)
                    .child(share_btn)
                    .child(project_btn),
            )
            .into_any_element()
    }

    fn project_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let now = self.elapsed(cx);
        let progress = self.project_menu_fade.value(now);
        let animating = self.project_menu_fade.is_animating(now);
        if animating {
            window.request_animation_frame();
        }
        if !self.project_menu_open && !animating && progress <= 0.001 {
            return None;
        }
        let t = cx.theme().clone();
        let current_gizmo = self.conversation().and_then(|c| c.gizmo_id.as_deref());
        let mut items: Vec<gpui::AnyElement> = Vec::new();
        if !self.projects_loaded {
            items.push(
                div()
                    .px(px(12.))
                    .py(px(8.))
                    .child(text(
                        "Loading projects...",
                        13.,
                        18.,
                        430.,
                        t.text_secondary,
                    ))
                    .into_any_element(),
            );
        } else if self.projects.is_empty() {
            items.push(
                div()
                    .px(px(12.))
                    .py(px(8.))
                    .child(text("No projects", 13., 18., 430., t.text_secondary))
                    .into_any_element(),
            );
        } else {
            for project in self.projects.clone() {
                let selected = current_gizmo == Some(project.id.as_str());
                let row_id = SharedString::from(format!("chatgpt-project-{}", project.id));
                let row_selector = row_id.clone();
                let assign_id = project.id.clone();
                let label: SharedString = if selected {
                    format!("✓ {}", project.name).into()
                } else {
                    project.name.clone().into()
                };
                items.push(
                    div()
                        .id(row_id)
                        .debug_selector(move || row_selector.to_string())
                        .role(gpui::Role::MenuItem)
                        .px(px(12.))
                        .py(px(6.))
                        .rounded(px(6.))
                        .hover(|s| s.bg(t.ghost_hover))
                        .cursor_pointer()
                        .child(text(label, 13., 18., 430., t.text))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.close_project_menu(cx);
                            cx.emit(AssignProject(Some(assign_id.clone())));
                        }))
                        .into_any_element(),
                );
            }
        }
        if current_gizmo.is_some() {
            items.push(
                div()
                    .id("chatgpt-project-remove")
                    .role(gpui::Role::MenuItem)
                    .px(px(12.))
                    .py(px(6.))
                    .mt(px(4.))
                    .border_t_1()
                    .border_color(t.border)
                    .rounded(px(6.))
                    .hover(|s| s.bg(t.ghost_hover))
                    .cursor_pointer()
                    .child(text(
                        "Remove from project",
                        13.,
                        18.,
                        430.,
                        t.text_secondary,
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close_project_menu(cx);
                        cx.emit(AssignProject(None));
                    }))
                    .into_any_element(),
            );
        }
        let y_offset = (1.0 - progress) * -6.0;
        Some(
            div()
                .id("chatgpt-project-menu")
                .debug_selector(|| "chatgpt-project-menu".into())
                .absolute()
                .top(px(48. + y_offset))
                .right(px(20.))
                .w(px(220.))
                .p(px(4.))
                .rounded(px(10.))
                .border_1()
                .border_color(t.border)
                .bg(t.surface)
                .opacity(progress)
                .shadow_md()
                .flex()
                .flex_col()
                .children(items)
                .into_any_element(),
        )
    }

    fn notice_banner(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let now = self.elapsed(cx);
        let progress = self.notice_fade.value(now);
        let animating = self.notice_fade.is_animating(now);
        if animating {
            window.request_animation_frame();
        }
        let notice = self.notice.as_ref()?;
        if !animating && progress <= 0.001 {
            self.notice = None;
            return None;
        }
        let t = cx.theme().clone();
        let color = if notice.error { t.text_error } else { t.text };
        let bg = if notice.error {
            t.text_error.opacity(0.08)
        } else {
            t.ghost_hover
        };
        let label: SharedString = notice.text.clone().into();
        Some(
            div()
                .id("chatgpt-notice")
                .debug_selector(|| "chatgpt-notice".into())
                .role(gpui::Role::Status)
                .mx(px(20.))
                .mt(px(8.))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(8.))
                .border_1()
                .border_color(if notice.error {
                    t.text_error.opacity(0.25)
                } else {
                    t.border
                })
                .bg(bg)
                .opacity(progress)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .child(text(label, 13., 18., 430., color)),
                )
                .child(
                    div()
                        .id("chatgpt-notice-dismiss")
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(t.ghost_hover))
                        .child(text("Dismiss", 12., 16., 500., t.text_secondary))
                        .on_click(cx.listener(|this, _, _, cx| this.clear_notice(cx))),
                )
                .into_any_element(),
        )
    }

    fn message_row(&self, msg: &Message, cx: &App) -> gpui::AnyElement {
        let t = cx.theme();
        let content: SharedString = if msg.text.is_empty() {
            "…".into()
        } else {
            msg.text.clone().into()
        };
        match msg.role {
            Role::User => div()
                .w_full()
                .flex()
                .justify_end()
                .child(
                    div()
                        .max_w(px(540.))
                        .px(px(16.))
                        .py(px(10.))
                        .rounded(px(18.))
                        .bg(t.ghost_hover)
                        .child(text(content, 14., 21., 430., t.text)),
                )
                .into_any_element(),
            Role::Assistant => div()
                .w_full()
                .flex()
                .justify_start()
                .child(
                    div()
                        .w_full()
                        .py(px(4.))
                        .child(text(content, 14., 22., 430., t.text)),
                )
                .into_any_element(),
        }
    }

    fn retry(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = cx.theme().clone();
        let handle = focus::handle("chatgpt-retry", 0, window, cx);
        let btn = div()
            .id("chatgpt-retry")
            .debug_selector(|| "chatgpt-retry".into())
            .role(gpui::Role::Button)
            .tab_index(0)
            .h(px(28.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(t.border)
            .hover(|s| s.bg(t.ghost_hover))
            .cursor_pointer()
            .child(text("Try again", 13., 18., 500., t.text));
        focus::ring(btn, &handle, px(14.), px(2.), cx)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Refresh)))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    cx.emit(Refresh);
                    cx.stop_propagation();
                }
            }))
            .into_any_element()
    }
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let header = self.header(window, cx);
        let notice = self.notice_banner(window, cx);
        let menu = self.project_menu(window, cx);
        let body: gpui::AnyElement = match &self.load {
            Load::Loading => div()
                .py(px(48.))
                .flex()
                .justify_center()
                .child(text(
                    "Loading conversation...",
                    14.,
                    20.,
                    430.,
                    t.text_secondary,
                ))
                .into_any_element(),
            Load::Failed(error) => div()
                .py(px(48.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.))
                .child(text("Couldn't load conversation", 15., 20., 500., t.text))
                .child(text(error.clone(), 13., 18., 430., t.text_secondary))
                .child(self.retry(window, cx))
                .into_any_element(),
            Load::Ready(conv) => {
                let messages: Vec<_> = conv
                    .messages
                    .iter()
                    .map(|m| self.message_row(m, cx))
                    .collect();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .py(px(24.))
                    .when(messages.is_empty(), |col| {
                        col.child(text("No messages yet", 14., 20., 430., t.text_secondary))
                    })
                    .children(messages)
                    .into_any_element()
            }
        };
        div()
            .id("chatgpt-chat-page")
            .debug_selector(|| "chatgpt-chat-page".into())
            .relative()
            .size_full()
            .bg(t.surface)
            .flex()
            .flex_col()
            .child(header)
            .when_some(notice, |root, notice| root.child(notice))
            .child(
                div()
                    .id("chatgpt-chat-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .justify_center()
                    .px(px(20.))
                    .child(div().w_full().max_w(px(CONTENT_WIDTH)).child(body)),
            )
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .px(px(20.))
                    .pb(px(16.))
                    .pt(px(8.))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(CONTENT_WIDTH))
                            .child(self.composer.clone()),
                    ),
            )
            .when_some(menu, |root, menu| root.child(menu))
    }
}

pub fn shell(page: Entity<Page>, sidebar: AnyView, cx: &mut App) -> Entity<Shell> {
    cx.new(|_| {
        let mut shell = Shell::new(sidebar, page.into());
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
    fn parse_conversation_walks_parent_chain_in_order_and_skips_hidden() {
        let body = json!({
            "title": "  Weekend trip  ",
            "gizmo_id": "g-p-123",
            "current_node": "n3",
            "mapping": {
                "n1": {
                    "id": "n1",
                    "parent": null,
                    "message": {
                        "id": "m1",
                        "author": {"role": "user"},
                        "content": {"content_type": "text", "parts": ["Plan Lisbon"]}
                    }
                },
                "n-hidden": {
                    "id": "n-hidden",
                    "parent": "n1",
                    "message": {
                        "id": "m-hidden",
                        "author": {"role": "assistant"},
                        "metadata": {"is_visually_hidden_from_conversation": true},
                        "content": {"content_type": "text", "parts": ["secret"]}
                    }
                },
                "n2": {
                    "id": "n2",
                    "parent": "n-hidden",
                    "message": {
                        "id": "m2",
                        "author": {"role": "system"},
                        "content": {"content_type": "text", "parts": ["sys"]}
                    }
                },
                "n3": {
                    "id": "n3",
                    "parent": "n2",
                    "message": {
                        "id": "m3",
                        "author": {"role": "assistant"},
                        "recipient": "all",
                        "content": {"content_type": "text", "parts": ["Day 1: Alfama"]}
                    }
                }
            }
        });
        let conv = parse_conversation("c-1", &body).unwrap();
        assert_eq!(conv.title, "Weekend trip");
        assert_eq!(conv.gizmo_id.as_deref(), Some("g-p-123"));
        assert_eq!(conv.current_node.as_deref(), Some("n3"));
        assert_eq!(conv.messages.len(), 2);
        assert_eq!(conv.messages[0].role, Role::User);
        assert_eq!(conv.messages[0].text, "Plan Lisbon");
        assert_eq!(conv.messages[1].role, Role::Assistant);
        assert_eq!(conv.messages[1].text, "Day 1: Alfama");
    }

    #[test]
    fn parse_conversation_stops_on_parent_cycle() {
        let body = json!({
            "title": "Cycle",
            "current_node": "a",
            "mapping": {
                "a": {
                    "id": "a",
                    "parent": "b",
                    "message": {
                        "id": "ma",
                        "author": {"role": "assistant"},
                        "content": {"content_type": "text", "parts": ["reply"]}
                    }
                },
                "b": {
                    "id": "b",
                    "parent": "a",
                    "message": {
                        "id": "mb",
                        "author": {"role": "user"},
                        "content": {"content_type": "text", "parts": ["ask"]}
                    }
                }
            }
        });
        let conv = parse_conversation("c-cyc", &body).unwrap();
        assert_eq!(conv.messages.len(), 2);
        assert_eq!(conv.messages[0].text, "ask");
        assert_eq!(conv.messages[1].text, "reply");
    }

    #[test]
    fn parse_branch_share_and_projects_responses() {
        assert_eq!(
            parse_branch_id(&json!({"conversation_id": "new-1"})).unwrap(),
            "new-1"
        );
        assert_eq!(parse_branch_id(&json!({"id": "new-2"})).unwrap(), "new-2");
        assert!(parse_branch_id(&json!({})).is_err());

        assert_eq!(
            parse_share_url(&json!({"share_url": "https://chatgpt.com/share/abc"})).unwrap(),
            "https://chatgpt.com/share/abc"
        );
        assert_eq!(
            parse_share_url(&json!({"share_id": "xyz"})).unwrap(),
            "https://chatgpt.com/share/xyz"
        );
        assert!(parse_share_url(&json!({})).is_err());

        let projects = parse_projects(&json!({
            "items": [
                {"gizmo": {"id": "g-p-1", "display": {"name": "Travel"}}},
                {"gizmo": {"id": "g-p-1", "display": {"name": "Duplicate"}}},
                {"resource": {"gizmo": {"id": "g-p-2", "display": {"name": ""}}}}
            ]
        }));
        assert_eq!(
            projects,
            vec![
                ProjectOption {
                    id: "g-p-1".into(),
                    name: "Travel".into()
                },
                ProjectOption {
                    id: "g-p-2".into(),
                    name: "Untitled project".into()
                },
            ]
        );
    }
}
