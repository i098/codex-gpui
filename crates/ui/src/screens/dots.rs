use crate::composer::{Composer, Submission};
use crate::focus;
use crate::motion::{BASIC, EASE_IN_OUT, HoverFade};
use crate::screens::thread::view::{VoiceCard, VoiceLine};
use crate::{Shell, text};
use gpui::{
    AnyView, App, AppContext as _, Context, Entity, EventEmitter, Focusable as _, Global,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use theme::ActiveTheme as _;

pub struct Capable(pub bool);

impl Global for Capable {}

pub fn capable(accounts: &Value, account_id: &str) -> bool {
    accounts["accounts"][account_id]["account"]["tbo_config"]["tbo_available"] == true
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub id: String,
    pub own: bool,
    pub text: String,
    pub created_at: String,
    pub request_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub dot_id: String,
    pub thread_id: Option<String>,
    pub room_id: String,
    pub user_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Conversation {
    pub profile: Profile,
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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Primary {
    pub dot_id: Option<String>,
    pub thread_id: Option<String>,
    pub room_id: Option<String>,
    pub user_id: Option<String>,
}

pub struct Refresh;
pub struct SendPrompt(pub Submission);
pub struct StartVoice;
pub struct EndVoice;
pub struct ToggleMic;
pub struct ToggleOutput;
pub struct ConnectPhone;

impl EventEmitter<Refresh> for Page {}
impl EventEmitter<SendPrompt> for Page {}
impl EventEmitter<StartVoice> for Page {}
impl EventEmitter<EndVoice> for Page {}
impl EventEmitter<ToggleMic> for Page {}
impl EventEmitter<ToggleOutput> for Page {}
impl EventEmitter<ConnectPhone> for Page {}

const WIDTH: f32 = 708.;

fn scalar_text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn string_field(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(scalar_text))
}

pub fn parse_room_id(body: &Value) -> Option<String> {
    let root = body.as_object()?;
    let keys = [
        "id",
        "room_id",
        "roomId",
        "messaging_room_id",
        "messagingRoomId",
        "dm_room_id",
        "dmRoomId",
    ];
    let direct = keys
        .iter()
        .find_map(|key| root.get(*key).and_then(scalar_text));
    direct.or_else(|| {
        ["room", "selection", "dot"].iter().find_map(|name| {
            root.get(*name)
                .and_then(Value::as_object)
                .and_then(|object| {
                    keys.iter()
                        .find_map(|key| object.get(*key).and_then(scalar_text))
                })
        })
    })
}

pub fn parse_primary(body: &Value) -> Result<Primary, String> {
    let root = body
        .as_object()
        .ok_or_else(|| "dot response is not an object".to_owned())?;
    let objects: Vec<&serde_json::Map<String, Value>> = ["selection", "dot", "primary"]
        .iter()
        .filter_map(|key| root.get(*key).and_then(Value::as_object))
        .chain(std::iter::once(root))
        .collect();
    let first = |keys: &[&str]| {
        objects.iter().find_map(|object| {
            keys.iter()
                .find_map(|key| object.get(*key).and_then(scalar_text))
        })
    };
    let dot_id = first(&[
        "dot_id", "dotId", "aeon_id", "aeonId", "tbo_id", "tboId", "id",
    ]);
    let thread_id = first(&[
        "thread_id",
        "threadId",
        "active_root_thread_id",
        "activeRootThreadId",
    ])
    .or_else(|| {
        objects.iter().find_map(|object| {
            object
                .get("thread")
                .and_then(Value::as_object)
                .and_then(|thread| thread.get("id").and_then(scalar_text))
        })
    });
    let room_id = first(&[
        "messaging_room_id",
        "messagingRoomId",
        "room_id",
        "roomId",
        "dm_room_id",
        "dmRoomId",
    ]);
    let user_id = first(&["account_user_id", "accountUserId", "user_id", "userId"]);
    if dot_id.is_none() && thread_id.is_none() && room_id.is_none() {
        return Err("dot response did not include a dot or room".to_owned());
    }
    Ok(Primary {
        dot_id,
        thread_id,
        room_id,
        user_id,
    })
}

pub fn parse_room(body: &Value, requested: &str) -> Result<String, String> {
    if !body.is_object() {
        return Err("room response is not an object".to_owned());
    }
    Ok(parse_room_id(body).unwrap_or_else(|| requested.to_owned()))
}

fn content_text(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.trim().to_owned();
    }
    if let Some(text) = content.get("text").and_then(Value::as_str) {
        return text.trim().to_owned();
    }
    if let Some(parts) = content
        .get("parts")
        .and_then(Value::as_array)
        .or_else(|| content.as_array())
    {
        return parts
            .iter()
            .filter_map(|part| {
                part.as_str()
                    .or_else(|| part.get("text").and_then(Value::as_str))
            })
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_owned();
    }
    String::new()
}

fn message_text(entry: &Value) -> String {
    let body = content_text(&entry["content"]);
    if !body.is_empty() {
        return body;
    }
    content_text(&entry["text"])
}

pub fn parse_messages(body: &Value, user_id: &str) -> Result<Vec<Message>, String> {
    let list = body
        .as_array()
        .or_else(|| body.get("items").and_then(Value::as_array))
        .or_else(|| body.get("messages").and_then(Value::as_array))
        .ok_or_else(|| "messages response did not include items".to_owned())?;
    let mut messages = Vec::new();
    for entry in list {
        let deleted = match entry.get("deleted_at") {
            Some(Value::Null) | None => false,
            Some(Value::String(value)) => !value.is_empty(),
            Some(Value::Bool(value)) => *value,
            Some(_) => true,
        };
        if deleted {
            continue;
        }
        let Some(id) = string_field(entry, &["id", "message_id", "messageId"]) else {
            continue;
        };
        let text = message_text(entry);
        if text.is_empty() {
            continue;
        }
        let role = entry["role"].as_str().unwrap_or("user");
        let author = string_field(
            entry,
            &[
                "account_user_id",
                "accountUserId",
                "user_id",
                "userId",
                "author_id",
                "authorId",
            ],
        )
        .or_else(|| {
            entry
                .get("author")
                .and_then(Value::as_object)
                .and_then(|author| {
                    ["id", "account_user_id", "user_id"]
                        .iter()
                        .find_map(|key| author.get(*key).and_then(scalar_text))
                })
        });
        let own = if role == "assistant" {
            false
        } else if let Some(author) = author {
            author == user_id
        } else {
            role == "user"
        };
        let created_at = scalar_text(&entry["created_at"]).unwrap_or_default();
        let request_id = scalar_text(&entry["request_id"]);
        messages.push(Message {
            id,
            own,
            text,
            created_at,
            request_id,
        });
    }
    messages.sort_by(|a, b| {
        a.created_at
            .cmp(&b.created_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(messages)
}

pub struct Page {
    pub load: Load,
    pub generation: u64,
    pub notice: Option<Notice>,
    notice_fade: HoverFade,
    onboarding_open: bool,
    onboarding_fade: HoverFade,
    call: Option<VoiceCard>,
    call_open: bool,
    call_fade: HoverFade,
    mic_muted: bool,
    output_muted: bool,
    message_fades: HashMap<String, HoverFade>,
    epoch: std::time::Instant,
    pub sending: bool,
    pub composer: Entity<Composer>,
}

impl Page {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let page_entity = cx.entity().downgrade();
        let composer = cx.new(|cx| {
            let mut composer = Composer::thread(window, cx);
            composer.allow_without_model(cx);
            composer.set_placeholder("Message your dot...", cx);
            composer.on_submit(move |submission, _, cx| {
                let submission = submission.clone();
                page_entity
                    .update(cx, |_, cx| cx.emit(SendPrompt(submission)))
                    .ok();
            });
            composer
        });
        Self {
            load: Load::Loading,
            generation: 0,
            notice: None,
            notice_fade: HoverFade::settled(0.0),
            onboarding_open: false,
            onboarding_fade: HoverFade::settled(0.0),
            call: None,
            call_open: false,
            call_fade: HoverFade::settled(0.0),
            mic_muted: false,
            output_muted: false,
            message_fades: HashMap::new(),
            epoch: cx.background_executor().now(),
            sending: false,
            composer,
        }
    }

    fn elapsed(&self, cx: &App) -> Duration {
        cx.background_executor()
            .now()
            .saturating_duration_since(self.epoch)
    }

    pub fn conversation(&self) -> Option<&Conversation> {
        match &self.load {
            Load::Ready(conversation) => Some(conversation),
            _ => None,
        }
    }

    pub fn thread_id(&self) -> Option<String> {
        self.conversation()
            .and_then(|conversation| conversation.profile.thread_id.clone())
    }

    pub fn begin_loading(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self.load = Load::Loading;
        self.sending = false;
        cx.notify();
    }

    pub fn set_loaded(&mut self, conversation: Conversation, cx: &mut Context<Self>) {
        let empty = conversation.messages.is_empty();
        let now = self.elapsed(cx);
        if !empty {
            if self.onboarding_open {
                self.onboarding_open = false;
                self.onboarding_fade
                    .transition(0.0, now, BASIC, EASE_IN_OUT);
            }
        } else if !self.onboarding_open {
            self.onboarding_open = true;
            self.onboarding_fade
                .transition(1.0, now, BASIC, EASE_IN_OUT);
        }
        self.load = Load::Ready(conversation);
        self.sending = false;
        self.sync_message_fades(cx);
        cx.notify();
    }

    pub fn set_failed(&mut self, error: String, cx: &mut Context<Self>) {
        self.load = Load::Failed(error);
        self.sending = false;
        if self.onboarding_open {
            self.onboarding_open = false;
            let now = self.elapsed(cx);
            self.onboarding_fade
                .transition(0.0, now, BASIC, EASE_IN_OUT);
        }
        cx.notify();
    }

    pub fn hide_onboarding(&mut self, cx: &mut Context<Self>) {
        if !self.onboarding_open {
            return;
        }
        self.onboarding_open = false;
        let now = self.elapsed(cx);
        self.onboarding_fade
            .transition(0.0, now, BASIC, EASE_IN_OUT);
        cx.notify();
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

    pub fn set_call(&mut self, card: Option<VoiceCard>, cx: &mut Context<Self>) {
        match card {
            Some(card) => {
                let opening = !self.call_open;
                self.call = Some(card);
                self.call_open = true;
                let now = self.elapsed(cx);
                if opening {
                    self.mic_muted = false;
                    self.output_muted = false;
                    self.call_fade.transition(1.0, now, BASIC, EASE_IN_OUT);
                } else if self.call_fade.value(now) < 1.0 {
                    self.call_fade.transition(1.0, now, BASIC, EASE_IN_OUT);
                }
                cx.notify();
            }
            None => {
                if self.call_open || self.call.is_some() {
                    self.call_open = false;
                    let now = self.elapsed(cx);
                    self.call_fade.transition(0.0, now, BASIC, EASE_IN_OUT);
                    cx.notify();
                }
            }
        }
    }

    pub fn begin_send(&mut self, request_id: &str, text: &str, cx: &mut Context<Self>) -> bool {
        if self.sending || text.is_empty() {
            return false;
        }
        {
            let Load::Ready(conversation) = &mut self.load else {
                return false;
            };
            conversation.messages.push(Message {
                id: format!("pending:{request_id}"),
                own: true,
                text: text.to_owned(),
                created_at: String::new(),
                request_id: Some(request_id.to_owned()),
            });
        }
        self.sending = true;
        self.sync_message_fades(cx);
        self.hide_onboarding(cx);
        cx.notify();
        true
    }

    pub fn finish_send(
        &mut self,
        request_id: &str,
        result: Result<Vec<Message>, String>,
        cx: &mut Context<Self>,
    ) {
        self.sending = false;
        match result {
            Ok(messages) => self.set_messages(messages, cx),
            Err(error) => {
                let pending_id = format!("pending:{request_id}");
                if let Load::Ready(conversation) = &mut self.load {
                    conversation
                        .messages
                        .retain(|message| message.id != pending_id);
                }
                self.sync_message_fades(cx);
                self.show_notice(format!("Couldn't send message: {error}"), true, cx);
            }
        }
    }

    pub fn set_messages(&mut self, messages: Vec<Message>, cx: &mut Context<Self>) {
        let mut show = false;
        if let Load::Ready(conversation) = &mut self.load {
            let pending: Vec<Message> = conversation
                .messages
                .iter()
                .filter(|message| message.id.starts_with("pending:"))
                .cloned()
                .collect();
            let mut merged = messages;
            for pending in pending {
                let request = pending.request_id.as_deref().unwrap_or_default();
                let by_request = merged
                    .iter()
                    .any(|message| message.request_id.as_deref() == Some(request));
                let no_request_ids = merged.iter().all(|message| message.request_id.is_none());
                let by_text = no_request_ids
                    && merged.iter().rev().any(|message| {
                        message.own && message.text == pending.text && message.id != pending.id
                    });
                if !(by_request || by_text) {
                    merged.push(pending);
                }
            }
            show = !merged.is_empty();
            conversation.messages = merged;
        }
        if show {
            self.hide_onboarding(cx);
        }
        self.sync_message_fades(cx);
        cx.notify();
    }

    fn sync_message_fades(&mut self, cx: &mut Context<Self>) {
        let now = self.elapsed(cx);
        let ids: HashSet<String> = match &self.load {
            Load::Ready(conversation) => conversation
                .messages
                .iter()
                .map(|message| message.id.clone())
                .collect(),
            _ => HashSet::new(),
        };
        self.message_fades.retain(|id, _| ids.contains(id));
        for id in ids {
            self.message_fades.entry(id).or_insert_with(|| {
                let mut fade = HoverFade::settled(0.0);
                fade.transition(1.0, now, BASIC, EASE_IN_OUT);
                fade
            });
        }
    }

    fn error(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let retry = div()
            .id("dots-retry")
            .debug_selector(|| "dots-retry".into())
            .role(gpui::Role::Button)
            .aria_label("Try again")
            .tab_index(0)
            .h(px(28.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(t.text_error.opacity(0.2))
            .hover(|s| s.bg(t.text_error.opacity(0.1)))
            .child(text("Try again", 14., 20., 430., t.text_error))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Refresh)))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    cx.emit(Refresh);
                    cx.stop_propagation();
                }
            }));
        div()
            .id("dots-error")
            .role(gpui::Role::Alert)
            .h(px(57.))
            .pl(px(20.))
            .pr(px(12.))
            .flex()
            .items_center()
            .justify_between()
            .rounded(px(16.))
            .border_1()
            .border_color(t.border)
            .bg(t.text_error.opacity(0.04))
            .child(text("Couldn't load your dot", 14., 20., 430., t.text_error))
            .child(retry)
    }

    fn heading(&self, cx: &App) -> gpui::AnyElement {
        let t = cx.theme();
        let show_orb = !matches!(self.load, Load::Failed(_));
        div()
            .flex()
            .items_center()
            .gap(px(20.))
            .child(text("Your dot", 28., 36., 430., t.text))
            .when(show_orb, |row| {
                row.child(
                    div()
                        .id("dots-orb")
                        .debug_selector(|| "dots-orb".into())
                        .size(px(34.))
                        .flex_none()
                        .rounded_full()
                        .bg(t.accent.opacity(0.22))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .size(px(22.))
                                .rounded_full()
                                .bg(t.accent)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(div().size(px(7.)).rounded_full().bg(t.text)),
                        ),
                )
            })
            .into_any_element()
    }

    fn pill_button(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_press: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> gpui::AnyElement {
        let t = cx.theme().clone();
        let label: SharedString = label.into();
        let handle = focus::handle(id, 0, window, cx);
        let press = std::rc::Rc::new(on_press);
        let click = press.clone();
        let key = press.clone();
        let button = div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .role(gpui::Role::Button)
            .aria_label(label.clone())
            .tab_index(0)
            .h(px(28.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(t.border)
            .cursor_pointer()
            .hover(|s| s.bg(t.ghost_hover))
            .child(text(label, 13., 18., 500., t.text));
        focus::ring(button, &handle, px(14.), px(2.), cx)
            .on_click(cx.listener(move |this, _, window, cx| click(this, window, cx)))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    key(this, window, cx);
                    cx.stop_propagation();
                }
            }))
            .into_any_element()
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
                .id("dots-notice")
                .debug_selector(|| "dots-notice".into())
                .role(gpui::Role::Status)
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
                        .id("dots-notice-dismiss")
                        .debug_selector(|| "dots-notice-dismiss".into())
                        .role(gpui::Role::Button)
                        .aria_label("Dismiss")
                        .tab_index(0)
                        .h(px(28.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .border_1()
                        .border_color(if notice.error {
                            t.text_error.opacity(0.2)
                        } else {
                            t.border
                        })
                        .cursor_pointer()
                        .hover(|s| {
                            s.bg(if notice.error {
                                t.text_error.opacity(0.1)
                            } else {
                                t.ghost_hover
                            })
                        })
                        .child(text("Dismiss", 12., 16., 500., color))
                        .on_click(cx.listener(|this, _, _, cx| this.clear_notice(cx))),
                )
                .into_any_element(),
        )
    }

    fn onboarding_card(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let now = self.elapsed(cx);
        let progress = self.onboarding_fade.value(now);
        let animating = self.onboarding_fade.is_animating(now);
        if animating {
            window.request_animation_frame();
        }
        if !self.onboarding_open && !animating && progress <= 0.001 {
            return None;
        }
        let t = cx.theme().clone();
        let message =
            self.pill_button("dots-message", "Message", window, cx, |this, window, cx| {
                this.hide_onboarding(cx);
                this.composer.focus_handle(cx).focus(window, cx);
            });
        let voice = self.pill_button(
            "dots-voice-call",
            "Voice call",
            window,
            cx,
            |this, _, cx| {
                this.hide_onboarding(cx);
                cx.emit(StartVoice);
            },
        );
        let phone = self.pill_button(
            "dots-connect-phone",
            "Connect phone",
            window,
            cx,
            |this, _, cx| {
                this.hide_onboarding(cx);
                cx.emit(ConnectPhone);
            },
        );
        Some(
            div()
                .id("dots-onboarding")
                .debug_selector(|| "dots-onboarding".into())
                .w_full()
                .p(px(16.))
                .rounded(px(20.))
                .border_1()
                .border_color(t.border_subtle)
                .bg(t.text_alpha_10)
                .opacity(progress)
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(text("Say hi to your dot", 16., 22., 600., t.text))
                .child(text(
                    "Start with a message, voice call or phone.",
                    13.,
                    19.,
                    430.,
                    t.text_secondary,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .pt(px(2.))
                        .child(message)
                        .child(voice)
                        .child(phone),
                )
                .into_any_element(),
        )
    }

    fn call_card(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let now = self.elapsed(cx);
        let progress = self.call_fade.value(now);
        let animating = self.call_fade.is_animating(now);
        if animating {
            window.request_animation_frame();
        }
        if !self.call_open && !animating && progress <= 0.001 {
            self.call = None;
            return None;
        }
        let call = self.call.as_ref()?;
        let t = cx.theme().clone();
        let mic_label = if self.mic_muted {
            "Unmute microphone"
        } else {
            "Mute microphone"
        };
        let output_label = if self.output_muted {
            "Unmute audio"
        } else {
            "Mute audio"
        };
        let end_label = if call.live { "End call" } else { "Dismiss" };
        let mic = self.pill_button("dots-call-mic", mic_label, window, cx, |this, _, cx| {
            this.mic_muted = !this.mic_muted;
            cx.emit(ToggleMic);
            cx.notify();
        });
        let output = self.pill_button(
            "dots-call-output",
            output_label,
            window,
            cx,
            |this, _, cx| {
                this.output_muted = !this.output_muted;
                cx.emit(ToggleOutput);
                cx.notify();
            },
        );
        let end = self.pill_button("dots-call-end", end_label, window, cx, |this, _, cx| {
            this.set_call(None, cx);
            cx.emit(EndVoice);
        });
        let status = call.status.clone();
        let live = call.live;
        let lines: Vec<gpui::AnyElement> = call
            .lines
            .iter()
            .map(|line| match line {
                VoiceLine::Speech { user, text: line } => {
                    let who = if *user { "You" } else { "Dot" };
                    text(format!("{who}: {line}"), 13., 19., 430., t.text).into_any_element()
                }
                VoiceLine::Task { title, body } => div()
                    .flex()
                    .flex_col()
                    .child(text(title.clone(), 13., 18., 500., t.text_secondary))
                    .child(text(body.clone(), 13., 19., 430., t.text).whitespace_normal())
                    .into_any_element(),
            })
            .collect();
        Some(
            div()
                .id("dots-call-card")
                .debug_selector(|| "dots-call-card".into())
                .w_full()
                .p(px(14.))
                .rounded(px(18.))
                .border_1()
                .border_color(t.border)
                .bg(t.text_alpha_10)
                .opacity(progress)
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .flex_wrap()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(text(status, 14., 20., 500., t.text)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .flex_wrap()
                                .when(live, |row| row.child(mic).child(output))
                                .child(end),
                        ),
                )
                .when(!lines.is_empty(), |card| {
                    card.child(div().flex().flex_col().gap(px(6.)).children(lines))
                })
                .into_any_element(),
        )
    }

    fn message_row(
        &self,
        message: &Message,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let t = cx.theme().clone();
        let now = self.elapsed(cx);
        let opacity = match self.message_fades.get(&message.id) {
            Some(fade) => {
                if fade.is_animating(now) {
                    window.request_animation_frame();
                }
                fade.value(now)
            }
            None => 1.0,
        };
        let selector = format!("dots-msg-{}", message.id);
        let dom_id = selector.clone();
        let bubble = div()
            .id(dom_id)
            .debug_selector(move || selector.clone())
            .max_w(px(540.))
            .px(px(16.))
            .py(px(10.))
            .rounded(px(18.))
            .border_1()
            .border_color(t.border_subtle)
            .opacity(opacity)
            .child(text(message.text.clone(), 14., 21., 430., t.text).whitespace_normal());
        if message.own {
            div()
                .w_full()
                .flex()
                .justify_end()
                .child(bubble.bg(t.text_alpha_10))
                .into_any_element()
        } else {
            div()
                .w_full()
                .flex()
                .justify_start()
                .child(bubble.bg(t.text_alpha_10))
                .into_any_element()
        }
    }
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let heading = self.heading(cx);
        let notice = self.notice_banner(window, cx);
        let call = self.call_card(window, cx);
        let onboarding = self.onboarding_card(window, cx);
        let (messages, ready, failed, loading) = match &self.load {
            Load::Loading => (Vec::new(), false, false, true),
            Load::Failed(_) => (Vec::new(), false, true, false),
            Load::Ready(conversation) => (conversation.messages.clone(), true, false, false),
        };
        let rows: Vec<gpui::AnyElement> = messages
            .iter()
            .map(|message| self.message_row(message, window, cx))
            .collect();
        let body: gpui::AnyElement = if loading {
            div()
                .id("dots-loading")
                .debug_selector(|| "dots-loading".into())
                .py(px(12.))
                .child(text(
                    "Loading your dot...",
                    14.,
                    20.,
                    430.,
                    t.text_secondary,
                ))
                .into_any_element()
        } else if failed {
            self.error(cx).into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(14.))
                .when_some(call, |column, call| column.child(call))
                .when_some(onboarding, |column, onboarding| column.child(onboarding))
                .when(!rows.is_empty(), |column| {
                    column.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .pt(px(4.))
                            .children(rows),
                    )
                })
                .into_any_element()
        };
        div()
            .id("dots-page")
            .debug_selector(|| "dots-page".into())
            .size_full()
            .bg(t.surface)
            .flex()
            .flex_col()
            .child(
                div()
                    .id("dots-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .justify_center()
                    .px(px(20.))
                    .child(
                        div()
                            .w_full()
                            .max_w(px(WIDTH))
                            .flex()
                            .flex_col()
                            .gap(px(18.))
                            .pt(px(18.))
                            .pb(px(12.))
                            .child(heading)
                            .when_some(notice, |column, notice| column.child(notice))
                            .child(body),
                    ),
            )
            .when(ready, |root| {
                root.child(
                    div()
                        .flex_none()
                        .w_full()
                        .px(px(20.))
                        .pb(px(16.))
                        .pt(px(8.))
                        .flex()
                        .justify_center()
                        .child(div().w_full().max_w(px(WIDTH)).child(self.composer.clone())),
                )
            })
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
    fn only_an_available_dot_is_capable() {
        let check = |tbo: Value| json!({"accounts": {"a1": {"account": {"tbo_config": tbo}}}});
        assert!(capable(&check(json!({"tbo_available": true})), "a1"));
        assert!(!capable(
            &check(json!({"tbo_available": false, "plan_eligible": true})),
            "a1"
        ));
        assert!(!capable(&check(json!({})), "a1"));
        assert!(!capable(&check(json!({"tbo_available": true})), "other"));
    }

    #[test]
    fn parse_primary_reads_selection_and_direct_shapes() {
        let selection = parse_primary(&json!({
            "selection": {
                "thread_id": "thread-1",
                "messaging_room_id": "room-1",
                "account_user_id": "user-1"
            },
            "dot_id": "dot-1"
        }))
        .unwrap();
        assert_eq!(selection.dot_id.as_deref(), Some("dot-1"));
        assert_eq!(selection.thread_id.as_deref(), Some("thread-1"));
        assert_eq!(selection.room_id.as_deref(), Some("room-1"));
        assert_eq!(selection.user_id.as_deref(), Some("user-1"));

        let direct = parse_primary(&json!({
            "id": "dot-2",
            "active_root_thread_id": "thread-2",
            "room_id": "room-2",
            "user_id": "user-2"
        }))
        .unwrap();
        assert_eq!(direct.dot_id.as_deref(), Some("dot-2"));
        assert_eq!(direct.thread_id.as_deref(), Some("thread-2"));
        assert_eq!(direct.room_id.as_deref(), Some("room-2"));
        assert_eq!(direct.user_id.as_deref(), Some("user-2"));

        let nested = parse_primary(&json!({"thread": {"id": "thread-3"}})).unwrap();
        assert_eq!(nested.thread_id.as_deref(), Some("thread-3"));

        assert!(parse_primary(&json!([])).is_err());
        assert!(parse_primary(&json!({})).is_err());
    }

    #[test]
    fn parse_room_id_reads_room_and_primary_shapes() {
        assert_eq!(parse_room_id(&json!({"id": "r1"})).as_deref(), Some("r1"));
        assert_eq!(
            parse_room_id(&json!({"room_id": "r2"})).as_deref(),
            Some("r2")
        );
        assert_eq!(
            parse_room_id(&json!({"room": {"id": "r3"}})).as_deref(),
            Some("r3")
        );
        assert_eq!(
            parse_room_id(&json!({"selection": {"messaging_room_id": "r4"}})).as_deref(),
            Some("r4")
        );
        assert_eq!(
            parse_room_id(&json!({"dm_room_id": "r5"})).as_deref(),
            Some("r5")
        );
        assert!(parse_room_id(&json!({"id": "  "})).is_none());
        assert_eq!(parse_room(&json!({"id": "r6"}), "requested").unwrap(), "r6");
        assert_eq!(parse_room(&json!({}), "requested").unwrap(), "requested");
        assert!(parse_room(&json!("no"), "requested").is_err());
    }

    #[test]
    fn parse_messages_marks_authors_filters_deleted_and_orders() {
        let body = json!({
            "items": [
                {
                    "id": "m3",
                    "created_at": "2026-12-28T10:00:03Z",
                    "role": "user",
                    "account_user_id": "user",
                    "request_id": "req-1",
                    "content": {"text": "Plan my week"}
                },
                {
                    "id": "m1",
                    "created_at": "2026-12-28T10:00:01Z",
                    "role": "user",
                    "account_user_id": "dot-user",
                    "content": {"parts": ["Hi", {"text": "there"}]}
                },
                {
                    "id": "m2",
                    "created_at": "2026-12-28T10:00:02Z",
                    "role": "assistant",
                    "account_user_id": "user",
                    "content": "Assistant reply"
                },
                {
                    "id": "m-deleted",
                    "created_at": "2026-12-28T10:00:00Z",
                    "account_user_id": "user",
                    "deleted_at": "2026-12-28T10:01:00Z",
                    "content": {"text": "gone"}
                },
                {
                    "id": "m-empty",
                    "created_at": "2026-12-28T10:00:00Z",
                    "content": {"text": "   "}
                }
            ]
        });
        let messages = parse_messages(&body, "user").unwrap();
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0].id, "m1");
        assert_eq!(messages[0].text, "Hi\nthere");
        assert!(!messages[0].own);
        assert_eq!(messages[1].id, "m2");
        assert!(!messages[1].own);
        assert_eq!(messages[2].id, "m3");
        assert!(messages[2].own);
        assert_eq!(messages[2].request_id.as_deref(), Some("req-1"));
        assert!(parse_messages(&json!({}), "user").is_err());
    }
}
