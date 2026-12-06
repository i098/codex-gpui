//! A Page opened from the Space landing, as the original's row opens `/space/{page_id}`:
//! its title and Markdown blocks, read-only. The app keeps it live from the Page's
//! realtime room while it stays open.

use super::{SpacePage, button};
use crate::{icon::icon, text};
use gpui::{
    Context, Div, ParentElement, SharedString, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use theme::{ActiveTheme as _, Theme};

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
                        match callout(markdown) {
                            // `[data-page-callout]`: a tinted box, the emoji in a 28 px cell beside the text.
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
                                            // `--control-icon-size-xl`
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
                            None => {
                                crate::screens::thread::view::render_markdown(markdown, window, &t)
                            }
                        }
                    }))
            }
        }
    }
}

/// A `> [!CALLOUT] 💡` quote, which the original parses into its `callout` node: the optional
/// emoji and the quote's inner Markdown. Any other block is `None`.
fn callout(markdown: &str) -> Option<(Option<&str>, String)> {
    let mut lines = markdown.lines();
    let emoji = match lines.next()?.strip_prefix("> [!CALLOUT]")? {
        "" => None,
        // The original accepts one emoji only; other text keeps the block a plain quote.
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
    use super::callout;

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
}
