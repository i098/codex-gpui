//! The ChatGPT and Work modes' sidebar: Projects and Recents stay, and Recents also lists the
//! account's ChatGPT conversations (`GET /conversations`, loaded by the owner).

use super::{HomeSidebar, RADIUS_ROW};
use crate::{focus, text};
use gpui::{
    AnyElement, Context, Corners, EventEmitter, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use theme::ActiveTheme as _;

/// One ChatGPT conversation row; `url` is its canonical `https://chatgpt.com/c/<id>` page.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatGptChat {
    pub id: String,
    pub title: SharedString,
    pub url: String,
}

/// Emitted when a pick or a shortcut changes the mode: the new [`super::MODES`] index.
pub struct ModeChanged(pub usize);

pub struct OpenChatGptChat(pub String);

impl EventEmitter<ModeChanged> for HomeSidebar {}
impl EventEmitter<OpenChatGptChat> for HomeSidebar {}

impl HomeSidebar {
    pub fn chatgpt_surface(&self) -> bool {
        self.mode != super::DEFAULT_MODE
    }

    pub fn chatgpt_chats(&self) -> &[ChatGptChat] {
        &self.chatgpt_chats
    }

    pub fn set_chatgpt_chats(&mut self, chats: Vec<ChatGptChat>, cx: &mut Context<Self>) {
        self.chatgpt_chats = chats;
        cx.notify();
    }

    pub(super) fn chatgpt_rows(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rows: Vec<_> = if self.chatgpt_surface() {
            self.chatgpt_chats
                .iter()
                .map(|chat| chat_row(chat, self.selected.as_deref(), window, cx))
                .collect()
        } else {
            Vec::new()
        };
        div().flex().flex_col().children(rows).into_any_element()
    }
}

fn chat_row(
    chat: &ChatGptChat,
    selected: Option<&str>,
    window: &mut Window,
    cx: &mut Context<HomeSidebar>,
) -> gpui::Stateful<gpui::Div> {
    let id = SharedString::from(format!("chatgpt-chat-{}", chat.id));
    let chat_id = chat.id.clone();
    let key_chat_id = chat.id.clone();
    let handle = focus::handle(id.clone(), 0, window, cx);
    let t = cx.theme();
    let hover = t.ghost_hover;
    let is_selected = selected.is_some_and(|s| s == format!("/c/{}", chat.id));
    let fill = is_selected.then_some(hover);
    let row = div()
        .id(id.clone())
        .debug_selector({
            let sel = id.clone();
            move || sel.to_string()
        })
        .group(id.clone())
        .role(gpui::Role::Link)
        .aria_label(chat.title.clone())
        .relative()
        .h(px(30.))
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .inset_0()
                .opacity(if is_selected { 1. } else { 0. })
                .group_hover(id.clone(), |s| s.opacity(1.))
                .child(shapes::decoration(shapes::Decoration {
                    radius: Corners::all(RADIUS_ROW),
                    corner: shapes::Corner::Squircle,
                    fill: fill.or(Some(hover)),
                    ..Default::default()
                })),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(5.))
                .h(px(20.))
                .pl(px(8.))
                .overflow_hidden()
                .layer()
                .child(text(chat.title.clone(), 14., 20., 430., t.text_default_nav))
                .child(shapes::x_fade(px(8.), px(16.))),
        );
    focus::ring(row, &handle, RADIUS_ROW, px(2.), cx)
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(OpenChatGptChat(chat_id.clone()))))
        .on_key_down(cx.listener(move |_, event: &gpui::KeyDownEvent, _, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                cx.emit(OpenChatGptChat(key_chat_id.clone()));
                cx.stop_propagation();
            }
        }))
}
