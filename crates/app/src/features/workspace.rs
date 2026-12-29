use crate::*;
use ui::screens::new_tab::NewTabPage;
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

#[derive(Default)]
pub(crate) struct ParkedTabs {
    pub(crate) tabs: Vec<SidePanel>,
    closed: Vec<ClosedTab>,
    side: Option<SidePanel>,
    layout: WorkspaceLayout,
    before_narrow: Option<WorkspaceLayout>,
    new_tab: Option<Entity<NewTabPage>>,
}

impl ParkedTabs {
    pub(crate) fn fit(&mut self, narrow: bool) {
        fit_layout(&mut self.layout, &mut self.before_narrow, narrow);
    }
}

pub(crate) fn fit_layout(
    layout: &mut WorkspaceLayout,
    before_narrow: &mut Option<WorkspaceLayout>,
    narrow: bool,
) -> bool {
    if narrow {
        let hide = before_narrow.is_none() && *layout != WorkspaceLayout::Chat;
        if hide {
            *before_narrow = Some(std::mem::replace(layout, WorkspaceLayout::Chat));
        }
        return hide;
    }
    match before_narrow.take() {
        Some(before) if *layout == WorkspaceLayout::Chat => {
            *layout = before;
            true
        }
        _ => false,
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
    pub(crate) fn use_space_tabs(&mut self, space: bool) {
        if std::mem::replace(&mut self.space_tabs, space) == space {
            return;
        }
        let parked = &mut self.parked_tabs;
        std::mem::swap(&mut self.tabs, &mut parked.tabs);
        std::mem::swap(&mut self.closed_tabs, &mut parked.closed);
        std::mem::swap(&mut self.side, &mut parked.side);
        std::mem::swap(&mut self.workspace_layout, &mut parked.layout);
        std::mem::swap(&mut self.layout_before_narrow, &mut parked.before_narrow);
        std::mem::swap(&mut self.new_tab, &mut parked.new_tab);
    }

    pub(crate) fn chat_side(&self) -> Option<SidePanel> {
        if self.space_tabs {
            self.parked_tabs.side
        } else {
            self.side
        }
    }

    pub(crate) fn forget_pages(&mut self, cx: &mut Context<Self>) {
        let resync = self.space_tabs
            || !self.pages.is_empty() && matches!(self.state.route, Route::Thread(_));
        self.pages.clear();
        self.space_page = None;
        self.closed_tabs.retain(|(.., page)| page.is_none());
        self.parked_tabs.closed.retain(|(.., page)| page.is_none());
        if !resync {
            return;
        }
        let window = self.context_window;
        cx.spawn(async move |this, cx| {
            cx.update_window(window, |_, window, cx| {
                this.update(cx, |this, cx| this.sync(window, cx)).ok();
            })
            .ok();
        })
        .detach();
    }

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

    pub(crate) fn set_workspace_layout(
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
