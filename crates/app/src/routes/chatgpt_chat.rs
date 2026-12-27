use crate::chatgpt;
use crate::chatgpt_conversation;
use crate::host::{Host, Identity, Request};
use crate::*;
use std::sync::atomic::AtomicBool;
use ui::screens::chatgpt_chat::{
    self, AssignProject, Branch, Load, LoadProjects, Page, ProjectOption, Refresh, SendPrompt,
    Share,
};

fn encode_segment(raw: &str) -> String {
    url::form_urlencoded::byte_serialize(raw.as_bytes()).collect()
}

fn fetch_json(host: &dyn Host, request: &Request) -> Result<Value, String> {
    host.fetch(request)
        .and_then(|response| host::json_body(&response))
        .map_err(|error| error.to_string())
}

fn read_conversation(host: &dyn Host, id: &str) -> Result<chatgpt_chat::Conversation, String> {
    let identity = host.identity().ok_or_else(|| "not signed in".to_owned())?;
    let path = format!("/conversation/{}", encode_segment(id));
    let body = fetch_json(host, &chatgpt::web_request(&identity, "GET", &path, None))?;
    chatgpt_chat::parse_conversation(id, &body)
}

fn branch_conversation(
    host: &dyn Host,
    id: &str,
    message_id: Option<&str>,
) -> Result<String, String> {
    let identity = host.identity().ok_or_else(|| "not signed in".to_owned())?;
    let path = format!("/conversation/{}/branch", encode_segment(id));
    let payload = match message_id {
        Some(message_id) => json!({ "message_id": message_id }),
        None => json!({}),
    };
    let body = fetch_json(
        host,
        &chatgpt::web_request(&identity, "POST", &path, Some(payload.to_string())),
    )?;
    chatgpt_chat::parse_branch_id(&body)
}

fn share_conversation(
    host: &dyn Host,
    id: &str,
    current_node_id: Option<&str>,
) -> Result<String, String> {
    let identity = host.identity().ok_or_else(|| "not signed in".to_owned())?;
    let mut payload = json!({
        "conversation_id": id,
        "is_anonymous": true,
    });
    if let Some(node_id) = current_node_id {
        payload["current_node_id"] = node_id.into();
    }
    let body = fetch_json(
        host,
        &chatgpt::web_request(
            &identity,
            "POST",
            "/share/create",
            Some(payload.to_string()),
        ),
    )?;
    chatgpt_chat::parse_share_url(&body)
}

fn list_projects(host: &dyn Host) -> Result<Vec<ProjectOption>, String> {
    let identity = host.identity().ok_or_else(|| "not signed in".to_owned())?;
    let body = fetch_json(
        host,
        &chatgpt::web_request(
            &identity,
            "GET",
            "/gizmos/snorlax/sidebar?conversations_per_gizmo=0&owned_only=true",
            None,
        ),
    )?;
    Ok(chatgpt_chat::parse_projects(&body))
}

fn assign_project(host: &dyn Host, id: &str, gizmo_id: Option<&str>) -> Result<(), String> {
    let identity = host.identity().ok_or_else(|| "not signed in".to_owned())?;
    let path = format!("/conversation/{}", encode_segment(id));
    let payload = json!({ "gizmo_id": gizmo_id });
    host.fetch(&chatgpt::web_request(
        &identity,
        "PATCH",
        &path,
        Some(payload.to_string()),
    ))
    .map_err(|error| error.to_string())?;
    Ok(())
}

pub(super) fn page(
    root: &mut Root,
    id: String,
    window: &mut Window,
    cx: &mut Context<Root>,
) -> Entity<Shell> {
    let page = cx.new(|cx| Page::new(id, window, cx));
    cx.subscribe(&page, |this, page, _: &Refresh, cx| {
        this.load_chatgpt_chat(page, cx)
    })
    .detach();
    cx.subscribe_in(&page, window, |this, page, _: &Branch, window, cx| {
        this.branch_chatgpt_chat(page, window, cx)
    })
    .detach();
    cx.subscribe(&page, |this, page, _: &Share, cx| {
        this.share_chatgpt_chat(page, cx)
    })
    .detach();
    cx.subscribe(&page, |this, page, _: &LoadProjects, cx| {
        this.load_chatgpt_projects(page, cx)
    })
    .detach();
    cx.subscribe(&page, |this, page, assign: &AssignProject, cx| {
        this.assign_chatgpt_project(page, assign.0.clone(), cx)
    })
    .detach();
    cx.subscribe(&page, |this, page, send: &SendPrompt, cx| {
        this.send_chatgpt_chat_prompt(page, send.0.clone(), cx)
    })
    .detach();
    root.load_chatgpt_chat(page.clone(), cx);
    root.chatgpt_chat_page = Some(page.clone());
    chatgpt_chat::shell(page, root.sidebar.clone().into(), cx)
}

enum StreamUpdate {
    Reply(String),
    Done(Result<chatgpt_conversation::Turn, String>),
}

impl Root {
    pub(crate) fn load_chatgpt_chat(&self, page: Entity<Page>, cx: &mut Context<Self>) {
        let (generation, id) = page.update(cx, |page, cx| {
            page.generation += 1;
            page.load = Load::Loading;
            cx.notify();
            (page.generation, page.conversation_id.clone())
        });
        let host = self.host.clone();
        let read = cx.background_spawn(async move { read_conversation(host.as_ref(), &id) });
        cx.spawn(async move |_, cx| {
            let result = read.await;
            page.update(cx, |page, cx| {
                if page.generation == generation {
                    page.load = result.map_or_else(Load::Failed, Load::Ready);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn branch_chatgpt_chat(&self, page: Entity<Page>, window: &mut Window, cx: &mut Context<Self>) {
        let (id, node_id) = page.update(cx, |page, cx| {
            page.busy = true;
            cx.notify();
            (page.conversation_id.clone(), page.current_node())
        });
        let host = self.host.clone();
        let task = cx.background_spawn(async move {
            branch_conversation(host.as_ref(), &id, node_id.as_deref())
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                page.update(cx, |page, cx| {
                    page.busy = false;
                    cx.notify();
                });
                match result {
                    Ok(new_id) => {
                        this.load_chatgpt_chats(window, cx);
                        this.navigate(Route::ChatGptChat(new_id), window, cx);
                    }
                    Err(error) => {
                        page.update(cx, |page, cx| {
                            page.show_notice(format!("Couldn't branch chat: {error}"), true, cx);
                        });
                    }
                }
            });
        })
        .detach();
    }

    fn share_chatgpt_chat(&self, page: Entity<Page>, cx: &mut Context<Self>) {
        let (id, node_id) = page.update(cx, |page, cx| {
            page.busy = true;
            cx.notify();
            (page.conversation_id.clone(), page.current_node())
        });
        let host = self.host.clone();
        let task = cx.background_spawn(async move {
            share_conversation(host.as_ref(), &id, node_id.as_deref())
        });
        cx.spawn(async move |_, cx| {
            let result = task.await;
            let _ = page.update(cx, |page, cx| {
                page.busy = false;
                match result {
                    Ok(url) => {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.clone()));
                        page.show_notice(format!("Copied share link: {url}"), false, cx);
                    }
                    Err(error) => {
                        page.show_notice(format!("Couldn't share chat: {error}"), true, cx);
                    }
                }
            });
        })
        .detach();
    }

    fn load_chatgpt_projects(&self, page: Entity<Page>, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let task = cx.background_spawn(async move { list_projects(host.as_ref()) });
        cx.spawn(async move |_, cx| {
            let result = task.await;
            let _ = page.update(cx, |page, cx| match result {
                Ok(projects) => page.set_projects(projects, cx),
                Err(error) => {
                    page.set_projects(Vec::new(), cx);
                    page.show_notice(format!("Couldn't load projects: {error}"), true, cx);
                }
            });
        })
        .detach();
    }

    fn assign_chatgpt_project(
        &self,
        page: Entity<Page>,
        gizmo_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let id = page.read(cx).conversation_id.clone();
        let host = self.host.clone();
        let next_gizmo = gizmo_id.clone();
        let task = cx.background_spawn(async move {
            assign_project(host.as_ref(), &id, next_gizmo.as_deref())
        });
        cx.spawn(async move |_, cx| {
            let result = task.await;
            let _ = page.update(cx, |page, cx| match result {
                Ok(()) => {
                    let message = if gizmo_id.is_some() {
                        "Moved chat to project"
                    } else {
                        "Removed chat from project"
                    };
                    page.set_project_id(gizmo_id, cx);
                    page.show_notice(message, false, cx);
                }
                Err(error) => {
                    page.show_notice(format!("Couldn't update project: {error}"), true, cx);
                }
            });
        })
        .detach();
    }

    fn send_chatgpt_chat_prompt(
        &self,
        page: Entity<Page>,
        submission: ui::composer::Submission,
        cx: &mut Context<Self>,
    ) {
        let Some(identity): Option<Identity> = self.host.identity() else {
            page.update(cx, |page, cx| {
                page.show_notice("Sign in to send a message", true, cx);
            });
            return;
        };
        let work = ui::screens::sidebar::MODES[self.sidebar.read(cx).mode()] == "Work";
        let (id, parent_id) = {
            let p = page.read(cx);
            (p.conversation_id.clone(), p.current_node())
        };
        let previous = chatgpt_conversation::Turn {
            conversation_id: Some(id),
            message_id: parent_id,
            work,
            ..Default::default()
        };
        let reply_id = format!("reply:{}", crate::uuid_v4());
        page.update(cx, |page, cx| {
            page.begin_user_message(&submission.text, reply_id, cx);
        });
        let host = self.host.clone();
        let (send, receive) = async_channel::unbounded();
        cx.background_spawn(async move {
            let result = chatgpt_conversation::send(
                host.as_ref(),
                &identity,
                &submission.text,
                (&submission.model, submission.effort.as_deref()),
                &previous,
                &AtomicBool::new(false),
                &mut |turn| {
                    let _ = send.send_blocking(StreamUpdate::Reply(turn.reply.clone()));
                },
            )
            .map_err(|error| error.to_string());
            let _ = send.send_blocking(StreamUpdate::Done(result));
        })
        .detach();
        cx.spawn(async move |_, cx| {
            while let Ok(update) = receive.recv().await {
                let finished = matches!(update, StreamUpdate::Done(_));
                let ok = page
                    .update(cx, |page, cx| match update {
                        StreamUpdate::Reply(reply) => page.update_streaming_reply(&reply, cx),
                        StreamUpdate::Done(Ok(done)) => {
                            page.finish_streaming_reply(done.message_id, &done.reply, cx);
                        }
                        StreamUpdate::Done(Err(error)) => {
                            page.finish_streaming_reply(None, "", cx);
                            page.show_notice(format!("Couldn't send message: {error}"), true, cx);
                        }
                    })
                    .is_ok();
                if !ok || finished {
                    break;
                }
            }
        })
        .detach();
    }
}
