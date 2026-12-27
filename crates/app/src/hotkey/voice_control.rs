use super::{Runtime, windows};
use crate::Route;
use gpui::{
    Animation, AnimationExt as _, App, AppContext as _, Context, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};
use std::time::{Duration, Instant};
use theme::ActiveTheme as _;

const BAR_COUNT: usize = 11;
const ENTER_MS: u64 = 180;
const EXIT_MS: u64 = 150;
const BASE_PROFILE: [f32; BAR_COUNT] = [
    0.22, 0.36, 0.56, 0.42, 0.88, 0.52, 0.96, 0.64, 0.48, 0.34, 0.24,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Idle,
    Starting,
    Live,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Snapshot {
    pub(crate) phase: Phase,
    pub(crate) detail: SharedString,
    pub(crate) thread_id: Option<String>,
    pub(crate) mic_muted: bool,
    pub(crate) output_muted: bool,
    pub(crate) elapsed_secs: u64,
    pub(crate) level: f32,
}

impl Snapshot {
    pub(crate) fn idle() -> Self {
        Self {
            phase: Phase::Idle,
            detail: "Open a conversation to start".into(),
            thread_id: None,
            mic_muted: false,
            output_muted: false,
            elapsed_secs: 0,
            level: 0.0,
        }
    }

    pub(crate) fn is_live(&self) -> bool {
        matches!(self.phase, Phase::Starting | Phase::Live)
    }
}

pub(crate) fn format_elapsed(seconds: u64) -> String {
    let mins = seconds / 60;
    let secs = seconds % 60;
    format!("{mins:02}:{secs:02}")
}

pub(crate) fn waveform_heights(
    level: f32,
    phase: f32,
    live: bool,
    muted: bool,
) -> [f32; BAR_COUNT] {
    let mut heights = [8.0; BAR_COUNT];
    if !live {
        for (index, slot) in heights.iter_mut().enumerate() {
            *slot = 6.0 + BASE_PROFILE[index] * 6.0;
        }
        return heights;
    }
    let energy = if muted {
        0.16
    } else {
        (0.28 + level.clamp(0.0, 1.0) * 0.72).clamp(0.28, 1.0)
    };
    for (index, slot) in heights.iter_mut().enumerate() {
        let wave = ((phase * 2.0 + index as f32 * 0.75).sin() * 0.5 + 0.5) * 0.35 + 0.65;
        let scaled = BASE_PROFILE[index] * energy * wave;
        *slot = (8.0 + scaled * 40.0).clamp(8.0, 48.0);
    }
    heights
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Transition {
    Entering,
    Open,
    Exiting,
}

pub(crate) struct View {
    snapshot: Snapshot,
    hotkey_label: Option<String>,
    transition: Transition,
    transition_seq: u64,
    phase_start: Instant,
    ticker: Option<gpui::Task<()>>,
}

impl View {
    pub(crate) fn new(
        snapshot: Snapshot,
        hotkey_label: Option<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            snapshot,
            hotkey_label,
            transition: Transition::Entering,
            transition_seq: 1,
            phase_start: Instant::now(),
            ticker: None,
        };
        view.start_ticker(cx);
        view
    }

    fn start_ticker(&mut self, cx: &mut Context<Self>) {
        if self.ticker.is_some() {
            return;
        }
        self.ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let keep_going = this.update(cx, |view, cx| {
                    if let Some(primary) = cx
                        .try_global::<Runtime>()
                        .and_then(|runtime| runtime.primary)
                    {
                        if let Ok(snapshot) =
                            primary.update(cx, |root, _, _| root.voice_control_snapshot())
                        {
                            view.snapshot = snapshot;
                        }
                    }
                    view.hotkey_label = super::voice_hotkey_label(cx);
                    if view.transition == Transition::Entering
                        && view.phase_start.elapsed() >= Duration::from_millis(ENTER_MS)
                    {
                        view.transition = Transition::Open;
                    }
                    cx.notify();
                    view.transition != Transition::Exiting
                });
                if !matches!(keep_going, Ok(true)) {
                    break;
                }
            }
        }));
    }

    pub(crate) fn apply_snapshot(
        &mut self,
        snapshot: Snapshot,
        hotkey_label: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.snapshot = snapshot;
        self.hotkey_label = hotkey_label;
        cx.notify();
    }

    pub(crate) fn begin_enter(&mut self, cx: &mut Context<Self>) {
        self.transition = Transition::Entering;
        self.transition_seq = self.transition_seq.wrapping_add(1);
        self.phase_start = Instant::now();
        self.start_ticker(cx);
        cx.notify();
    }

    pub(crate) fn begin_exit(&mut self, cx: &mut Context<Self>) {
        if self.transition == Transition::Exiting {
            return;
        }
        self.transition = Transition::Exiting;
        self.transition_seq = self.transition_seq.wrapping_add(1);
        self.phase_start = Instant::now();
        self.ticker = None;
        cx.notify();
        let seq = self.transition_seq;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(EXIT_MS))
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.transition == Transition::Exiting && view.transition_seq == seq {
                    if let Some(handle) = cx
                        .try_global::<Runtime>()
                        .and_then(|runtime| runtime.voice_control)
                    {
                        let _ = windows::show(handle.into(), windows::Presentation::Hidden, cx);
                    }
                    view.transition = Transition::Open;
                }
            });
        })
        .detach();
    }

    fn toggle_mic(&mut self, cx: &mut Context<Self>) {
        if let Some(primary) = cx
            .try_global::<Runtime>()
            .and_then(|runtime| runtime.primary)
        {
            let _ = primary.update(cx, |root, _, cx| root.toggle_voice_mic_mute(cx));
        }
    }

    fn toggle_output(&mut self, cx: &mut Context<Self>) {
        if let Some(primary) = cx
            .try_global::<Runtime>()
            .and_then(|runtime| runtime.primary)
        {
            let _ = primary.update(cx, |root, _, cx| root.toggle_voice_output_mute(cx));
        }
    }

    fn end_call(&mut self, cx: &mut Context<Self>) {
        if let Some(primary) = cx
            .try_global::<Runtime>()
            .and_then(|runtime| runtime.primary)
        {
            let _ = primary.update(cx, |root, _, cx| root.end_voice_chat(cx));
        }
        self.begin_exit(cx);
    }

    fn open_chat(&mut self, cx: &mut Context<Self>) {
        let thread_id = self.snapshot.thread_id.clone();
        if let Some(primary) = cx
            .try_global::<Runtime>()
            .and_then(|runtime| runtime.primary)
        {
            let _ = primary.update(cx, |root, window, cx| {
                if let Some(id) = thread_id {
                    root.navigate(Route::Thread(id), window, cx);
                }
            });
            let _ = windows::show(primary.into(), windows::Presentation::Foreground, cx);
        }
    }

    fn subtitle(&self) -> String {
        match (self.snapshot.phase, self.hotkey_label.as_deref()) {
            (Phase::Live, Some(key)) => format!("{} · {key} to end", self.snapshot.detail),
            _ => self.snapshot.detail.to_string(),
        }
    }

    fn status_button(
        &self,
        id: &'static str,
        label: &'static str,
        active: bool,
        danger: bool,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let t = cx.theme();
        let (bg, border, fg) = if danger {
            (t.text_error.opacity(0.14), t.text_error, t.text_error)
        } else if active {
            (t.background_accent, t.accent, t.accent)
        } else {
            (t.surface_elevated, t.border, t.text)
        };
        div()
            .id(id)
            .px(px(12.))
            .py(px(7.))
            .rounded(px(9.))
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(fg)
            .text_size(px(12.5))
            .font_weight(gpui::FontWeight::MEDIUM)
            .cursor_pointer()
            .hover(|style| style.opacity(0.9))
            .child(label)
    }
}

impl Render for View {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let live = self.snapshot.is_live();
        let accent = match self.snapshot.phase {
            Phase::Failed => t.text_error,
            Phase::Idle => t.text_secondary,
            Phase::Starting | Phase::Live => t.accent,
        };
        let elapsed_phase = self.phase_start.elapsed().as_secs_f32();
        let heights = waveform_heights(
            self.snapshot.level,
            elapsed_phase,
            live,
            self.snapshot.mic_muted,
        );
        let subtitle = self.subtitle();
        let timer = format_elapsed(self.snapshot.elapsed_secs);
        let mic_label = if self.snapshot.mic_muted {
            "Unmute mic"
        } else {
            "Mute mic"
        };
        let output_label = if self.snapshot.output_muted {
            "Unmute audio"
        } else {
            "Mute audio"
        };

        let card = div()
            .w_full()
            .h_full()
            .p(px(18.))
            .flex()
            .flex_col()
            .justify_between()
            .rounded(px(18.))
            .border_1()
            .border_color(t.border)
            .bg(t.surface)
            .text_color(t.text)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .w(px(30.))
                            .h(px(30.))
                            .rounded_full()
                            .border_2()
                            .border_color(accent)
                            .bg(t.background_accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(div().w(px(10.)).h(px(10.)).rounded_full().bg(accent)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(15.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Voice chat"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(t.text_secondary)
                                    .truncate()
                                    .child(subtitle),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.))
                    .child(div().h(px(52.)).flex().items_center().gap(px(7.)).children(
                        heights.into_iter().map(|height| {
                            div()
                                .w(px(5.))
                                .h(px(height))
                                .rounded_full()
                                .bg(accent)
                                .opacity(if self.snapshot.mic_muted && live {
                                    0.45
                                } else {
                                    1.0
                                })
                        }),
                    ))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(t.text_secondary)
                            .child(timer),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .pt(px(12.))
                    .border_t_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .child(
                                self.status_button(
                                    "voice-control-mute-mic",
                                    mic_label,
                                    self.snapshot.mic_muted,
                                    false,
                                    cx,
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_mic(cx))),
                            )
                            .child(
                                self.status_button(
                                    "voice-control-mute-audio",
                                    output_label,
                                    self.snapshot.output_muted,
                                    false,
                                    cx,
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_output(cx))),
                            )
                            .child(
                                self.status_button(
                                    "voice-control-end",
                                    if live { "End" } else { "Close" },
                                    false,
                                    live,
                                    cx,
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.end_call(cx))),
                            ),
                    )
                    .child(
                        div().flex().justify_center().child(
                            div()
                                .id("voice-control-open-chat")
                                .text_size(px(12.5))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(t.accent)
                                .cursor_pointer()
                                .hover(|style| style.underline())
                                .child("Open chat")
                                .on_click(cx.listener(|this, _, _, cx| this.open_chat(cx))),
                        ),
                    ),
            );

        let seq = self.transition_seq;
        match self.transition {
            Transition::Entering => card
                .with_animation(
                    ("voice-control-enter", seq),
                    Animation::new(Duration::from_millis(ENTER_MS)),
                    |element, delta| {
                        let eased = 1.0 - (1.0 - delta).powi(3);
                        element.opacity(eased).mt(px((1.0 - eased) * 12.0))
                    },
                )
                .into_any_element(),
            Transition::Exiting => card
                .with_animation(
                    ("voice-control-exit", seq),
                    Animation::new(Duration::from_millis(EXIT_MS)),
                    |element, delta| {
                        let eased = delta.powi(2);
                        element.opacity(1.0 - eased).mt(px(eased * 10.0))
                    },
                )
                .into_any_element(),
            Transition::Open => card.into_any_element(),
        }
    }
}

pub(super) fn open(cx: &mut App) {
    let Some(owner) = cx
        .try_global::<Runtime>()
        .and_then(|runtime| runtime.primary)
    else {
        return;
    };
    let snapshot = owner
        .update(cx, |root, _, _| root.voice_control_snapshot())
        .unwrap_or_else(|_| Snapshot::idle());
    let label = super::voice_hotkey_label(cx);
    let existing = cx
        .try_global::<Runtime>()
        .and_then(|runtime| runtime.voice_control);
    if let Some(handle) = existing {
        if handle
            .update(cx, |view, _, cx| {
                view.apply_snapshot(snapshot.clone(), label.clone(), cx);
                view.begin_enter(cx);
            })
            .is_ok()
        {
            let _ = windows::show(handle.into(), windows::Presentation::Foreground, cx);
            return;
        }
    }
    let mut spec = windows::Spec::new(windows::Kind::VoiceControl, "Voice chat");
    spec.owner = Some(owner.into());
    spec.presentation = windows::Presentation::Foreground;
    let opened = windows::open(spec, cx, |_, cx| {
        cx.new(|cx| View::new(snapshot, label, cx))
    });
    match opened {
        Ok(handle) => {
            cx.global_mut::<Runtime>().voice_control = Some(handle);
        }
        Err(error) => {
            eprintln!("codex-gpui: cannot open voice control window: {error:#}");
        }
    }
}

pub(super) fn toggle_from_hotkey(cx: &mut App) {
    let Some(owner) = cx
        .try_global::<Runtime>()
        .and_then(|runtime| runtime.primary)
    else {
        return;
    };
    let was_active = owner
        .update(cx, |root, _, _| root.voice_active())
        .unwrap_or(false);
    if was_active {
        let _ = owner.update(cx, |root, _, cx| root.end_voice_chat(cx));
        if let Some(handle) = cx
            .try_global::<Runtime>()
            .and_then(|runtime| runtime.voice_control)
        {
            let _ = handle.update(cx, |view, _, cx| view.begin_exit(cx));
        }
        return;
    }
    let _ = owner.update(cx, |root, _, cx| root.start_voice_chat(cx));
    open(cx);
}

pub(crate) fn sync(cx: &mut App) {
    let Some(primary) = cx
        .try_global::<Runtime>()
        .and_then(|runtime| runtime.primary)
    else {
        return;
    };
    let Some(handle) = cx
        .try_global::<Runtime>()
        .and_then(|runtime| runtime.voice_control)
    else {
        return;
    };
    let Ok(snapshot) = primary.update(cx, |root, _, _| root.voice_control_snapshot()) else {
        return;
    };
    let label = super::voice_hotkey_label(cx);
    let _ = handle.update(cx, |view, _, cx| {
        view.apply_snapshot(snapshot, label, cx);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_elapsed_time_with_leading_zeros() {
        assert_eq!(format_elapsed(0), "00:00");
        assert_eq!(format_elapsed(42), "00:42");
        assert_eq!(format_elapsed(125), "02:05");
        assert_eq!(format_elapsed(3601), "60:01");
    }

    #[test]
    fn waveform_bars_react_to_live_level_and_mute_state() {
        let idle = waveform_heights(0.9, 1.0, false, false);
        let muted = waveform_heights(0.9, 1.0, true, true);
        let loud = waveform_heights(0.9, 1.0, true, false);
        assert_eq!(idle.len(), BAR_COUNT);
        assert!(
            loud.iter().max_by(|a, b| a.total_cmp(b)).unwrap()
                > idle.iter().max_by(|a, b| a.total_cmp(b)).unwrap()
        );
        assert!(loud.iter().sum::<f32>() > muted.iter().sum::<f32>());
        assert!(loud.iter().all(|height| (8.0..=48.0).contains(height)));
    }
}
