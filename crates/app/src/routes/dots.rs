use crate::chatgpt;
use crate::host::{self, Host, Identity};
use crate::*;
use anyhow::Context as _;
use gpui::Div;
use std::time::Duration;
use ui::OpenDots;
use ui::screens::dots::{
    self, Capable, ConnectPhone, Conversation, EndVoice, Load, Message, Page, Profile, Refresh,
    SendPrompt, StartVoice, ToggleMic, ToggleOutput,
};

fn encode_segment(raw: &str) -> String {
    url::form_urlencoded::byte_serialize(raw.as_bytes()).collect()
}

fn send_json(
    host: &dyn Host,
    identity: &Identity,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Result<Value, String> {
    let request = chatgpt::web_request(identity, method, path, body.map(|value| value.to_string()));
    let response = host.fetch(&request).map_err(|error| error.to_string())?;
    let wire = host::response_wire(&response);
    let status = wire["status"].as_u64().unwrap_or(0);
    if matches!(status, 403 | 404 | 410) {
        return Err("This Dot is unavailable.".to_owned());
    }
    if status == 401 {
        return Err("Sign in to use your dot".to_owned());
    }
    if status == 204 {
        return Ok(Value::Null);
    }
    host::json_body(&response).map_err(|error| error.to_string())
}

fn fetch_messages(
    host: &dyn Host,
    identity: &Identity,
    room_id: &str,
    user_id: &str,
) -> Result<Vec<Message>, String> {
    let path = format!(
        "/messaging/rooms/{}/messages?limit=20",
        encode_segment(room_id)
    );
    let body = send_json(host, identity, "GET", &path, None)?;
    dots::parse_messages(&body, user_id)
}

fn fetch_messages_for(
    host: &dyn Host,
    room_id: &str,
    user_id: &str,
) -> Result<Vec<Message>, String> {
    let identity = host
        .identity()
        .ok_or_else(|| "Sign in to use your dot".to_owned())?;
    fetch_messages(host, &identity, room_id, user_id)
}

fn mark_read(host: &dyn Host, identity: &Identity, room_id: &str) {
    let path = format!("/messaging/rooms/{}/read", encode_segment(room_id));
    let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let _ = send_json(
        host,
        identity,
        "POST",
        &path,
        Some(json!({"last_read_at": at})),
    );
}

struct DotLoad {
    capable: Option<bool>,
    result: Result<Conversation, String>,
}

fn read_dot(host: &dyn Host) -> Result<DotLoad, String> {
    let identity = host
        .identity()
        .ok_or_else(|| "Your dot requires a ChatGPT account".to_owned())?;
    let accounts = usage::http(
        host,
        &identity,
        "GET",
        "/accounts/check/v4-2023-04-27",
        None,
    )
    .map_err(|error| error.to_string())?;
    if !dots::capable(&accounts, &identity.account_id) {
        return Ok(DotLoad {
            capable: Some(false),
            result: Err("Your dot is unavailable for this account".to_owned()),
        });
    }
    let loaded = (|| -> Result<Conversation, String> {
        let primary_body = send_json(host, &identity, "GET", "/tbo/primary", None)?;
        let primary = dots::parse_primary(&primary_body)?;
        let user_id = primary
            .user_id
            .clone()
            .unwrap_or_else(|| identity.user_id.clone());
        let dot_id = primary
            .dot_id
            .clone()
            .unwrap_or_else(|| "primary".to_owned());
        let room_id = match primary.room_id.clone() {
            Some(room_id) => room_id,
            None => {
                let dot = primary
                    .dot_id
                    .as_deref()
                    .ok_or_else(|| "Dot response did not include a room.".to_owned())?;
                let path = format!("/messaging/dots/{}/dm", encode_segment(dot));
                let body = send_json(host, &identity, "GET", &path, None)?;
                dots::parse_room_id(&body)
                    .or(primary.room_id)
                    .ok_or_else(|| "Dot response did not include a room.".to_owned())?
            }
        };
        let room_body = send_json(
            host,
            &identity,
            "GET",
            &format!("/messaging/rooms/{}", encode_segment(&room_id)),
            None,
        )?;
        let room_id = dots::parse_room(&room_body, &room_id)?;
        let messages_body = send_json(
            host,
            &identity,
            "GET",
            &format!(
                "/messaging/rooms/{}/messages?limit=20",
                encode_segment(&room_id)
            ),
            None,
        )?;
        let messages = dots::parse_messages(&messages_body, &user_id)?;
        mark_read(host, &identity, &room_id);
        Ok(Conversation {
            profile: Profile {
                dot_id,
                thread_id: primary.thread_id,
                room_id,
                user_id,
            },
            messages,
        })
    })();
    Ok(DotLoad {
        capable: Some(true),
        result: loaded,
    })
}

fn send_message(
    host: &dyn Host,
    identity: &Identity,
    room_id: &str,
    user_id: &str,
    request_id: &str,
    text: &str,
) -> Result<Vec<Message>, String> {
    let path = format!("/messaging/rooms/{}/messages", encode_segment(room_id));
    let payload = json!({
        "request_id": request_id,
        "content": { "text": text, "attachments": [] }
    });
    send_json(host, identity, "POST", &path, Some(payload))?;
    let messages = fetch_messages(host, identity, room_id, user_id)?;
    mark_read(host, identity, room_id);
    Ok(messages)
}

pub(super) fn actions(root: Div, cx: &mut Context<Root>) -> Div {
    root.on_action(
        cx.listener(|this, _: &OpenDots, window, cx| this.navigate(Route::Dots, window, cx)),
    )
}

pub(super) fn page(root: &mut Root, window: &mut Window, cx: &mut Context<Root>) -> Entity<Shell> {
    let page = cx.new(|cx| Page::new(window, cx));
    cx.subscribe(&page, |this, page, _: &Refresh, cx| {
        this.load_dots(page, cx)
    })
    .detach();
    cx.subscribe(&page, |this, page, send: &SendPrompt, cx| {
        this.send_dot_message(page, send.0.clone(), cx)
    })
    .detach();
    cx.subscribe(&page, |this, page, _: &StartVoice, cx| {
        this.start_dot_voice(page, cx)
    })
    .detach();
    cx.subscribe(&page, |this, _, _: &EndVoice, cx| this.end_voice_chat(cx))
        .detach();
    cx.subscribe(&page, |this, _, _: &ToggleMic, cx| {
        this.toggle_voice_mic_mute(cx)
    })
    .detach();
    cx.subscribe(&page, |this, _, _: &ToggleOutput, cx| {
        this.toggle_voice_output_mute(cx)
    })
    .detach();
    cx.subscribe_in(&page, window, |this, _, _: &ConnectPhone, window, cx| {
        this.navigate(Route::Mobile, window, cx)
    })
    .detach();
    root.dots_page = Some(page.clone());
    root.load_dots(page.clone(), cx);
    dots::shell(page, root.sidebar.clone().into(), cx)
}

fn capable(host: &dyn Host) -> Result<bool> {
    let identity = host
        .identity()
        .context("Your dot requires a ChatGPT account")?;
    let accounts = usage::http(
        host,
        &identity,
        "GET",
        "/accounts/check/v4-2023-04-27",
        None,
    )?;
    Ok(dots::capable(&accounts, &identity.account_id))
}

fn remember(capable: bool, cx: &mut App) {
    if cx
        .try_global::<Capable>()
        .is_none_or(|known| known.0 != capable)
    {
        cx.set_global(Capable(capable));
        cx.refresh_windows();
    }
}

impl Root {
    pub(crate) fn load_dots_capability(&self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let read = cx.background_spawn(async move { capable(host.as_ref()) });
        cx.spawn(async move |_, cx| {
            if let Ok(capable) = read.await {
                cx.update(|cx| remember(capable, cx));
            }
        })
        .detach();
    }

    fn load_dots(&self, page: Entity<Page>, cx: &mut Context<Self>) {
        let generation = page.update(cx, |page, cx| {
            page.begin_loading(cx);
            page.generation
        });
        let host = self.host.clone();
        let read_host = host.clone();
        let read = cx.background_spawn(async move { read_dot(read_host.as_ref()) });
        cx.spawn(async move |this, cx| {
            let result = read.await;
            let (capable, outcome) = match result {
                Ok(load) => (load.capable, load.result),
                Err(error) => (None, Err(error)),
            };
            if let Some(capable) = capable {
                cx.update(|cx| remember(capable, cx));
            }
            let mut ready = false;
            page.update(cx, |page, cx| {
                if page.generation != generation {
                    return;
                }
                match outcome {
                    Ok(conversation) => {
                        page.set_loaded(conversation, cx);
                        ready = true;
                    }
                    Err(error) => page.set_failed(error, cx),
                }
            });
            if ready {
                let _ = this.update(cx, |this, cx| {
                    this.sync_voice(cx);
                    this.poll_dots(page, generation, host, cx);
                });
            }
        })
        .detach();
    }

    fn poll_dots(
        &self,
        page: Entity<Page>,
        generation: u64,
        host: Arc<dyn Host>,
        cx: &mut Context<Self>,
    ) {
        let Some(conversation) = page.read(cx).conversation() else {
            return;
        };
        let room_id = conversation.profile.room_id.clone();
        let user_id = conversation.profile.user_id.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let active_root = this
                    .update(cx, |root, _| {
                        root.dots_page
                            .as_ref()
                            .is_some_and(|current| current == &page)
                    })
                    .unwrap_or(false);
                if !active_root {
                    break;
                }
                let active_page = page.update(cx, |page, _| {
                    page.generation == generation && matches!(page.load, Load::Ready(_))
                });
                if !active_page {
                    break;
                }
                let host = host.clone();
                let room = room_id.clone();
                let user = user_id.clone();
                let messages = cx
                    .background_spawn(
                        async move { fetch_messages_for(host.as_ref(), &room, &user) },
                    )
                    .await;
                if let Ok(messages) = messages {
                    let updated = page.update(cx, |page, cx| {
                        if page.generation == generation && matches!(page.load, Load::Ready(_)) {
                            page.set_messages(messages, cx);
                            true
                        } else {
                            false
                        }
                    });
                    if !updated {
                        break;
                    }
                }
            }
        })
        .detach();
    }

    fn send_dot_message(
        &self,
        page: Entity<Page>,
        submission: ui::composer::Submission,
        cx: &mut Context<Self>,
    ) {
        let text = submission.text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let Some(identity) = self.host.identity() else {
            page.update(cx, |page, cx| {
                page.show_notice("Sign in to send a message", true, cx);
            });
            return;
        };
        let (room_id, user_id) = {
            let Some(conversation) = page.read(cx).conversation() else {
                return;
            };
            (
                conversation.profile.room_id.clone(),
                conversation.profile.user_id.clone(),
            )
        };
        let request_id = crate::uuid_v4();
        let started = page.update(cx, |page, cx| page.begin_send(&request_id, &text, cx));
        if !started {
            return;
        }
        let host = self.host.clone();
        let req = request_id.clone();
        let task = cx.background_spawn(async move {
            send_message(host.as_ref(), &identity, &room_id, &user_id, &req, &text)
        });
        cx.spawn(async move |_, cx| {
            let result = task.await;
            page.update(cx, |page, cx| page.finish_send(&request_id, result, cx));
        })
        .detach();
    }

    fn start_dot_voice(&mut self, page: Entity<Page>, cx: &mut Context<Self>) {
        let Some(thread_id) = page.read(cx).thread_id() else {
            page.update(cx, |page, cx| {
                page.show_notice("Voice call is unavailable for this dot", true, cx);
            });
            return;
        };
        page.update(cx, |page, cx| page.hide_onboarding(cx));
        self.start_voice_chat_for(thread_id, cx);
    }
}
