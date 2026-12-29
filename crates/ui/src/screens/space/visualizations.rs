use super::SpacePage;
use crate::{motion, text};
use gpui::{
    Animation, AnimationExt, Context, Div, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
    rgb,
};
use theme::{ActiveTheme as _, Theme};

const SAVINGS_DEFAULT_RATE_PCT: u32 = 5;
const SAVINGS_DEFAULT_MONTHLY_DOLLARS: u32 = 500;
const SAVINGS_DEFAULT_YEARS: u32 = 6;
const SAVINGS_BAR_COUNT: usize = 5;

const SAVINGS_GREEN: u32 = 0x22c55e;
const SAVINGS_BLUE: u32 = 0x3b82f6;
const SUN_YELLOW: u32 = 0xfacc15;
const PLANET_BLUE: u32 = 0x3b82f6;
const KEY_WHITE: u32 = 0xf5f5f5;
const KEY_WHITE_ACTIVE: u32 = 0x93c5fd;
const KEY_BLACK: u32 = 0x171717;
const KEY_BLACK_ACTIVE: u32 = 0x3b82f6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Savings,
    Solar,
    Piano,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavingsState {
    pub annual_rate_pct: u32,
    pub monthly_dollars: u32,
    pub years: u32,
}

impl Default for SavingsState {
    fn default() -> Self {
        Self {
            annual_rate_pct: SAVINGS_DEFAULT_RATE_PCT,
            monthly_dollars: SAVINGS_DEFAULT_MONTHLY_DOLLARS,
            years: SAVINGS_DEFAULT_YEARS,
        }
    }
}

impl SavingsState {
    pub fn adjust_rate(&mut self, delta: i32) {
        self.annual_rate_pct = (self.annual_rate_pct as i32 + delta).clamp(0, 15) as u32;
    }

    pub fn adjust_monthly(&mut self, delta: i32) {
        self.monthly_dollars = (self.monthly_dollars as i32 + delta).clamp(100, 2000) as u32;
    }

    pub fn adjust_years(&mut self, delta: i32) {
        self.years = (self.years as i32 + delta).clamp(1, 30) as u32;
    }

    pub fn future_value(&self) -> f64 {
        savings_future_value(
            0.0,
            self.monthly_dollars as f64,
            self.annual_rate_pct as f64,
            self.years,
        )
    }

    pub fn bars(&self) -> Vec<f64> {
        savings_bars(
            0.0,
            self.monthly_dollars as f64,
            self.annual_rate_pct as f64,
            self.years,
            SAVINGS_BAR_COUNT,
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub savings: SavingsState,
    pub selected_planet: Option<usize>,
    pub active_key: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Planet {
    pub name: &'static str,
    pub distance_au: &'static str,
    pub orbit_period: &'static str,
    pub diameter_km: &'static str,
    pub size_px: f32,
    pub color: u32,
}

pub(super) const PLANETS: [Planet; 8] = [
    Planet {
        name: "Mercury",
        distance_au: "0.39 AU",
        orbit_period: "88 d",
        diameter_km: "4,879 km",
        size_px: 8.,
        color: 0x9ca3af,
    },
    Planet {
        name: "Venus",
        distance_au: "0.72 AU",
        orbit_period: "225 d",
        diameter_km: "12,104 km",
        size_px: 12.,
        color: 0xf59e0b,
    },
    Planet {
        name: "Earth",
        distance_au: "1.00 AU",
        orbit_period: "365 d",
        diameter_km: "12,742 km",
        size_px: 13.,
        color: PLANET_BLUE,
    },
    Planet {
        name: "Mars",
        distance_au: "1.52 AU",
        orbit_period: "687 d",
        diameter_km: "6,779 km",
        size_px: 10.,
        color: 0xef4444,
    },
    Planet {
        name: "Jupiter",
        distance_au: "5.20 AU",
        orbit_period: "12 yr",
        diameter_km: "139,820 km",
        size_px: 20.,
        color: 0xd97706,
    },
    Planet {
        name: "Saturn",
        distance_au: "9.58 AU",
        orbit_period: "29 yr",
        diameter_km: "116,460 km",
        size_px: 17.,
        color: 0xfbbf24,
    },
    Planet {
        name: "Uranus",
        distance_au: "19.20 AU",
        orbit_period: "84 yr",
        diameter_km: "50,724 km",
        size_px: 14.,
        color: 0x38bdf8,
    },
    Planet {
        name: "Neptune",
        distance_au: "30.05 AU",
        orbit_period: "165 yr",
        diameter_km: "49,244 km",
        size_px: 14.,
        color: 0x2563eb,
    },
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PianoKey {
    pub label: &'static str,
    pub freq_hz: &'static str,
    pub is_black: bool,
    pub white_slot: usize,
}

pub(super) const WHITE_KEYS: [PianoKey; 8] = [
    PianoKey {
        label: "C4",
        freq_hz: "261.6 Hz",
        is_black: false,
        white_slot: 0,
    },
    PianoKey {
        label: "D4",
        freq_hz: "293.7 Hz",
        is_black: false,
        white_slot: 1,
    },
    PianoKey {
        label: "E4",
        freq_hz: "329.6 Hz",
        is_black: false,
        white_slot: 2,
    },
    PianoKey {
        label: "F4",
        freq_hz: "349.2 Hz",
        is_black: false,
        white_slot: 3,
    },
    PianoKey {
        label: "G4",
        freq_hz: "392.0 Hz",
        is_black: false,
        white_slot: 4,
    },
    PianoKey {
        label: "A4",
        freq_hz: "440.0 Hz",
        is_black: false,
        white_slot: 5,
    },
    PianoKey {
        label: "B4",
        freq_hz: "493.9 Hz",
        is_black: false,
        white_slot: 6,
    },
    PianoKey {
        label: "C5",
        freq_hz: "523.3 Hz",
        is_black: false,
        white_slot: 7,
    },
];

pub(super) const BLACK_KEYS: [PianoKey; 5] = [
    PianoKey {
        label: "C#4",
        freq_hz: "277.2 Hz",
        is_black: true,
        white_slot: 0,
    },
    PianoKey {
        label: "D#4",
        freq_hz: "311.1 Hz",
        is_black: true,
        white_slot: 1,
    },
    PianoKey {
        label: "F#4",
        freq_hz: "370.0 Hz",
        is_black: true,
        white_slot: 3,
    },
    PianoKey {
        label: "G#4",
        freq_hz: "415.3 Hz",
        is_black: true,
        white_slot: 4,
    },
    PianoKey {
        label: "A#4",
        freq_hz: "466.2 Hz",
        is_black: true,
        white_slot: 5,
    },
];

pub(super) fn parse(markdown: &str) -> Option<Kind> {
    let trimmed = markdown.trim();
    let rest = trimmed.strip_prefix("![")?;
    let (_, after_alt) = rest.split_once("](")?;
    let url = after_alt.strip_suffix(')')?;
    let asset = url.strip_prefix("visualize:page-asset:")?;
    match asset {
        "welcome-savings-v1" => Some(Kind::Savings),
        "welcome-solar-v1" => Some(Kind::Solar),
        "welcome-piano-v1" => Some(Kind::Piano),
        _ => None,
    }
}

pub(super) fn savings_future_value(
    principal: f64,
    monthly: f64,
    annual_rate_pct: f64,
    years: u32,
) -> f64 {
    let principal = principal.max(0.0);
    let monthly = monthly.max(0.0);
    let rate = (annual_rate_pct.max(0.0) / 100.0) / 12.0;
    let months = years as f64 * 12.0;
    if rate == 0.0 || months == 0.0 {
        return principal + monthly * months;
    }
    let factor = (1.0 + rate).powf(months);
    principal * factor + monthly * ((factor - 1.0) / rate)
}

pub(super) fn savings_bars(
    principal: f64,
    monthly: f64,
    annual_rate_pct: f64,
    years: u32,
    count: usize,
) -> Vec<f64> {
    if count == 0 {
        return Vec::new();
    }
    let final_value = savings_future_value(principal, monthly, annual_rate_pct, years);
    if final_value <= 0.0 {
        return vec![0.12; count];
    }
    (1..=count)
        .map(|step| {
            let fraction = step as f64 / count as f64;
            let months = (years as f64 * 12.0) * fraction;
            let rate = (annual_rate_pct.max(0.0) / 100.0) / 12.0;
            let val = if rate == 0.0 || months == 0.0 {
                principal.max(0.0) + monthly.max(0.0) * months
            } else {
                let factor = (1.0 + rate).powf(months);
                principal.max(0.0) * factor + monthly.max(0.0) * ((factor - 1.0) / rate)
            };
            (val / final_value).clamp(0.12, 1.0)
        })
        .collect()
}

pub(super) fn format_dollars(amount: f64) -> String {
    let rounded = amount.round().max(0.0) as u64;
    let digits = rounded.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    out.push('$');
    for (idx, ch) in digits.chars().enumerate() {
        let remaining = digits.len() - idx;
        if idx > 0 && remaining.is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub(super) fn key_at(index: usize) -> Option<PianoKey> {
    if index < WHITE_KEYS.len() {
        Some(WHITE_KEYS[index])
    } else {
        BLACK_KEYS.get(index - WHITE_KEYS.len()).copied()
    }
}

pub(super) fn render(
    kind: Kind,
    state: &State,
    window: &mut Window,
    cx: &mut Context<SpacePage>,
) -> Div {
    match kind {
        Kind::Savings => render_savings(&state.savings, window, cx),
        Kind::Solar => render_solar(state.selected_planet, window, cx),
        Kind::Piano => render_piano(state.active_key, window, cx),
    }
}

fn card(t: &Theme, id: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .w_full()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(16.))
        .rounded(Theme::RADIUS_XL_BASE)
        .border_1()
        .border_color(t.border_subtle)
        .bg(t.surface_elevated)
}

fn chip_button(
    id: impl Into<SharedString>,
    label: &'static str,
    t: &Theme,
    cx: &mut Context<SpacePage>,
    on_press: impl Fn(&mut SpacePage, &mut Context<SpacePage>) + 'static,
) -> gpui::Stateful<Div> {
    let id = id.into();
    let selector = id.to_string();
    let hover_bg = t.ghost_hover;
    div()
        .id(id)
        .debug_selector(move || selector)
        .size(px(20.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .border_1()
        .border_color(t.border_subtle)
        .bg(t.surface)
        .text_size(px(12.))
        .text_color(t.text)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .on_click(cx.listener(move |page, _, _, cx| on_press(page, cx)))
        .child(label)
}

fn render_savings(
    savings: &SavingsState,
    _window: &mut Window,
    cx: &mut Context<SpacePage>,
) -> Div {
    let t = cx.theme().clone();
    let total = format_dollars(savings.future_value());
    let bars = savings.bars();
    let max_bar_h = 56.0_f32;
    let subtitle = format!(
        "{}% · ${} / mo · {} yr",
        savings.annual_rate_pct, savings.monthly_dollars, savings.years
    );

    let controls = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .child(chip_button("savings-rate-down", "-", &t, cx, |page, cx| {
            if let Some(doc) = page.document.as_mut() {
                doc.visualizations.savings.adjust_rate(-1);
                cx.notify();
            }
        }))
        .child(text(
            format!("{}%", savings.annual_rate_pct),
            11.,
            14.,
            500.,
            t.text_secondary,
        ))
        .child(chip_button("savings-rate-up", "+", &t, cx, |page, cx| {
            if let Some(doc) = page.document.as_mut() {
                doc.visualizations.savings.adjust_rate(1);
                cx.notify();
            }
        }))
        .child(chip_button(
            "savings-monthly-down",
            "-",
            &t,
            cx,
            |page, cx| {
                if let Some(doc) = page.document.as_mut() {
                    doc.visualizations.savings.adjust_monthly(-100);
                    cx.notify();
                }
            },
        ))
        .child(text(
            format!("${}", savings.monthly_dollars),
            11.,
            14.,
            500.,
            t.text_secondary,
        ))
        .child(chip_button(
            "savings-monthly-up",
            "+",
            &t,
            cx,
            |page, cx| {
                if let Some(doc) = page.document.as_mut() {
                    doc.visualizations.savings.adjust_monthly(100);
                    cx.notify();
                }
            },
        ))
        .child(chip_button(
            "savings-years-down",
            "-",
            &t,
            cx,
            |page, cx| {
                if let Some(doc) = page.document.as_mut() {
                    doc.visualizations.savings.adjust_years(-1);
                    cx.notify();
                }
            },
        ))
        .child(text(
            format!("{}y", savings.years),
            11.,
            14.,
            500.,
            t.text_secondary,
        ))
        .child(chip_button("savings-years-up", "+", &t, cx, |page, cx| {
            if let Some(doc) = page.document.as_mut() {
                doc.visualizations.savings.adjust_years(1);
                cx.notify();
            }
        }));

    let bars_row = div()
        .h(px(max_bar_h))
        .flex()
        .items_end()
        .gap(px(6.))
        .children(bars.into_iter().enumerate().map(|(i, ratio)| {
            let h = (ratio as f32 * max_bar_h).max(6.);
            let anim_id = SharedString::from(format!(
                "savings-bar-{i}-{}-{}-{}",
                savings.annual_rate_pct, savings.monthly_dollars, savings.years
            ));
            div()
                .w(px(14.))
                .rounded_t(px(4.))
                .bg(rgb(SAVINGS_BLUE))
                .with_animation(
                    anim_id,
                    Animation::new(motion::MODERATE).with_easing(motion::EASE_ENTER),
                    move |d, delta| d.h(px(h * (0.6 + 0.4 * delta))),
                )
        }));

    div().w_full().child(
        card(&t, "viz-savings")
            .child(text("Savings growth calculator", 14., 20., 600., t.text))
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(text(total, 24., 28., 700., rgb(SAVINGS_GREEN).into()))
                            .child(text(subtitle, 12., 16., 400., t.text_secondary)),
                    )
                    .child(bars_row),
            )
            .child(controls),
    )
}

fn render_solar(
    selected_planet: Option<usize>,
    _window: &mut Window,
    cx: &mut Context<SpacePage>,
) -> Div {
    let t = cx.theme().clone();
    let orbits = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.))
        .py(px(10.))
        .child(
            div()
                .flex_none()
                .size(px(26.))
                .rounded_full()
                .bg(rgb(SUN_YELLOW)),
        )
        .children(PLANETS.iter().enumerate().map(|(index, planet)| {
            let selected = selected_planet == Some(index);
            let ring_color = t.text;
            div()
                .id(SharedString::from(format!("solar-planet-{index}")))
                .debug_selector(move || format!("solar-planet-{index}"))
                .role(gpui::Role::Button)
                .aria_label(planet.name)
                .flex_none()
                .size(px(planet.size_px + 8.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .when(selected, |d| d.border_2().border_color(ring_color))
                .hover(|s| s.opacity(0.85))
                .on_click(cx.listener(move |page, _, _, cx| {
                    if let Some(doc) = page.document.as_mut() {
                        doc.visualizations.selected_planet =
                            if doc.visualizations.selected_planet == Some(index) {
                                None
                            } else {
                                Some(index)
                            };
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .size(px(planet.size_px))
                        .rounded_full()
                        .bg(rgb(planet.color)),
                )
        }));

    let detail = match selected_planet.and_then(|i| PLANETS.get(i)) {
        Some(planet) => {
            let summary = format!(
                "{} · {} · {} orbit · {}",
                planet.name, planet.distance_au, planet.orbit_period, planet.diameter_km
            );
            div()
                .text_size(px(12.))
                .text_color(t.text)
                .child(summary)
                .with_animation(
                    SharedString::from(format!("solar-detail-enter-{}", planet.name)),
                    Animation::new(motion::MODERATE).with_easing(motion::EASE_ENTER),
                    |d, delta| d.opacity(delta),
                )
                .into_any_element()
        }
        None => div()
            .text_size(px(12.))
            .text_color(t.text_secondary)
            .child("Click a planet to explore")
            .with_animation(
                "solar-detail-exit",
                Animation::new(motion::MODERATE).with_easing(motion::EASE_EXIT),
                |d, delta| d.opacity(0.35 + 0.65 * delta),
            )
            .into_any_element(),
    };

    div().w_full().child(
        card(&t, "viz-solar")
            .child(text("Solar system explorer", 14., 20., 600., t.text))
            .child(orbits)
            .child(div().h(px(18.)).flex().items_center().child(detail)),
    )
}

fn render_piano(
    active_key: Option<usize>,
    _window: &mut Window,
    cx: &mut Context<SpacePage>,
) -> Div {
    let t = cx.theme().clone();
    let badge = match active_key.and_then(key_at) {
        Some(key) => div()
            .px(px(8.))
            .py(px(2.))
            .rounded_full()
            .bg(rgb(SAVINGS_BLUE))
            .text_size(px(11.))
            .text_color(rgb(0xffffff))
            .child(format!("{} · {}", key.label, key.freq_hz))
            .with_animation(
                SharedString::from(format!("piano-note-enter-{}", key.label)),
                Animation::new(motion::BASIC).with_easing(motion::EASE_ENTER),
                |d, delta| d.opacity(delta),
            )
            .into_any_element(),
        None => div()
            .text_size(px(12.))
            .text_color(t.text_secondary)
            .child("8 keys")
            .with_animation(
                "piano-note-exit",
                Animation::new(motion::BASIC).with_easing(motion::EASE_EXIT),
                |d, delta| d.opacity(0.4 + 0.6 * delta),
            )
            .into_any_element(),
    };

    let keyboard = div()
        .relative()
        .w_full()
        .h(px(88.))
        .flex()
        .gap(px(4.))
        .children(WHITE_KEYS.iter().enumerate().map(|(index, key)| {
            let pressed = active_key == Some(index);
            div()
                .id(SharedString::from(format!("piano-white-{index}")))
                .debug_selector(move || format!("piano-white-{index}"))
                .role(gpui::Role::Button)
                .aria_label(key.label)
                .flex_1()
                .h_full()
                .rounded(px(6.))
                .bg(rgb(if pressed { KEY_WHITE_ACTIVE } else { KEY_WHITE }))
                .cursor_pointer()
                .flex()
                .items_end()
                .justify_center()
                .pb(px(6.))
                .hover(|s| s.opacity(0.9))
                .on_click(cx.listener(move |page, _, _, cx| {
                    if let Some(doc) = page.document.as_mut() {
                        doc.visualizations.active_key =
                            if doc.visualizations.active_key == Some(index) {
                                None
                            } else {
                                Some(index)
                            };
                        cx.notify();
                    }
                }))
                .child(text(key.label, 10., 12., 500., rgb(0x525252).into()))
        }))
        .children(BLACK_KEYS.iter().enumerate().map(|(offset, key)| {
            let index = WHITE_KEYS.len() + offset;
            let pressed = active_key == Some(index);
            let left_pct = ((key.white_slot as f32 + 0.68) / WHITE_KEYS.len() as f32) * 100.0;
            let width_pct = (0.64 / WHITE_KEYS.len() as f32) * 100.0;
            div()
                .id(SharedString::from(format!("piano-black-{offset}")))
                .debug_selector(move || format!("piano-black-{offset}"))
                .role(gpui::Role::Button)
                .aria_label(key.label)
                .absolute()
                .top_0()
                .left(gpui::relative(left_pct / 100.0))
                .w(gpui::relative(width_pct / 100.0))
                .h(px(52.))
                .rounded_b(px(5.))
                .bg(rgb(if pressed { KEY_BLACK_ACTIVE } else { KEY_BLACK }))
                .cursor_pointer()
                .hover(|s| s.opacity(0.9))
                .on_click(cx.listener(move |page, _, _, cx| {
                    if let Some(doc) = page.document.as_mut() {
                        doc.visualizations.active_key =
                            if doc.visualizations.active_key == Some(index) {
                                None
                            } else {
                                Some(index)
                            };
                        cx.notify();
                    }
                }))
        }));

    div().w_full().child(
        card(&t, "viz-piano")
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(text("Mini Piano", 14., 20., 600., t.text))
                    .child(badge),
            )
            .child(keyboard),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_recognizes_only_welcome_visualization_assets() {
        assert_eq!(
            parse("![Savings growth calculator](visualize:page-asset:welcome-savings-v1)"),
            Some(Kind::Savings)
        );
        assert_eq!(
            parse("![Solar system explorer](visualize:page-asset:welcome-solar-v1)"),
            Some(Kind::Solar)
        );
        assert_eq!(
            parse("![Mini Piano](visualize:page-asset:welcome-piano-v1)"),
            Some(Kind::Piano)
        );
        assert_eq!(parse("![Other](visualize:page-asset:unknown-v1)"), None);
        assert_eq!(parse("![Photo](https://example.com/a.png)"), None);
        assert_eq!(parse("Savings growth calculator"), None);
        assert_eq!(
            parse("Text ![Savings](visualize:page-asset:welcome-savings-v1)"),
            None
        );
    }

    #[test]
    fn savings_growth_is_bounded_and_monotonic_across_cases() {
        let mut seed: u64 = 0x5EED_1739;
        let mut next_u32 = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 32) as u32
        };
        for _ in 0..200 {
            let principal = (next_u32() % 50_000) as f64;
            let monthly = (next_u32() % 2_000) as f64;
            let rate = (next_u32() % 16) as f64;
            let years = (next_u32() % 30) + 1;
            let total = savings_future_value(principal, monthly, rate, years);
            let principal_only = principal + monthly * (years as f64 * 12.0);
            assert!(total.is_finite());
            assert!(total + 1e-6 >= principal_only);
            let bars = savings_bars(principal, monthly, rate, years, SAVINGS_BAR_COUNT);
            assert_eq!(bars.len(), SAVINGS_BAR_COUNT);
            for pair in bars.windows(2) {
                assert!(pair[0] <= pair[1] + 1e-9);
            }
            assert!((bars[SAVINGS_BAR_COUNT - 1] - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn savings_adjustments_clamp_and_format_dollars() {
        let mut state = SavingsState::default();
        assert_eq!(format_dollars(state.future_value()), "$41,882");
        state.adjust_rate(-100);
        assert_eq!(state.annual_rate_pct, 0);
        state.adjust_rate(100);
        assert_eq!(state.annual_rate_pct, 15);
        state.adjust_monthly(-5_000);
        assert_eq!(state.monthly_dollars, 100);
        state.adjust_monthly(5_000);
        assert_eq!(state.monthly_dollars, 2000);
        state.adjust_years(-50);
        assert_eq!(state.years, 1);
        state.adjust_years(50);
        assert_eq!(state.years, 30);
    }

    #[test]
    fn piano_keys_map_every_valid_index_without_panicking() {
        for idx in 0..(WHITE_KEYS.len() + BLACK_KEYS.len()) {
            let key = key_at(idx).expect("valid key index");
            assert!(!key.label.is_empty());
            assert!(key.freq_hz.ends_with(" Hz"));
        }
        assert_eq!(key_at(WHITE_KEYS.len() + BLACK_KEYS.len()), None);
        assert_eq!(key_at(999), None);
    }
}
