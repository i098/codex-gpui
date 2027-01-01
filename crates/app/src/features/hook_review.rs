//! The composer's `Review hooks` button and dialog (`ComposerHookReview`, `HookReviewDialog`).
//! `hooks/list` of the composer's folder runs when a chat opens and when it sends a turn; enabled,
//! unmanaged hooks whose `trustStatus` is `untrusted` or `modified` cannot run until approved.
//! Approval writes `hooks.state.<key>.trusted_hash` through the Settings > Hooks trust path.
use crate::*;
use std::cell::RefCell;
use std::collections::HashMap;
use ui::composer::ReviewHooks;
use ui::screens::settings::integrations::needs_review;

thread_local! {
    static HOOK_REVIEW_WATCHERS: RefCell<HashMap<gpui::EntityId, usize>> = RefCell::new(HashMap::new());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HookReviewTrigger {
    PromptApproval,
    RefreshOnly,
}

fn hook_run_requires_approval(run: &Value) -> bool {
    if !matches!(run["status"].as_str(), Some("failed" | "blocked")) {
        return false;
    }
    let matches_approval = |text: &str| {
        let lower = text.to_ascii_lowercase();
        lower.contains("hook approval required") || lower.contains("plugin contents changed")
    };
    run["statusMessage"].as_str().is_some_and(matches_approval)
        || run["entries"].as_array().is_some_and(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry["text"].as_str())
                .any(matches_approval)
        })
}

fn hook_review_trigger(event: &Event) -> Option<HookReviewTrigger> {
    let Event::Notification { method, params } = event else {
        return None;
    };
    match method.as_str() {
        "hook/completed" if hook_run_requires_approval(&params["run"]) => {
            Some(HookReviewTrigger::PromptApproval)
        }
        "hooks/changed" | "hooks/updated" | "hooks/trustChanged" | "plugins/changed"
        | "plugin/changed" | "config/updated" => Some(HookReviewTrigger::RefreshOnly),
        _ => None,
    }
}

pub(super) fn actions(root: gpui::Div, cx: &mut Context<Root>) -> gpui::Div {
    root.on_action(
        cx.listener(|this, _: &ReviewHooks, window, cx| this.open_hook_review(window, cx)),
    )
}

/// The hooks of `listed` (a `hooks/list` result) that `cwd`'s composer offers for review.
fn hooks_to_review(listed: &Value, cwd: &str) -> Vec<Value> {
    let mut hooks: Vec<Value> = Vec::new();
    for hook in listed["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry["cwd"] == cwd)
        .flat_map(|entry| entry["hooks"].as_array().into_iter().flatten())
        .filter(|hook| hook["enabled"] == true && hook["isManaged"] != true && needs_review(hook))
    {
        if !hooks.iter().any(|seen| seen["key"] == hook["key"]) {
            hooks.push(hook.clone());
        }
    }
    hooks
}

impl Root {
    pub(crate) fn ensure_hook_review_watcher(&self, cx: &mut Context<Self>) {
        if self.bridge.is_acp() {
            return;
        }
        let root_id = cx.entity_id();
        let bridge_ptr = Arc::as_ptr(&self.bridge) as usize;
        let already_watching = HOOK_REVIEW_WATCHERS.with(|watchers| {
            let mut watchers = watchers.borrow_mut();
            if watchers.get(&root_id) == Some(&bridge_ptr) {
                true
            } else {
                watchers.insert(root_id, bridge_ptr);
                false
            }
        });
        if already_watching {
            return;
        }
        let events = self.bridge.subscribe_async();
        cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let Some(trigger) = hook_review_trigger(&event) else {
                    continue;
                };
                let prompt = trigger == HookReviewTrigger::PromptApproval;
                let alive = this
                    .update(cx, |this, cx| {
                        if Arc::as_ptr(&this.bridge) as usize != bridge_ptr {
                            return false;
                        }
                        let cwd = if this.hook_review.0.is_empty() {
                            this.cwd.clone()
                        } else {
                            this.hook_review.0.clone()
                        };
                        if !cwd.is_empty() {
                            let composer = this.composer(cx);
                            this.refresh_hook_review_with_prompt(cwd, composer, prompt, cx);
                        }
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    break;
                }
            }
            HOOK_REVIEW_WATCHERS.with(|watchers| {
                let mut watchers = watchers.borrow_mut();
                if watchers.get(&root_id) == Some(&bridge_ptr) {
                    watchers.remove(&root_id);
                }
            });
        })
        .detach();
    }

    /// Lists `cwd`'s hooks and shows the composer's `Review hooks` button while any need approval.
    pub(crate) fn refresh_hook_review(
        &mut self,
        cwd: String,
        composer: Entity<ui::composer::Composer>,
        cx: &mut Context<Self>,
    ) {
        self.refresh_hook_review_with_prompt(cwd, composer, false, cx);
    }

    pub(crate) fn refresh_hook_review_with_prompt(
        &mut self,
        cwd: String,
        composer: Entity<ui::composer::Composer>,
        prompt: bool,
        cx: &mut Context<Self>,
    ) {
        if self.bridge.is_acp() {
            return;
        }
        self.ensure_hook_review_watcher(cx);
        let bridge = self.bridge.clone();
        let roots = json!({ "cwds": [cwd] });
        let list = cx
            .background_spawn(async move { bridge.request::<_, Value>("hooks/list", roots).await });
        cx.spawn(async move |this, cx| {
            let hooks = match list.await {
                Ok(listed) => hooks_to_review(&listed, &cwd),
                Err(error) => {
                    eprintln!("codex-gpui: hooks/list: {error:#}");
                    return;
                }
            };
            this.update(cx, |this, cx| {
                composer.update(cx, |composer, cx| {
                    composer.set_hooks_to_review(hooks.len(), cx)
                });
                if let Some(dialog) = this.dialog.clone()
                    && dialog.read(cx).kind() == DialogKind::HookReview
                {
                    let updated = hooks.clone();
                    dialog.update(cx, |dialog, cx| dialog.replace_hooks_to_review(updated, cx));
                }
                let should_prompt = prompt && !hooks.is_empty() && !this.has_dialog();
                this.hook_review = (cwd, hooks);
                if should_prompt {
                    let window = this.context_window;
                    cx.spawn(async move |this, cx| {
                        let _ = cx.update_window(window, |_, window, cx| {
                            this.update(cx, |this, cx| {
                                if !this.has_dialog() && !this.hook_review.1.is_empty() {
                                    this.open_hook_review(window, cx);
                                }
                            })
                        });
                    })
                    .detach();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The button opens the dialog on the hooks it counted.
    fn open_hook_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hooks = self.hook_review.1.clone();
        if hooks.is_empty() {
            return;
        }
        let dialog = cx.new(|cx| Dialog::hook_review(hooks, cx));
        self.show_dialog(dialog, window, cx);
        self.dialog_to_composer = true;
    }

    /// `Allow selected` or `Allow all`: trusts `hooks` (key, hash), then lists the folder again.
    pub(crate) fn trust_reviewed_hooks(
        &mut self,
        dialog: Entity<Dialog>,
        hooks: Vec<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bridge = self.bridge.clone();
        let cwd = self.hook_review.0.clone();
        let roots = vec![cwd.clone()];
        let trust = cx.background_spawn(async move {
            crate::settings_integrations::trust_hooks(&bridge, &hooks, &roots).await
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = trust.await;
            this.update_in(cx, |this, _, cx| {
                let error = result.err().map(|error| {
                    eprintln!("codex-gpui: trust hooks: {error:#}");
                    error.to_string() == settings_integrations::HOOKS_OVERRIDDEN
                });
                if this.dialog.as_ref() == Some(&dialog) {
                    dialog.update(cx, |dialog, cx| dialog.hook_review_finished(error, cx));
                }
                let composer = this.composer(cx);
                this.refresh_hook_review(cwd, composer, cx);
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_keeps_enabled_unmanaged_untrusted_hooks_of_the_folder_once() {
        let hook = |key: &str, trust: &str, enabled: bool, managed: bool| json!({"key": key, "trustStatus": trust, "enabled": enabled, "isManaged": managed});
        let listed = json!({"data": [
            {"cwd": "/p", "hooks": [
                hook("new", "untrusted", true, false),
                hook("changed", "modified", true, false),
                hook("trusted", "trusted", true, false),
                hook("off", "untrusted", false, false),
                hook("managed", "untrusted", true, true),
                hook("new", "untrusted", true, false),
            ]},
            {"cwd": "/other", "hooks": [hook("elsewhere", "untrusted", true, false)]},
        ]});
        let keys: Vec<_> = hooks_to_review(&listed, "/p")
            .iter()
            .map(|hook| hook["key"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(keys, ["new", "changed"]);
    }

    #[test]
    fn hook_review_trigger_detects_approval_required_failures_and_trust_changes() {
        let completed = |run: Value| Event::Notification {
            method: "hook/completed".into(),
            params: json!({"turnId": "t1", "run": run}),
        };
        assert_eq!(
            hook_review_trigger(&completed(json!({
                "status": "failed",
                "statusMessage": "plugin contents changed; hook approval required",
                "entries": []
            }))),
            Some(HookReviewTrigger::PromptApproval)
        );
        assert_eq!(
            hook_review_trigger(&completed(json!({
                "status": "blocked",
                "entries": [{"kind": "error", "text": "Plugin contents changed"}]
            }))),
            Some(HookReviewTrigger::PromptApproval)
        );
        assert_eq!(
            hook_review_trigger(&completed(json!({
                "status": "failed",
                "entries": [{"kind": "warning", "text": "Hook approval required"}]
            }))),
            Some(HookReviewTrigger::PromptApproval)
        );
        assert_eq!(
            hook_review_trigger(&completed(json!({
                "status": "failed",
                "statusMessage": "hook exited with code 127",
                "entries": []
            }))),
            None
        );
        assert_eq!(
            hook_review_trigger(&completed(json!({
                "status": "completed",
                "statusMessage": "plugin contents changed; hook approval required",
                "entries": []
            }))),
            None
        );
        assert_eq!(
            hook_review_trigger(&completed(json!({
                "status": "running",
                "statusMessage": "hook approval required",
                "entries": []
            }))),
            None
        );
        assert_eq!(
            hook_review_trigger(&Event::Notification {
                method: "hook/started".into(),
                params: json!({"turnId": "t1", "run": {"status": "failed", "statusMessage": "hook approval required"}}),
            }),
            None
        );
        for method in [
            "hooks/changed",
            "hooks/updated",
            "hooks/trustChanged",
            "plugins/changed",
            "plugin/changed",
            "config/updated",
        ] {
            assert_eq!(
                hook_review_trigger(&Event::Notification {
                    method: method.into(),
                    params: json!({}),
                }),
                Some(HookReviewTrigger::RefreshOnly),
                "{method}"
            );
        }
        assert_eq!(
            hook_review_trigger(&Event::Notification {
                method: "turn/completed".into(),
                params: json!({}),
            }),
            None
        );
    }
}
