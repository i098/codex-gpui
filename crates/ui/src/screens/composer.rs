//! `composer` parity screen: Home with `Refactor src/math.py` typed and the model picker
//! open.

use crate::{
    composer::{Composer, EnabledEfforts},
    fixture,
};
use bridge::types::{ConfigReadResponse, ModelListResponse};
use gpui::{AnyView, App, AppContext as _, Context, Entity, Window};
use theme::ActiveTheme as _;

/// A composer with the fixture's `model/list` and `config/read` (GPT-6 Astra, Light) and its
/// signed-in ChatGPT account.
pub fn fixture_composer(
    window: &mut Window,
    cx: &mut App,
    new: fn(&mut Window, &mut Context<Composer>) -> Composer,
) -> Entity<Composer> {
    let models: ModelListResponse = fixture::response("readback.jsonl", "model/list", 0);
    let config: ConfigReadResponse = fixture::response("readback.jsonl", "config/read", 0);
    cx.set_global(EnabledEfforts {
        setting: None,
        chatgpt: true,
    });
    cx.new(|cx| {
        let mut composer = new(window, cx);
        composer.set_models(&models.data, &config.config, cx);
        composer
    })
}

/// The thread view's bottom-docked composer (`Work with Codex`) with the fixture models.
pub fn thread_composer(window: &mut Window, cx: &mut App) -> Entity<Composer> {
    fixture_composer(window, cx, Composer::thread)
}

pub fn build(window: &mut Window, cx: &mut App) -> AnyView {
    let main = cx.new(|cx| super::home::HomeMain::new(window, cx));
    let composer = main.read(cx).composer.clone();
    composer.update(cx, |c, cx| c.set_text("Refactor src/math.py", cx));
    // Open after the first (closed) frame: the open trigger keeps its closed width.
    window.defer(cx, move |window, cx| {
        composer.update(cx, |c, cx| c.open_model_picker(window, cx))
    });
    super::home::shell(main.into(), cx)
}

pub fn build_rest(window: &mut Window, cx: &mut App) -> AnyView {
    super::home::build(window, cx)
}

pub fn build_typed(window: &mut Window, cx: &mut App) -> AnyView {
    let main = cx.new(|cx| super::home::HomeMain::new(window, cx));
    let composer = main.read(cx).composer.clone();
    composer.update(cx, |c, cx| c.set_text("Refactor src/math.py", cx));
    super::home::shell(main.into(), cx)
}

pub fn build_screenshot(window: &mut Window, cx: &mut App) -> AnyView {
    use super::sidebar::{EXPLAIN_THREAD, GREETING_THREAD, SUBTRACT_THREAD, fixture_sidebar};
    let main = cx.new(|cx| super::home::HomeMain::new(window, cx));
    let composer = main.read(cx).composer.clone();
    composer.update(cx, |c, cx| c.set_text("Refactor src/math.py", cx));
    let recording: serde_json::Value =
        serde_json::from_str(include_str!("../../../../refs/interactions/s017.json"))
            .expect("s017 recording");
    let png: Vec<u8> =
        serde_json::from_value(recording["steps"][1]["clipboard"]["pngBytes"].clone())
            .expect("s017 image");
    composer.update(cx, |c, cx| c.attach_png(png, cx));
    let dark_large = cx.theme().appearance == theme::Appearance::Dark
        && window.viewport_size().width >= gpui::px(1440.);
    let (order, unread) = if dark_large {
        (
            &[GREETING_THREAD, SUBTRACT_THREAD, EXPLAIN_THREAD][..],
            false,
        )
    } else {
        (
            &[EXPLAIN_THREAD, GREETING_THREAD, SUBTRACT_THREAD][..],
            true,
        )
    };
    let sidebar = fixture_sidebar(cx, order, None);
    if unread {
        sidebar.update(cx, |sidebar, cx| sidebar.set_unread(EXPLAIN_THREAD, cx));
    }
    cx.new(|_| crate::Shell::new(sidebar.into(), main.into()))
        .into()
}
