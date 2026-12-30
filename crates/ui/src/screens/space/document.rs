use super::button;
use crate::{composer::Composer, motion, text};
use gpui::{
    Animation, AnimationExt as _, App, AppContext as _, ClipboardItem, Context, Div, Entity,
    EventEmitter, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use theme::{ActiveTheme as _, Theme};

#[path = "visualizations.rs"]
pub mod visualizations;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenPage {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareRequest {
    pub page_id: String,
    pub email: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockEntry {
    pub id: String,
    pub markdown: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Title(String),
    Block {
        id: String,
        markdown: String,
    },
    InsertBlock {
        after: Option<String>,
        markdown: String,
    },
    RemoveBlock {
        id: String,
    },
    MoveBlock {
        id: String,
        up: bool,
    },
    InsertTemplate {
        blocks: Vec<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Bold,
    Italic,
    Heading,
    Bullet,
    Checklist,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Text,
    Heading,
    Bullet,
    Checklist,
    Callout,
    Code,
    Divider,
}

impl BlockKind {
    const ALL: [BlockKind; 7] = [
        BlockKind::Text,
        BlockKind::Heading,
        BlockKind::Bullet,
        BlockKind::Checklist,
        BlockKind::Callout,
        BlockKind::Code,
        BlockKind::Divider,
    ];

    fn label(self) -> &'static str {
        match self {
            BlockKind::Text => "Text",
            BlockKind::Heading => "Heading",
            BlockKind::Bullet => "Bullet list",
            BlockKind::Checklist => "Checklist",
            BlockKind::Callout => "Callout",
            BlockKind::Code => "Code block",
            BlockKind::Divider => "Divider",
        }
    }

    fn markdown(self) -> &'static str {
        match self {
            BlockKind::Text => "",
            BlockKind::Heading => "## Heading",
            BlockKind::Bullet => "- Item",
            BlockKind::Checklist => "- [ ] Task",
            BlockKind::Callout => "> [!CALLOUT] 💡\n> Note",
            BlockKind::Code => "```\n\n```",
            BlockKind::Divider => "---",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    MeetingNotes,
    ProjectBrief,
    WeeklyPlan,
    DecisionLog,
}

impl Template {
    const ALL: [Template; 4] = [
        Template::MeetingNotes,
        Template::ProjectBrief,
        Template::WeeklyPlan,
        Template::DecisionLog,
    ];

    fn label(self) -> &'static str {
        match self {
            Template::MeetingNotes => "Meeting notes",
            Template::ProjectBrief => "Project brief",
            Template::WeeklyPlan => "Weekly plan",
            Template::DecisionLog => "Decision log",
        }
    }

    pub fn blocks(self) -> Vec<String> {
        let items: &[&str] = match self {
            Template::MeetingNotes => &[
                "## Meeting notes",
                "- Attendees:\n- Date:",
                "### Agenda\n- Topic 1\n- Topic 2",
                "### Action items\n- [ ] Follow up",
            ],
            Template::ProjectBrief => &[
                "## Project brief",
                "> [!CALLOUT] 🎯\n> Goal and scope summary.",
                "### Milestones\n- [ ] Design\n- [ ] Build\n- [ ] Verify",
                "### Risks\n- Open questions",
            ],
            Template::WeeklyPlan => &[
                "## Weekly plan",
                "### Priorities\n- [ ] Priority 1\n- [ ] Priority 2",
                "### Notes\nKey updates for the week.",
            ],
            Template::DecisionLog => &[
                "## Decision log",
                "### Context\nWhat prompted this decision.",
                "### Decision\nChosen path and trade-offs.",
                "### Consequences\n- Expected impact",
            ],
        };
        items.iter().map(|s| (*s).to_owned()).collect()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Overlay {
    #[default]
    Closed,
    Open(u64),
    Closing(u64),
}

impl Overlay {
    fn is_open(self) -> bool {
        matches!(self, Overlay::Open(_))
    }

    fn is_visible(self) -> bool {
        !matches!(self, Overlay::Closed)
    }

    fn generation(self) -> u64 {
        match self {
            Overlay::Closed => 0,
            Overlay::Open(g) | Overlay::Closing(g) => g,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Collaborator {
    pub email: String,
    pub role: String,
}

#[derive(Clone, Debug, Default)]
pub enum Content {
    #[default]
    Loading,
    Ready {
        title: String,
        blocks: Vec<BlockEntry>,
        edit: Option<async_channel::Sender<Edit>>,
    },
    Failed,
}

#[derive(Clone, Debug, Default)]
pub struct EditorUi {
    pub active_block: Option<String>,
    pub insert_menu: Overlay,
    pub template_menu: Overlay,
    pub share_menu: Overlay,
    pub collaborators: Vec<Collaborator>,
    pub share_status: Option<String>,
    pub share_error: bool,
    pub copied: bool,
}

impl EditorUi {
    fn overlay(&mut self, kind: OverlayKind) -> &mut Overlay {
        match kind {
            OverlayKind::Insert => &mut self.insert_menu,
            OverlayKind::Template => &mut self.template_menu,
            OverlayKind::Share => &mut self.share_menu,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Document {
    pub id: String,
    pub title: String,
    pub content: Content,
    pub ui: EditorUi,
    pub visualizations: visualizations::State,
}

impl Document {
    pub fn title(&self) -> SharedString {
        self.title_or("Untitled")
    }

    pub fn tab_title(&self) -> SharedString {
        self.title_or("Page")
    }

    pub fn reopen(&self) -> OpenPage {
        OpenPage {
            id: self.id.clone(),
            title: self.current_title().to_owned(),
        }
    }

    fn current_title(&self) -> &str {
        match &self.content {
            Content::Ready { title, .. } => title,
            _ => &self.title,
        }
    }

    fn title_or(&self, empty: &'static str) -> SharedString {
        let title = self.current_title();
        if title.trim().is_empty() {
            empty.into()
        } else {
            title.to_owned().into()
        }
    }
}

pub fn apply_format(markdown: &str, format: Format) -> String {
    match format {
        Format::Bold => {
            if markdown.is_empty() {
                "**bold**".to_owned()
            } else if markdown.starts_with("**") && markdown.ends_with("**") && markdown.len() >= 4
            {
                markdown[2..markdown.len() - 2].to_owned()
            } else {
                format!("**{markdown}**")
            }
        }
        Format::Italic => {
            if markdown.is_empty() {
                "*italic*".to_owned()
            } else if markdown.starts_with('*')
                && markdown.ends_with('*')
                && !markdown.starts_with("**")
                && markdown.len() >= 2
            {
                markdown[1..markdown.len() - 1].to_owned()
            } else {
                format!("*{markdown}*")
            }
        }
        Format::Heading => toggle_prefix(markdown, "# "),
        Format::Bullet => toggle_prefix(markdown, "- "),
        Format::Checklist => toggle_prefix(markdown, "- [ ] "),
    }
}

fn toggle_prefix(markdown: &str, prefix: &str) -> String {
    if let Some(rest) = markdown.strip_prefix(prefix) {
        rest.to_owned()
    } else {
        format!("{prefix}{markdown}")
    }
}

fn animated_panel(
    id: impl Into<SharedString>,
    state: Overlay,
    content: gpui::Stateful<Div>,
    cx: &App,
) -> impl IntoElement {
    let id = id.into();
    let generation = state.generation();
    let closing = matches!(state, Overlay::Closing(_));
    let reduced = motion::reduced(cx);
    if reduced {
        return content.into_any_element();
    }
    let easing = if closing {
        motion::EASE_EXIT_SNAPPY
    } else {
        motion::EASE_ENTER_SNAPPY
    };
    content
        .with_animation(
            SharedString::from(format!("{id}-{closing}-{generation}")),
            Animation::new(motion::BASIC).with_easing(easing),
            move |el, delta| {
                let progress = if closing { 1.0 - delta } else { delta };
                el.opacity(progress.clamp(0.0, 1.0))
                    .mt(px((1.0 - progress) * -6.0))
            },
        )
        .into_any_element()
}

pub struct PageView {
    pub document: Document,
    title_field: Entity<Composer>,
    body_field: Entity<Composer>,
    invite_field: Entity<Composer>,
    focus_title: bool,
    focus: FocusHandle,
}

impl EventEmitter<ShareRequest> for PageView {}
impl Focusable for PageView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for PageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        if self.focus_title && matches!(self.document.content, Content::Ready { edit: Some(_), .. })
        {
            self.focus_title = false;
            self.title_field.focus_handle(cx).focus(window, cx);
        }
        div()
            .id("page-view")
            .debug_selector(|| "page-view".into())
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .pt(px(10.))
            .px(px(16.))
            .bg(t.surface)
            .child(self.document_header(&self.document, window, cx))
            .child(
                div()
                    .id("page-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pb(px(30.))
                    .child(self.document_body(&self.document, window, cx)),
            )
    }
}

impl PageView {
    pub fn new(id: String, title: String, focus_title: bool, cx: &mut Context<Self>) -> Self {
        let title_field =
            cx.new(|cx| Composer::embedded_field("Untitled", "", px(24.), px(28.8), cx));
        cx.observe(&title_field, |page, _, cx| page.title_edited(cx))
            .detach();
        let body_field =
            cx.new(|cx| Composer::embedded_field("Type / for blocks", "", px(14.), px(22.), cx));
        cx.observe(&body_field, |page, _, cx| page.block_edited(cx))
            .detach();
        let invite_field =
            cx.new(|cx| Composer::embedded_field("Invite by email", "", px(13.), px(18.), cx));
        cx.observe(&invite_field, |_, _, cx| cx.notify()).detach();
        Self {
            document: Document {
                id,
                title,
                content: Content::Loading,
                ui: EditorUi::default(),
                visualizations: visualizations::State::default(),
            },
            title_field,
            body_field,
            invite_field,
            focus_title,
            focus: cx.focus_handle(),
        }
    }

    pub fn set_content(&mut self, content: Content, cx: &mut Context<Self>) {
        let document = &mut self.document;
        let shown = match &document.content {
            Content::Ready { title, .. } => title.as_str(),
            _ => "",
        };
        let follow = self.title_field.read(cx).field_text() == shown;
        document.title = document.current_title().to_owned();
        let active_id = document.ui.active_block.clone();
        let active_old = active_id
            .as_deref()
            .and_then(|aid| match &document.content {
                Content::Ready { blocks, .. } => blocks
                    .iter()
                    .find(|b| b.id == aid)
                    .map(|b| b.markdown.as_str()),
                _ => None,
            });
        let follow_body =
            active_old.is_some_and(|old| self.body_field.read(cx).field_text() == old);
        document.content = content;
        if let (true, Content::Ready { title, .. }) = (follow, &document.content) {
            let title = title.clone();
            self.title_field
                .update(cx, |field, cx| field.set_text(&title, cx));
        }
        if let (Some(aid), Content::Ready { blocks, .. }) = (&active_id, &document.content) {
            match blocks.iter().find(|b| &b.id == aid) {
                Some(block) if follow_body => {
                    let markdown = block.markdown.clone();
                    self.body_field
                        .update(cx, |field, cx| field.set_text(&markdown, cx));
                }
                None => {
                    document.ui.active_block = None;
                }
                _ => {}
            }
        }
        cx.notify();
    }

    pub fn set_share_result(&mut self, result: Result<String, String>, cx: &mut Context<Self>) {
        let document = &mut self.document;
        match result {
            Ok(email) => {
                let exists = document
                    .ui
                    .collaborators
                    .iter()
                    .any(|c| c.email.eq_ignore_ascii_case(&email));
                if !exists {
                    document.ui.collaborators.push(Collaborator {
                        email: email.clone(),
                        role: "can edit".to_owned(),
                    });
                }
                document.ui.share_status = Some(format!("Invited {email}"));
                document.ui.share_error = false;
                self.invite_field
                    .update(cx, |field, cx| field.set_text("", cx));
            }
            Err(message) => {
                document.ui.share_status = Some(message);
                document.ui.share_error = true;
            }
        }
        cx.notify();
    }

    fn title_edited(&mut self, cx: &mut Context<Self>) {
        let text = self.title_field.read(cx).field_text().to_owned();
        let Document {
            content:
                Content::Ready {
                    title,
                    edit: Some(edit),
                    ..
                },
            ..
        } = &mut self.document
        else {
            return;
        };
        if *title != text && edit.try_send(Edit::Title(text.clone())).is_ok() {
            *title = text;
            cx.notify();
        }
    }

    fn block_edited(&mut self, cx: &mut Context<Self>) {
        let text = self.body_field.read(cx).field_text().to_owned();
        let mut open_insert = false;
        let document = &mut self.document;
        let Some(active_id) = document.ui.active_block.clone() else {
            return;
        };
        let Content::Ready {
            blocks,
            edit: Some(edit),
            ..
        } = &mut document.content
        else {
            return;
        };
        let Some(block) = blocks.iter_mut().find(|b| b.id == active_id) else {
            return;
        };
        if block.markdown != text
            && edit
                .try_send(Edit::Block {
                    id: active_id,
                    markdown: text.clone(),
                })
                .is_ok()
        {
            if text == "/" {
                open_insert = true;
            }
            block.markdown = text;
            cx.notify();
        }
        let need_open = open_insert && !document.ui.insert_menu.is_open();
        if need_open {
            self.set_overlay(OverlayKind::Insert, true, cx);
        }
    }

    fn activate_block(&mut self, id: String, cx: &mut Context<Self>) {
        let document = &mut self.document;
        let markdown = match &document.content {
            Content::Ready {
                blocks,
                edit: Some(_),
                ..
            } => blocks
                .iter()
                .find(|b| b.id == id)
                .map(|b| b.markdown.clone()),
            _ => None,
        };
        if let Some(markdown) = markdown {
            document.ui.active_block = Some(id);
            self.body_field
                .update(cx, |field, cx| field.set_text(&markdown, cx));
            cx.notify();
        }
    }

    fn send_edit(&mut self, edit: Edit, cx: &mut Context<Self>) {
        let Document {
            content: Content::Ready {
                edit: Some(sender), ..
            },
            ..
        } = &self.document
        else {
            return;
        };
        let _ = sender.try_send(edit);
        cx.notify();
    }

    fn update_block(&mut self, id: String, markdown: String, cx: &mut Context<Self>) {
        let document = &mut self.document;
        let Content::Ready {
            blocks,
            edit: Some(edit),
            ..
        } = &mut document.content
        else {
            return;
        };
        let Some(block) = blocks.iter_mut().find(|b| b.id == id) else {
            return;
        };
        if edit
            .try_send(Edit::Block {
                id,
                markdown: markdown.clone(),
            })
            .is_ok()
        {
            block.markdown = markdown.clone();
            self.body_field
                .update(cx, |field, cx| field.set_text(&markdown, cx));
            cx.notify();
        }
    }

    fn apply_toolbar_format(&mut self, format: Format, cx: &mut Context<Self>) {
        let document = &self.document;
        let Content::Ready {
            blocks,
            edit: Some(_),
            ..
        } = &document.content
        else {
            return;
        };
        if let Some(active_id) = document.ui.active_block.clone()
            && let Some(block) = blocks.iter().find(|b| b.id == active_id)
        {
            let next = apply_format(&block.markdown, format);
            self.update_block(active_id, next, cx);
            return;
        }
        let next = apply_format("", format);
        let after = blocks.last().map(|b| b.id.clone());
        self.send_edit(
            Edit::InsertBlock {
                after,
                markdown: next,
            },
            cx,
        );
    }

    fn insert_block_kind(&mut self, kind: BlockKind, cx: &mut Context<Self>) {
        let active = self.document.ui.active_block.clone();
        let after = active.clone().or_else(|| match &self.document.content {
            Content::Ready { blocks, .. } => blocks.last().map(|b| b.id.clone()),
            _ => None,
        });
        let clear_slash = active.filter(|_| self.body_field.read(cx).field_text() == "/");
        if let Some(id) = clear_slash {
            self.update_block(id, kind.markdown().to_owned(), cx);
        } else {
            self.send_edit(
                Edit::InsertBlock {
                    after,
                    markdown: kind.markdown().to_owned(),
                },
                cx,
            );
        }
        self.set_overlay(OverlayKind::Insert, false, cx);
    }

    fn apply_template(&mut self, template: Template, cx: &mut Context<Self>) {
        self.send_edit(
            Edit::InsertTemplate {
                blocks: template.blocks(),
            },
            cx,
        );
        self.set_overlay(OverlayKind::Template, false, cx);
    }

    fn submit_invite(&mut self, cx: &mut Context<Self>) {
        let email = self.invite_field.read(cx).field_text().trim().to_owned();
        let document = &mut self.document;
        if !email.contains('@') || email.contains(char::is_whitespace) {
            document.ui.share_status = Some("Enter a valid email address".to_owned());
            document.ui.share_error = true;
            cx.notify();
            return;
        }
        let page_id = document.id.clone();
        document.ui.share_status = Some("Sending invite...".to_owned());
        document.ui.share_error = false;
        cx.emit(ShareRequest { page_id, email });
        cx.notify();
    }

    fn copy_share_link(&mut self, cx: &mut Context<Self>) {
        let document = &mut self.document;
        let url = format!("https://chatgpt.com/space/{}", document.id);
        cx.write_to_clipboard(ClipboardItem::new_string(url));
        document.ui.copied = true;
        document.ui.share_status = Some("Link copied".to_owned());
        document.ui.share_error = false;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(2))
                .await;
            this.update(cx, |page, cx| {
                page.document.ui.copied = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn toggle_overlay(&mut self, kind: OverlayKind, cx: &mut Context<Self>) {
        let open = self.document.ui.overlay(kind).is_open();
        if !open {
            for other in [
                OverlayKind::Insert,
                OverlayKind::Template,
                OverlayKind::Share,
            ] {
                if other != kind {
                    self.set_overlay(other, false, cx);
                }
            }
        }
        self.set_overlay(kind, !open, cx);
    }

    fn set_overlay(&mut self, kind: OverlayKind, open: bool, cx: &mut Context<Self>) {
        let document = &mut self.document;
        let slot = document.ui.overlay(kind);
        let next_gen = slot.generation().wrapping_add(1);
        if open {
            *slot = Overlay::Open(next_gen);
            cx.notify();
            return;
        }
        if matches!(slot, Overlay::Closed | Overlay::Closing(_)) {
            return;
        }
        if motion::reduced(cx) {
            *slot = Overlay::Closed;
            cx.notify();
            return;
        }
        *slot = Overlay::Closing(next_gen);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(motion::BASIC).await;
            this.update(cx, |page, cx| {
                let slot = page.document.ui.overlay(kind);
                if *slot == Overlay::Closing(next_gen) {
                    *slot = Overlay::Closed;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn document_header(
        &self,
        document: &Document,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = cx.theme().clone();
        let writable = matches!(document.content, Content::Ready { edit: Some(_), .. });
        div()
            .h(px(32.))
            .mb(px(16.))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .min_w_0()
            .child(
                text(document.tab_title(), 13., 18., 500., t.text_secondary)
                    .min_w_0()
                    .truncate(),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .border_1()
                            .border_color(t.border_subtle)
                            .rounded_full()
                            .bg(t.surface_elevated)
                            .child(button(
                                "document-share",
                                "Share",
                                window,
                                cx,
                                |page, _, cx| page.toggle_overlay(OverlayKind::Share, cx),
                            )),
                    )
                    .when(writable, |d| {
                        d.child(
                            div()
                                .border_1()
                                .border_color(t.border_subtle)
                                .rounded_full()
                                .bg(t.surface_elevated)
                                .child(button(
                                    "document-template",
                                    "Use template ▾",
                                    window,
                                    cx,
                                    |page, _, cx| page.toggle_overlay(OverlayKind::Template, cx),
                                )),
                        )
                    }),
            )
    }

    fn document_body(
        &self,
        document: &Document,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = cx.theme().clone();
        match &document.content {
            Content::Loading => div(),
            Content::Failed => text(
                "We’re having trouble loading this page",
                14.,
                20.,
                400.,
                t.text_secondary,
            ),
            Content::Ready { blocks, edit, .. } => {
                let writable = edit.is_some();
                let active_block = document.ui.active_block.clone();
                let title_row = if writable {
                    div()
                        .w_full()
                        .min_w_0()
                        .debug_selector(|| "document-title-input".into())
                        .child(self.title_field.clone())
                } else {
                    div()
                        .w_full()
                        .min_w_0()
                        .child(text(document.title(), 24., 28.8, 500., t.text).truncate())
                };
                let mut block_elements = Vec::new();
                let mut idx = 0;
                while idx < blocks.len() {
                    let block = &blocks[idx];
                    let is_active = writable && active_block.as_deref() == Some(block.id.as_str());
                    if is_active {
                        block_elements.push(
                            self.active_block_row(idx, blocks.len(), &block.id, window, cx)
                                .into_any_element(),
                        );
                        idx += 1;
                    } else if let Some(kind) = visualizations::parse(&block.markdown) {
                        let next_pair = blocks
                            .get(idx + 1)
                            .filter(|next| {
                                !(writable && active_block.as_deref() == Some(next.id.as_str()))
                            })
                            .and_then(|next| visualizations::parse(&next.markdown))
                            .filter(|next_kind| {
                                matches!(
                                    (kind, *next_kind),
                                    (visualizations::Kind::Savings, visualizations::Kind::Solar)
                                        | (
                                            visualizations::Kind::Solar,
                                            visualizations::Kind::Savings
                                        )
                                )
                            });
                        if let Some(next_kind) = next_pair {
                            block_elements.push(
                                div()
                                    .flex()
                                    .items_stretch()
                                    .gap(px(12.))
                                    .child(div().flex_1().min_w_0().child(visualizations::render(
                                        kind,
                                        &document.visualizations,
                                        window,
                                        cx,
                                    )))
                                    .child(div().flex_1().min_w_0().child(visualizations::render(
                                        next_kind,
                                        &document.visualizations,
                                        window,
                                        cx,
                                    )))
                                    .into_any_element(),
                            );
                            idx += 2;
                        } else {
                            block_elements.push(
                                visualizations::render(kind, &document.visualizations, window, cx)
                                    .into_any_element(),
                            );
                            idx += 1;
                        }
                    } else {
                        let block_id = block.id.clone();
                        let rendered = match callout(&block.markdown) {
                            Some((emoji, body)) => div()
                                .flex()
                                .items_start()
                                .gap(px(12.))
                                .px(px(20.))
                                .py(px(16.))
                                .rounded(Theme::RADIUS_XL_BASE)
                                .bg(t.text.opacity(0.05))
                                .when_some(emoji, |d, emoji| {
                                    d.child(
                                        div()
                                            .flex_none()
                                            .size(px(28.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(22.))
                                            .line_height(px(22.))
                                            .child(emoji.to_owned()),
                                    )
                                })
                                .child(div().flex_1().min_w_0().self_center().child(
                                    crate::screens::thread::view::render_markdown(
                                        &body, window, &t,
                                    ),
                                )),
                            None => crate::screens::thread::view::render_markdown(
                                &block.markdown,
                                window,
                                &t,
                            ),
                        };
                        let block_selector = format!("page-block-{}", block.id);
                        block_elements.push(
                            div()
                                .id(SharedString::from(block_selector.clone()))
                                .debug_selector(move || block_selector)
                                .px(px(8.))
                                .py(px(4.))
                                .rounded(px(8.))
                                .when(writable, |d| {
                                    d.cursor_pointer()
                                        .hover(|s| s.bg(t.ghost_hover.opacity(0.5)))
                                        .on_click(cx.listener(move |page, _, _, cx| {
                                            page.activate_block(block_id.clone(), cx)
                                        }))
                                })
                                .child(rendered)
                                .into_any_element(),
                        );
                        idx += 1;
                    }
                }
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(title_row)
                    .when(writable, |d| d.child(self.formatting_toolbar(window, cx)))
                    .when(writable && document.ui.insert_menu.is_visible(), |d| {
                        d.child(animated_panel(
                            "page-insert-menu",
                            document.ui.insert_menu,
                            self.insert_menu_panel(window, cx),
                            cx,
                        ))
                    })
                    .when(writable && document.ui.template_menu.is_visible(), |d| {
                        d.child(animated_panel(
                            "page-template-menu",
                            document.ui.template_menu,
                            self.template_menu_panel(window, cx),
                            cx,
                        ))
                    })
                    .when(blocks.is_empty() && writable, |d| {
                        d.child(
                            div()
                                .id("document-empty-add")
                                .debug_selector(|| "document-empty-add".into())
                                .px(px(12.))
                                .py(px(10.))
                                .rounded(Theme::RADIUS_XL_BASE)
                                .border_1()
                                .border_color(t.border_subtle)
                                .cursor_pointer()
                                .hover(|s| s.bg(t.ghost_hover))
                                .on_click(cx.listener(|page, _, _, cx| {
                                    page.insert_block_kind(BlockKind::Text, cx)
                                }))
                                .child(text(
                                    "Click to add a block or press + Block",
                                    14.,
                                    20.,
                                    400.,
                                    t.text_secondary,
                                )),
                        )
                    })
                    .children(block_elements)
                    .when(document.ui.share_menu.is_visible(), |d| {
                        d.child(animated_panel(
                            "page-share-menu",
                            document.ui.share_menu,
                            self.share_popover_panel(document, window, cx),
                            cx,
                        ))
                    })
            }
        }
    }

    fn active_block_row(
        &self,
        index: usize,
        total: usize,
        block_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let t = cx.theme().clone();
        let id_up = block_id.to_owned();
        let id_down = block_id.to_owned();
        let id_delete = block_id.to_owned();
        let id_insert = block_id.to_owned();
        let accent: gpui::Hsla = gpui::rgb(0x0285ff).into();
        let edit_selector = format!("page-block-edit-{block_id}");
        div()
            .id(SharedString::from(edit_selector.clone()))
            .debug_selector(move || edit_selector)
            .flex()
            .flex_col()
            .gap(px(6.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(accent)
            .bg(t.surface_elevated)
            .child(self.body_field.clone())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .child(text("Type / for blocks", 11., 16., 400., t.text_tertiary))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .when(index > 0, |d| {
                                d.child(button(
                                    SharedString::from(format!("block-up-{block_id}")),
                                    "Up",
                                    window,
                                    cx,
                                    move |page, _, cx| {
                                        page.send_edit(
                                            Edit::MoveBlock {
                                                id: id_up.clone(),
                                                up: true,
                                            },
                                            cx,
                                        )
                                    },
                                ))
                            })
                            .when(index + 1 < total, |d| {
                                d.child(button(
                                    SharedString::from(format!("block-down-{block_id}")),
                                    "Down",
                                    window,
                                    cx,
                                    move |page, _, cx| {
                                        page.send_edit(
                                            Edit::MoveBlock {
                                                id: id_down.clone(),
                                                up: false,
                                            },
                                            cx,
                                        )
                                    },
                                ))
                            })
                            .child(button(
                                SharedString::from(format!("block-add-after-{block_id}")),
                                "+ Below",
                                window,
                                cx,
                                move |page, _, cx| {
                                    page.send_edit(
                                        Edit::InsertBlock {
                                            after: Some(id_insert.clone()),
                                            markdown: String::new(),
                                        },
                                        cx,
                                    )
                                },
                            ))
                            .child(button(
                                SharedString::from(format!("block-delete-{block_id}")),
                                "Delete",
                                window,
                                cx,
                                move |page, _, cx| {
                                    page.send_edit(
                                        Edit::RemoveBlock {
                                            id: id_delete.clone(),
                                        },
                                        cx,
                                    )
                                },
                            )),
                    ),
            )
    }

    fn formatting_toolbar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let t = cx.theme().clone();
        let tool = |id: &'static str,
                    label: &'static str,
                    format: Format,
                    window: &mut Window,
                    cx: &mut Context<Self>| {
            div()
                .rounded(px(6.))
                .border_1()
                .border_color(t.border_subtle)
                .child(button(id, label, window, cx, move |page, _, cx| {
                    page.apply_toolbar_format(format, cx)
                }))
        };
        div()
            .id("page-formatting-toolbar")
            .debug_selector(|| "page-formatting-toolbar".into())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .py(px(6.))
            .rounded(px(10.))
            .border_1()
            .border_color(t.border_subtle)
            .bg(t.surface_elevated)
            .child(tool("fmt-bold", "B", Format::Bold, window, cx))
            .child(tool("fmt-italic", "I", Format::Italic, window, cx))
            .child(tool("fmt-h1", "H1", Format::Heading, window, cx))
            .child(tool("fmt-bullet", "•", Format::Bullet, window, cx))
            .child(tool("fmt-check", "☐", Format::Checklist, window, cx))
            .child(
                div()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(t.border_subtle)
                    .child(button(
                        "toolbar-add-block",
                        "+ Block",
                        window,
                        cx,
                        |page, _, cx| page.toggle_overlay(OverlayKind::Insert, cx),
                    )),
            )
    }

    fn insert_menu_panel(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let t = cx.theme().clone();
        div()
            .id("page-insert-menu-panel")
            .debug_selector(|| "page-insert-menu-panel".into())
            .w(px(220.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(6.))
            .rounded(px(10.))
            .border_1()
            .border_color(t.border_strong)
            .bg(t.surface_elevated)
            .children(BlockKind::ALL.into_iter().map(|kind| {
                let id = SharedString::from(format!("insert-block-{}", kind.label()));
                button(id, kind.label(), window, cx, move |page, _, cx| {
                    page.insert_block_kind(kind, cx)
                })
            }))
    }

    fn template_menu_panel(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let t = cx.theme().clone();
        div()
            .id("page-template-menu-panel")
            .debug_selector(|| "page-template-menu-panel".into())
            .w(px(220.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(6.))
            .rounded(px(10.))
            .border_1()
            .border_color(t.border_strong)
            .bg(t.surface_elevated)
            .children(Template::ALL.into_iter().map(|template| {
                let id = SharedString::from(format!("template-{}", template.label()));
                button(id, template.label(), window, cx, move |page, _, cx| {
                    page.apply_template(template, cx)
                })
            }))
    }

    fn share_popover_panel(
        &self,
        document: &Document,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let t = cx.theme().clone();
        let copy_label = if document.ui.copied {
            "Copied"
        } else {
            "Copy link"
        };
        div()
            .id("page-share-popover")
            .debug_selector(|| "page-share-popover".into())
            .w(px(280.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(14.))
            .rounded(px(12.))
            .border_1()
            .border_color(t.border_strong)
            .bg(t.surface_elevated)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(text("Share page", 14., 20., 600., t.text))
                    .child(button("share-close", "Close", window, cx, |page, _, cx| {
                        page.set_overlay(OverlayKind::Share, false, cx)
                    })),
            )
            .when(document.ui.collaborators.is_empty(), |d| {
                d.child(text(
                    "Only you have access",
                    12.,
                    18.,
                    400.,
                    t.text_secondary,
                ))
            })
            .children(document.ui.collaborators.iter().map(|collab| {
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(text(collab.email.clone(), 12., 18., 500., t.text))
                    .child(text(collab.role.clone(), 12., 18., 400., t.text_secondary))
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(30.))
                            .px(px(8.))
                            .flex()
                            .items_center()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(t.border_subtle)
                            .bg(t.surface)
                            .debug_selector(|| "share-invite-input".into())
                            .on_key_down(cx.listener(|page, event: &KeyDownEvent, _, cx| {
                                if event.keystroke.key.as_str() == "enter" {
                                    page.submit_invite(cx);
                                    cx.stop_propagation();
                                }
                            }))
                            .child(self.invite_field.clone()),
                    )
                    .child(
                        div()
                            .border_1()
                            .border_color(t.border_subtle)
                            .rounded(px(8.))
                            .child(button(
                                "share-invite-send",
                                "Invite",
                                window,
                                cx,
                                |page, _, cx| page.submit_invite(cx),
                            )),
                    ),
            )
            .when_some(document.ui.share_status.clone(), |d, status| {
                let color = if document.ui.share_error {
                    t.text_error
                } else {
                    t.text_secondary
                };
                d.child(text(status, 12., 16., 400., color))
            })
            .child(
                div().flex().items_center().child(
                    div()
                        .border_1()
                        .border_color(t.border_subtle)
                        .rounded(px(8.))
                        .child(button(
                            "share-copy-link",
                            copy_label,
                            window,
                            cx,
                            |page, _, cx| page.copy_share_link(cx),
                        )),
                ),
            )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OverlayKind {
    Insert,
    Template,
    Share,
}

fn callout(markdown: &str) -> Option<(Option<&str>, String)> {
    let mut lines = markdown.lines();
    let emoji = match lines.next()?.strip_prefix("> [!CALLOUT]")? {
        "" => None,
        rest => Some(
            rest.strip_prefix(' ')
                .filter(|e| !e.contains(char::is_whitespace))?,
        ),
    };
    let body = lines
        .map(|line| line.strip_prefix("> ").or_else(|| line.strip_prefix('>')))
        .collect::<Option<Vec<_>>>()?;
    Some((emoji, body.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::{BlockKind, Format, Template, apply_format, callout};

    #[test]
    fn callout_parses_the_original_marker() {
        let guide = "> [!CALLOUT] 💡\n>\n> Pages are a place for you.\n> **Two** lines";
        assert_eq!(
            callout(guide),
            Some((
                Some("💡"),
                "\nPages are a place for you.\n**Two** lines".into()
            ))
        );
        assert_eq!(callout("> [!CALLOUT]\n> text"), Some((None, "text".into())));
        assert_eq!(callout("> [!CALLOUT] not an emoji\n> text"), None);
        assert_eq!(callout("> a quote\n> text"), None);
        assert_eq!(callout("> [!CALLOUT] 💡\nlazy line"), None);
    }

    #[test]
    fn apply_format_wraps_and_toggles_markdown_markers() {
        assert_eq!(apply_format("hello", Format::Bold), "**hello**");
        assert_eq!(apply_format("**hello**", Format::Bold), "hello");
        assert_eq!(apply_format("", Format::Bold), "**bold**");
        assert_eq!(apply_format("hello", Format::Italic), "*hello*");
        assert_eq!(apply_format("*hello*", Format::Italic), "hello");
        assert_eq!(apply_format("Title", Format::Heading), "# Title");
        assert_eq!(apply_format("# Title", Format::Heading), "Title");
        assert_eq!(apply_format("Item", Format::Bullet), "- Item");
        assert_eq!(apply_format("- Item", Format::Bullet), "Item");
        assert_eq!(apply_format("Task", Format::Checklist), "- [ ] Task");
        assert_eq!(apply_format("- [ ] Task", Format::Checklist), "Task");
    }

    #[test]
    fn templates_and_block_kinds_provide_non_empty_content() {
        for template in Template::ALL {
            assert!(!template.blocks().is_empty(), "{}", template.label());
        }
        assert_eq!(BlockKind::Callout.markdown(), "> [!CALLOUT] 💡\n> Note");
        assert_eq!(BlockKind::Checklist.markdown(), "- [ ] Task");
    }
}
