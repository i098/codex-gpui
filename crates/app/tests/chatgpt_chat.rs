use crate::common;

use anyhow::{Result, bail};
use common::{Fx, mode_key};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use ui::screens::chatgpt_chat::{Load, Role};

struct ChatGptBackendHost {
    requests: Mutex<Vec<(String, String, Option<String>)>>,
    fail_next_conversation: Mutex<bool>,
}

impl ChatGptBackendHost {
    fn new() -> Self {
        Self {
            requests: Mutex::new(Vec::new()),
            fail_next_conversation: Mutex::new(false),
        }
    }

    fn response(status: u16, body: &Value) -> Value {
        json!({"value": {"response": {"__response": {
            "status": status,
            "statusText": "",
            "headers": [["content-type", "application/json"]],
            "body": body.to_string(),
        }}}})
    }
}

impl app::host::Host for ChatGptBackendHost {
    fn fetch(&self, request: &app::host::Request) -> Result<Value> {
        let app::host::Request::Http(http) = request else {
            bail!("unexpected host request: {request:?}");
        };
        let method = http["method"].as_str().unwrap_or_default().to_owned();
        let url = http["url"].as_str().unwrap_or_default().to_owned();
        let body = http["body"].as_str().map(str::to_owned);
        self.requests
            .lock()
            .unwrap()
            .push((method.clone(), url.clone(), body));

        if method == "GET" && url.starts_with("/conversations?") {
            return Ok(Self::response(
                200,
                &json!({
                    "items": [
                        {"id": "c-1", "title": "Weekend trip ideas"},
                        {"id": "c-2", "title": "Explain Bayes theorem"}
                    ],
                    "total": 2,
                    "limit": 20,
                    "offset": 0
                }),
            ));
        }

        if method == "GET" && url == "/conversation/c-1" {
            let should_fail = {
                let mut fail = self.fail_next_conversation.lock().unwrap();
                std::mem::replace(&mut *fail, false)
            };
            if should_fail {
                return Ok(Self::response(500, &json!({"detail": "temporary failure"})));
            }
            return Ok(Self::response(
                200,
                &json!({
                    "title": "Weekend trip",
                    "current_node": "n2",
                    "mapping": {
                        "n1": {
                            "id": "n1",
                            "parent": null,
                            "message": {
                                "id": "m1",
                                "author": {"role": "user"},
                                "content": {"content_type": "text", "parts": ["Plan a 3-day trip to Lisbon"]}
                            }
                        },
                        "n2": {
                            "id": "n2",
                            "parent": "n1",
                            "message": {
                                "id": "m2",
                                "author": {"role": "assistant"},
                                "recipient": "all",
                                "content": {"content_type": "text", "parts": ["Day 1: Alfama and the castle\nDay 2: Belem"]}
                            }
                        }
                    }
                }),
            ));
        }

        if method == "POST" && url == "/conversation/c-1/branch" {
            return Ok(Self::response(
                200,
                &json!({"conversation_id": "c-branch-1"}),
            ));
        }

        if method == "GET" && url == "/conversation/c-branch-1" {
            return Ok(Self::response(
                200,
                &json!({
                    "title": "Weekend trip (branch)",
                    "current_node": "n2",
                    "mapping": {
                        "n1": {
                            "id": "n1",
                            "parent": null,
                            "message": {
                                "id": "m1",
                                "author": {"role": "user"},
                                "content": {"content_type": "text", "parts": ["Plan a 3-day trip to Lisbon"]}
                            }
                        },
                        "n2": {
                            "id": "n2",
                            "parent": "n1",
                            "message": {
                                "id": "m2",
                                "author": {"role": "assistant"},
                                "content": {"content_type": "text", "parts": ["Day 1: Alfama and the castle"]}
                            }
                        }
                    }
                }),
            ));
        }

        if method == "POST" && url == "/share/create" {
            return Ok(Self::response(
                200,
                &json!({"share_url": "https://chatgpt.com/share/share-abc"}),
            ));
        }

        if method == "GET" && url.starts_with("/gizmos/snorlax/sidebar") {
            return Ok(Self::response(
                200,
                &json!({
                    "items": [
                        {"gizmo": {"id": "g-p-1", "display": {"name": "Travel"}}}
                    ]
                }),
            ));
        }

        if method == "PATCH" && url == "/conversation/c-branch-1" {
            return Ok(Self::response(200, &json!({"success": true})));
        }

        bail!("unexpected host request: {method} {url}")
    }

    fn identity(&self) -> Option<app::host::Identity> {
        Some(app::host::Identity {
            account_id: "00000000-0000-4000-8000-000000000000".into(),
            user_id: "user-000000000000000000000000".into(),
            device_id: "device".into(),
        })
    }

    fn projects(&self) -> Result<Vec<ui::screens::sidebar::Project>> {
        Ok(Vec::new())
    }
}

#[test]
fn chatgpt_row_opens_native_page_with_branch_share_and_project_actions() -> Result<()> {
    let mut app = Fx::new()?;
    let host = Arc::new(ChatGptBackendHost::new());
    app.root
        .update(&mut app.cx, |root, cx| root.set_host(host.clone(), cx));

    app.keys(mode_key(1))?;
    app.wait("ChatGPT rows loaded", |app| {
        app.read(|root, cx| !root.sidebar().read(cx).chatgpt_chats().is_empty())
    })?;

    app.click_id("chatgpt-chat-c-1")?;
    app.wait("native ChatGPT page ready", |app| {
        app.read(|root, cx| {
            root.chatgpt_chat_page()
                .is_some_and(|p| matches!(p.read(cx).load, Load::Ready(_)))
        })
    })?;

    let (title, roles_and_texts) = app.read(|root, cx| {
        let page = root.chatgpt_chat_page().unwrap().read(cx);
        let Load::Ready(conv) = &page.load else {
            panic!("expected ready conversation");
        };
        let msgs: Vec<_> = conv
            .messages
            .iter()
            .map(|m| (m.role.clone(), m.text.clone()))
            .collect();
        (conv.title.clone(), msgs)
    });
    assert_eq!(title, "Weekend trip");
    assert_eq!(
        roles_and_texts,
        vec![
            (Role::User, "Plan a 3-day trip to Lisbon".to_owned()),
            (
                Role::Assistant,
                "Day 1: Alfama and the castle\nDay 2: Belem".to_owned()
            ),
        ]
    );
    assert!(app.cx.take_opened_url().is_none());

    app.click_id("chatgpt-branch")?;
    app.wait("branched conversation opened", |app| {
        app.read(|root, cx| {
            root.chatgpt_chat_page().is_some_and(|p| {
                let page = p.read(cx);
                page.conversation_id == "c-branch-1" && matches!(page.load, Load::Ready(_))
            })
        })
    })?;

    app.click_id("chatgpt-share")?;
    app.wait("share notice shown", |app| {
        app.read(|root, cx| {
            root.chatgpt_chat_page()
                .and_then(|p| p.read(cx).notice.as_ref().map(|n| n.text.clone()))
                .is_some_and(|t| t.contains("https://chatgpt.com/share/share-abc"))
        })
    })?;
    assert_eq!(
        app.cx
            .update(|cx| cx.read_from_clipboard())
            .and_then(|item| item.text()),
        Some("https://chatgpt.com/share/share-abc".to_owned())
    );

    app.click_id("chatgpt-project")?;
    app.wait("project list loaded", |app| {
        app.read(|root, cx| {
            root.chatgpt_chat_page()
                .is_some_and(|p| p.read(cx).projects_loaded)
        })
    })?;
    app.click_id("chatgpt-project-g-p-1")?;
    app.wait("project assigned", |app| {
        app.read(|root, cx| {
            root.chatgpt_chat_page()
                .and_then(|p| p.read(cx).conversation().and_then(|c| c.gizmo_id.clone()))
                .as_deref()
                == Some("g-p-1")
        })
    })?;

    let requests = host.requests.lock().unwrap().clone();
    assert!(
        requests
            .iter()
            .any(|(m, u, _)| m == "POST" && u == "/conversation/c-1/branch")
    );
    assert!(
        requests
            .iter()
            .any(|(m, u, _)| m == "POST" && u == "/share/create")
    );
    assert!(requests.iter().any(|(m, u, b)| m == "PATCH"
        && u == "/conversation/c-branch-1"
        && b.as_deref() == Some(r#"{"gizmo_id":"g-p-1"}"#)));
    Ok(())
}

#[test]
fn failed_chatgpt_conversation_load_shows_retry_and_recovers() -> Result<()> {
    let mut app = Fx::new()?;
    let host = Arc::new(ChatGptBackendHost::new());
    *host.fail_next_conversation.lock().unwrap() = true;
    app.root
        .update(&mut app.cx, |root, cx| root.set_host(host.clone(), cx));

    app.keys(mode_key(1))?;
    app.wait("ChatGPT rows loaded", |app| {
        app.read(|root, cx| !root.sidebar().read(cx).chatgpt_chats().is_empty())
    })?;

    app.click_id("chatgpt-chat-c-1")?;
    app.wait("error state shown", |app| {
        app.read(|root, cx| {
            root.chatgpt_chat_page()
                .is_some_and(|p| matches!(p.read(cx).load, Load::Failed(_)))
        })
    })?;

    app.click_id("chatgpt-retry")?;
    app.wait("recovered conversation ready", |app| {
        app.read(|root, cx| {
            root.chatgpt_chat_page()
                .is_some_and(|p| matches!(p.read(cx).load, Load::Ready(_)))
        })
    })?;
    Ok(())
}
