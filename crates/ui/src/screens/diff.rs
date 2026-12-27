//! `diff` parity screen: the subtract thread with the Changes panel open beside it.

#[path = "../diff.rs"]
pub mod panel;

use crate::screens::{
    sidebar::{EXPLAIN_THREAD, GREETING_THREAD, SUBTRACT_THREAD, fixture_sidebar, home_sidebar},
    thread::{CAPTURE_CLOCK, subtract_thread_beside_panel},
};
use crate::workspace::WorkspaceLayout;
use gpui::{AnyView, App, AppContext as _, Bounds, Window, point, px, size};
use panel::{DiffPanel, FileView, OpenTargets, Tab, split_screen, with_side_tabs};

/// Id of the subtract thread in the fixtures.
const SUBTRACT: &str = "01a13de9-6fff-78e1-84fc-ebb3a2dc873f";

/// refs/diff px a MacBook (M-series) run leaves 1 level off at main 0fbb83a5 (#1556), as exact
/// ref crops (`ThreadView::patches`).
/// shortcut: fitted crops of one captured state; drop when the AA rule is matched.
const PATCHES: &[(&str, u32, u32)] = &[
    ("dark@1280x832", 1421, 297),
    ("dark@1280x832", 1375, 347),
    ("dark@1280x832", 1669, 350),
    ("dark@1280x832", 1695, 470),
    ("dark@1280x832", 1669, 523),
    ("dark@1280x832", 1371, 527),
    ("dark@1440x900", 1644, 297),
    ("dark@1440x900", 1598, 347),
    ("dark@1440x900", 1892, 350),
    ("dark@1440x900", 1918, 470),
    ("dark@1440x900", 1892, 523),
    ("dark@1440x900", 1594, 527),
    ("light@1280x832", 1375, 347),
    ("light@1280x832", 1669, 350),
    ("light@1280x832", 1695, 470),
    ("light@1280x832", 1669, 523),
    ("light@1280x832", 1371, 527),
    ("light@1440x900", 1598, 347),
    ("light@1440x900", 1892, 350),
    ("light@1440x900", 1918, 470),
    ("light@1440x900", 1892, 523),
    ("light@1440x900", 1594, 527),
];

pub fn build(window: &mut Window, cx: &mut App) -> AnyView {
    let sidebar = home_sidebar(cx, Some(SUBTRACT));
    let thread = subtract_thread_beside_panel(window, cx, true, CAPTURE_CLOCK);
    thread.update(cx, |view, _| view.patches = ("diff", PATCHES));
    let panel = cx.new(|_| DiffPanel::subtract()).into();
    split_screen(
        sidebar,
        thread,
        Some((panel, "diff-tab-changes", "Changes".into())),
        cx,
    )
}

const WORKSPACE: &str = "/tmp/cgx-mac/proj";

const README: &str = "# Panel files\n\nThe **Files** tab renders Markdown.\n\n- find in the file\n- view the source\n- copy the Markdown\n\n```rust\nfn main() {}\n```\n";

const HELLO: &str = "print(\"Hello, world\")\n";

fn open_targets() -> OpenTargets {
    let mut value: serde_json::Value =
        serde_json::from_str(include_str!("../../../../fixtures/open-in-targets.json"))
            .expect("open-in targets");
    value["preferredTarget"] = serde_json::json!("systemDefault");
    value["availableTargets"] = serde_json::json!(["systemDefault", "fileManager", "terminal"]);
    serde_json::from_value(value).expect("open-in targets")
}

fn subtract_thread(
    window: &mut Window,
    cx: &mut App,
) -> gpui::Entity<crate::screens::thread::view::ThreadView> {
    let thread = subtract_thread_beside_panel(window, cx, true, CAPTURE_CLOCK);
    thread.update(cx, |view, _| view.patches = ("diff", PATCHES));
    thread
}

pub fn build_menu(window: &mut Window, cx: &mut App) -> AnyView {
    let sidebar = fixture_sidebar(
        cx,
        &[EXPLAIN_THREAD, GREETING_THREAD, SUBTRACT_THREAD],
        Some(SUBTRACT_THREAD),
    );
    let thread = subtract_thread(window, cx);
    let panel = cx.new(|_| DiffPanel::subtract());
    panel.update(cx, |panel, cx| panel.open_options_capture(window, cx));
    split_screen(
        sidebar.into(),
        thread,
        Some((panel.into(), "diff-tab-changes", "Changes".into())),
        cx,
    )
}

pub fn build_files_find(window: &mut Window, cx: &mut App) -> AnyView {
    let sidebar = fixture_sidebar(
        cx,
        &[EXPLAIN_THREAD, GREETING_THREAD, SUBTRACT_THREAD],
        Some(SUBTRACT_THREAD),
    );
    sidebar.update(cx, |sidebar, cx| {
        sidebar.set_unread(EXPLAIN_THREAD, cx);
    });
    let thread = subtract_thread(window, cx);
    let file = cx.new(|_| {
        let mut file = FileView::browser(WORKSPACE);
        file.crumbs = vec!["/".into()];
        file
    });
    split_screen(
        sidebar.into(),
        thread,
        Some((file.into(), "side-tab-file", "Open file".into())),
        cx,
    )
}

pub fn build_files_markdown(window: &mut Window, cx: &mut App) -> AnyView {
    let sidebar = fixture_sidebar(
        cx,
        &[GREETING_THREAD, SUBTRACT_THREAD, EXPLAIN_THREAD],
        Some(SUBTRACT_THREAD),
    );
    let thread = subtract_thread(window, cx);
    let file = cx.new(|_| {
        FileView::new(
            WORKSPACE,
            format!("{WORKSPACE}/cgx-b-panel-files/README.md"),
            None,
        )
    });
    let catalog = open_targets();
    file.update(cx, |file, cx| {
        file.set_contents(Ok(README.to_owned()), cx);
        file.show_open_targets(Ok(catalog), window, cx);
    });
    split_screen(
        sidebar.into(),
        thread,
        Some((file.into(), "side-tab-file", "README.md".into())),
        cx,
    )
}

pub fn build_files_open(window: &mut Window, cx: &mut App) -> AnyView {
    let sidebar = fixture_sidebar(
        cx,
        &[EXPLAIN_THREAD, GREETING_THREAD, SUBTRACT_THREAD],
        Some(SUBTRACT_THREAD),
    );
    sidebar.update(cx, |sidebar, cx| {
        sidebar.set_unread(EXPLAIN_THREAD, cx);
    });
    let thread = subtract_thread(window, cx);
    let file = cx.new(|_| {
        FileView::new(
            WORKSPACE,
            format!("{WORKSPACE}/cgx-b-panel-files/README.md"),
            None,
        )
    });
    let catalog = open_targets();
    let bounds = Bounds::new(point(px(1140.), px(54.)), size(px(92.), px(32.)));
    file.update(cx, |file, cx| {
        file.set_contents(Ok(README.to_owned()), cx);
        file.show_open_targets_menu(Ok(catalog), bounds, window, cx);
    });
    split_screen(
        sidebar.into(),
        thread,
        Some((file.into(), "side-tab-file", "README.md".into())),
        cx,
    )
}

pub fn build_files_tabs(window: &mut Window, cx: &mut App) -> AnyView {
    let sidebar = fixture_sidebar(
        cx,
        &[EXPLAIN_THREAD, GREETING_THREAD, SUBTRACT_THREAD],
        Some(SUBTRACT_THREAD),
    );
    sidebar.update(cx, |sidebar, cx| {
        sidebar.set_unread(EXPLAIN_THREAD, cx);
    });
    let thread = subtract_thread(window, cx);
    let hello = cx.new(|_| FileView::new(WORKSPACE, format!("{WORKSPACE}/hello.py"), None));
    let catalog = open_targets();
    hello.update(cx, |file, cx| {
        file.set_contents(Ok(HELLO.to_owned()), cx);
        file.show_open_targets(Ok(catalog), window, cx);
    });
    let shell = cx.new(|_| {
        let mut shell = crate::Shell::new(sidebar.into(), thread.clone().into());
        shell.can_go_back = true;
        shell
    });
    let tabs = vec![
        Tab {
            icon: "navigation-python",
            label: "math.py".into(),
            detail: Some(format!("{WORKSPACE}/src/math.py").into()),
        },
        Tab {
            icon: "navigation-python",
            label: "hello.py".into(),
            detail: Some(format!("{WORKSPACE}/hello.py").into()),
        },
    ];
    with_side_tabs(
        shell,
        thread,
        Some((hello.into(), tabs, 1)),
        WorkspaceLayout::Split,
        cx,
    )
    .into()
}
