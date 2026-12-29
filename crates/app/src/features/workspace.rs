use crate::*;
use ui::{ShowWorkspaceTabView, StepWorkspaceLayout};

pub(crate) fn default_workspace_layout(cx: &App) -> WorkspaceLayout {
    let full = cx
        .try_global::<host_settings::Settings>()
        .is_some_and(|settings| {
            settings.read_all().get("default-workspace-full-view")
                == Some(&serde_json::Value::Bool(true))
        });
    if full {
        WorkspaceLayout::Full
    } else {
        WorkspaceLayout::Split
    }
}

pub(super) fn actions(root: gpui::Div, cx: &mut Context<Root>) -> gpui::Div {
    root.on_action(cx.listener(|this, _: &ShowWorkspaceTabView, window, cx| {
        this.set_workspace_layout(this.workspace_layout.toggle_full(), window, cx);
    }))
    .on_action(cx.listener(|this, _: &StepWorkspaceLayout, window, cx| {
        this.set_workspace_layout(this.workspace_layout.step(false), window, cx);
    }))
}

impl Root {
    pub(crate) fn apply_default_workspace_layout(&mut self, cx: &App) {
        if !self.tabs.is_empty() {
            return;
        }
        let layout = default_workspace_layout(cx);
        if self.layout_before_narrow.is_some() {
            self.layout_before_narrow = Some(layout);
        } else {
            self.workspace_layout = layout;
        }
    }

    fn set_workspace_layout(
        &mut self,
        layout: WorkspaceLayout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.split.is_none() || self.tabs.is_empty() || self.dialog.is_some() {
            return;
        }
        let was_chat = self.workspace_layout == WorkspaceLayout::Chat;
        self.workspace_layout = layout;
        self.sync(window, cx);
        if layout == WorkspaceLayout::Split
            && !was_chat
            && let Some(split) = &self.split
        {
            window.focus(&split.focus_handle(cx), cx);
        }
    }
}
