//! A Page opened from the Space landing, as the original's row opens `/space/{page_id}`:
//! its title and Markdown blocks, read-only. The app keeps it live from the Page's
//! realtime room while it stays open.

use super::{SpacePage, button};
use crate::{icon::icon, text};
use gpui::{Context, Div, ParentElement, SharedString, Styled, Window, div, px};
use theme::ActiveTheme as _;

/// A Page row was pressed: the app opens the Page's realtime room.
#[derive(Clone, Debug)]
pub struct OpenPage(pub String);

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Content {
    #[default]
    Loading,
    /// The synced document: each top-level block's Markdown, in order.
    Ready {
        title: String,
        blocks: Vec<String>,
    },
    Failed,
}

/// The open Page.
#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub id: String,
    /// The list row's title until the room syncs.
    pub title: String,
    pub content: Content,
}

impl Document {
    /// The synced title, else the row's; an empty title reads `Untitled` as the list does.
    fn title(&self) -> SharedString {
        let title = match &self.content {
            Content::Ready { title, .. } => title,
            _ => &self.title,
        };
        if title.trim().is_empty() {
            "Untitled".into()
        } else {
            title.clone().into()
        }
    }
}

impl SpacePage {
    pub(super) fn open_document(&mut self, id: String, title: String, cx: &mut Context<Self>) {
        // The open Page's room already runs; a second click must not open another.
        if self.document.as_ref().is_some_and(|d| d.id == id) {
            return;
        }
        self.document = Some(Document {
            id: id.clone(),
            title,
            content: Content::Loading,
        });
        cx.emit(OpenPage(id));
        cx.notify();
    }

    /// Shows `content` when Page `id` is still the open one.
    pub fn set_document(&mut self, id: &str, content: Content, cx: &mut Context<Self>) {
        if let Some(document) = self.document.as_mut().filter(|d| d.id == id) {
            document.content = content;
            cx.notify();
        }
    }

    pub fn close_document(&mut self, cx: &mut Context<Self>) {
        self.document = None;
        cx.notify();
    }

    /// `Space › {title}`, the Library's breadcrumb style.
    pub(super) fn document_header(
        &self,
        document: &Document,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = cx.theme().clone();
        div()
            .h(px(32.))
            .mb(px(24.))
            .flex()
            .items_center()
            .gap(px(4.))
            .min_w_0()
            .child(button(
                "document-space",
                "Space",
                window,
                cx,
                |page, _, cx| page.close_document(cx),
            ))
            .child(icon("chevron-right", 16., t.text_tertiary))
            .child(text(document.title(), 24., 28.8, 500., t.text).truncate())
    }

    pub(super) fn document_body(
        &self,
        document: &Document,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = cx.theme().clone();
        match &document.content {
            Content::Loading => div(),
            // `codex.space.page.connectionFailed`
            Content::Failed => text(
                "We’re having trouble loading this page",
                14.,
                20.,
                400.,
                t.text_secondary,
            ),
            Content::Ready { blocks, .. } => {
                div()
                    .flex()
                    .flex_col()
                    .max_w(px(768.))
                    .children(blocks.iter().map(|markdown| {
                        crate::screens::thread::view::render_markdown(markdown, window, &t)
                    }))
            }
        }
    }
}
