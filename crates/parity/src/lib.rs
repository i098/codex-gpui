//! Pixel-parity harness: renders registered GPUI cases headless at the size of each
//! reference screenshot, diffs them against the ref and writes a JSON + HTML report.
//!
//! Gate (plan Choice 7): exact RGBA compare. Pixels outside text boxes must all match;
//! inside text boxes (spec.json `texts[].rect`, inflated 1 device px) at most
//! `MAX_TEXT_DIFF_RATIO` may differ.

pub mod manifest;

use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyView, AnyWindowHandle, App, AppContext, AssetSource, HeadlessAppContext, IntoElement,
    Render, Window, px, size,
};
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, fmt::Write as _, fs, path::Path, sync::Arc};

pub const DEFAULT_REFS_DIR: &str = "refs";
pub const MAX_TEXT_DIFF_RATIO: f64 = 0.005;

const CLUSTER_TILE: u32 = 16;
const MAX_DIFF_REGIONS: usize = 50;

/// Verdict mode for parity checks.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Strict macOS Metal pixel gate (`diff_px_outside_text == 0 && text_diff_ratio <= MAX_TEXT_DIFF_RATIO`).
    #[default]
    Gate,
    /// Stage 2 fast layout/text/state mode: still records full diff metrics and regions,
    /// failing only on render or dimension errors rather than rasterizer pixel deltas.
    Fast,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gate => "gate",
            Self::Fast => "fast",
        }
    }
}

/// One renderable app state, matched to `refs/<screen>/<theme>@<W>x<H>.png`.
pub struct Case {
    pub screen: &'static str,
    /// `"dark"` or `"light"`.
    pub theme: &'static str,
    pub build: fn(&mut Window, &mut App) -> AnyView,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct DiffRegion {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    /// `"outside_text"` or `"inside_text"`.
    pub kind: &'static str,
    pub pixels: u64,
}

#[derive(Serialize, Default, Debug)]
pub struct Counts {
    pub total_px: u64,
    pub diff_px_outside_text: u64,
    pub text_px: u64,
    pub diff_px_inside_text: u64,
    pub text_diff_ratio: f64,
    pub diff_px_tol2_outside_text: u64,
    pub max_channel_delta: u8,
}

#[derive(Serialize, Debug)]
pub struct Metrics {
    pub screen: String,
    pub theme: String,
    pub width: u32,
    pub height: u32,
    pub mode: Mode,
    #[serde(flatten)]
    pub counts: Counts,
    pub diff_regions: Vec<DiffRegion>,
    pub pass: bool,
    /// Image paths relative to the report dir.
    pub ref_png: String,
    pub port_png: String,
    pub diff_png: String,
}

#[derive(Deserialize)]
struct Spec {
    viewport: [f64; 3],
    texts: Vec<SpecText>,
}

#[derive(Deserialize)]
struct SpecText {
    rect: [f64; 4],
}

#[derive(Clone, Copy, Default)]
struct TileStats {
    count: u64,
    min_x: u32,
    min_y: u32,
    max_x: u32,
    max_y: u32,
}

impl TileStats {
    fn record(&mut self, x: u32, y: u32) {
        if self.count == 0 {
            self.min_x = x;
            self.min_y = y;
            self.max_x = x;
            self.max_y = y;
        } else {
            self.min_x = self.min_x.min(x);
            self.min_y = self.min_y.min(y);
            self.max_x = self.max_x.max(x);
            self.max_y = self.max_y.max(y);
        }
        self.count += 1;
    }

    fn merge(&mut self, other: Self) {
        if other.count == 0 {
            return;
        }
        if self.count == 0 {
            *self = other;
            return;
        }
        self.min_x = self.min_x.min(other.min_x);
        self.min_y = self.min_y.min(other.min_y);
        self.max_x = self.max_x.max(other.max_x);
        self.max_y = self.max_y.max(other.max_y);
        self.count += other.count;
    }
}

struct Root(AnyView);

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

fn headless(assets: Arc<dyn AssetSource>) -> HeadlessAppContext {
    let text_system = textsys::text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, assets, || {
        gpui_platform::current_headless_renderer()
    });
    cx.update(theme::load_fonts);
    cx
}

/// The original app's dark neutrals, before the intentionally darker app theme (PR 1481). The
/// dark references come from the original, so the gate compares with these values; the shipped
/// theme keeps the darker ones.
pub fn reference_dark() -> theme::Theme {
    let rgba = |c| gpui::rgba(c).into();
    theme::Theme {
        background_surface_under: rgba(0x141414ff),
        surface: rgba(0x181818ff),
        page_surface_layout: rgba(0x282828cc),
        sidebar_background: rgba(0x181818a6),
        surface_secondary: rgba(0x141414ff),
        ..theme::Theme::dark()
    }
}

fn render_in(cx: &mut HeadlessAppContext, case: &Case, w: u32, h: u32) -> Result<RgbaImage> {
    cx.update(|cx| {
        cx.set_global(match case.theme {
            "light" => theme::Theme::light(),
            _ => reference_dark(),
        })
    });
    let window = cx.open_window(size(px(w as f32), px(h as f32)), |window, cx| {
        let view = (case.build)(window, cx);
        cx.new(|_| Root(view))
    })?;
    cx.run_until_parked();
    let image = capture_frozen(cx, window.into())?;
    cx.update_window(window.into(), |_, window, _| window.remove_window())?;
    Ok(image)
}

/// Renders one case at `w` x `h` logical px (the headless window is 2x).
pub fn render(case: &Case, assets: Arc<dyn AssetSource>, w: u32, h: u32) -> Result<RgbaImage> {
    render_in(&mut headless(assets), case, w, h)
}

/// Captures the animation-finished reference state, then restores the live window.
pub fn capture_frozen(cx: &mut HeadlessAppContext, window: AnyWindowHandle) -> Result<RgbaImage> {
    use ui::screens::home::FinishedAnimation;

    let previous = cx.update(|cx| {
        let previous = cx.try_global::<FinishedAnimation>().copied();
        cx.set_global(FinishedAnimation(window));
        previous
    });
    let image = (|| {
        cx.update_window(window, |_, window, _| window.refresh())?;
        cx.test_window(window)
            .simulate_frame_request(gpui::RequestFrameOptions {
                require_presentation: true,
                ..Default::default()
            });
        cx.run_until_parked();
        cx.capture_screenshot(window)
    })();
    cx.update(|cx| {
        cx.remove_global::<FinishedAnimation>();
        if let Some(previous) = previous {
            cx.set_global(previous);
        }
    });
    let restored = cx.update_window(window, |_, window, _| window.refresh());
    if restored.is_ok() {
        cx.test_window(window)
            .simulate_frame_request(gpui::RequestFrameOptions {
                require_presentation: true,
                ..Default::default()
            });
    }
    cx.run_until_parked();
    image.and_then(|image| {
        restored?;
        Ok(image)
    })
}

/// `"<theme>@<W>x<H>.png"` -> `(W, H)`.
fn ref_size(file_name: &str, theme: &str) -> Option<(u32, u32)> {
    let (w, h) = file_name
        .strip_prefix(theme)?
        .strip_prefix('@')?
        .strip_suffix(".png")?
        .split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

fn text_mask(spec: &Spec, w: u32, h: u32) -> Vec<bool> {
    let dpr = spec.viewport[2];
    let mut mask = vec![false; (w * h) as usize];
    let clamp = |v: f64, max: u32| v.clamp(0., max as f64) as u32;
    for text in &spec.texts {
        let [x, y, tw, th] = text.rect;
        let (x0, x1) = (
            clamp((x * dpr).floor() - 1., w),
            clamp(((x + tw) * dpr).ceil() + 1., w),
        );
        let (y0, y1) = (
            clamp((y * dpr).floor() - 1., h),
            clamp(((y + th) * dpr).ceil() + 1., h),
        );
        for row in y0..y1 {
            mask[(row * w + x0) as usize..(row * w + x1) as usize].fill(true);
        }
    }
    mask
}

fn cluster_tiles(
    tiles: &[TileStats],
    cols: usize,
    rows: usize,
    kind: &'static str,
    out: &mut Vec<DiffRegion>,
) {
    let mut visited = vec![false; cols * rows];
    let mut queue = VecDeque::new();
    for ty in 0..rows {
        for tx in 0..cols {
            let start = ty * cols + tx;
            if visited[start] || tiles[start].count == 0 {
                continue;
            }
            visited[start] = true;
            queue.push_back((tx, ty));
            let mut merged = TileStats::default();
            while let Some((cx, cy)) = queue.pop_front() {
                merged.merge(tiles[cy * cols + cx]);
                let x0 = cx.saturating_sub(1);
                let y0 = cy.saturating_sub(1);
                let x1 = (cx + 1).min(cols - 1);
                let y1 = (cy + 1).min(rows - 1);
                for ny in y0..=y1 {
                    for nx in x0..=x1 {
                        let idx = ny * cols + nx;
                        if !visited[idx] && tiles[idx].count > 0 {
                            visited[idx] = true;
                            queue.push_back((nx, ny));
                        }
                    }
                }
            }
            out.push(DiffRegion {
                x: merged.min_x,
                y: merged.min_y,
                w: merged.max_x - merged.min_x + 1,
                h: merged.max_y - merged.min_y + 1,
                kind,
                pixels: merged.count,
            });
        }
    }
}

/// Evaluates pass/fail for the requested `Mode`.
pub fn evaluate_pass(counts: &Counts, mode: Mode) -> bool {
    match mode {
        Mode::Gate => {
            counts.diff_px_outside_text == 0 && counts.text_diff_ratio <= MAX_TEXT_DIFF_RATIO
        }
        Mode::Fast => true,
    }
}

/// Compares two equal-size images. Diff image: ref as 30% gray, differing pixels magenta
/// outside text boxes and yellow inside.
fn compare(
    reference: &RgbaImage,
    port: &RgbaImage,
    mask: &[bool],
) -> (Counts, Vec<DiffRegion>, RgbaImage) {
    let (w, h) = reference.dimensions();
    let cols = w.div_ceil(CLUSTER_TILE) as usize;
    let rows = h.div_ceil(CLUSTER_TILE) as usize;
    let mut outside_tiles = vec![TileStats::default(); cols * rows];
    let mut inside_tiles = vec![TileStats::default(); cols * rows];
    let mut c = Counts {
        total_px: u64::from(w) * u64::from(h),
        ..Counts::default()
    };
    let mut diff = RgbaImage::new(w, h);
    let pixels = reference.pixels().zip(port.pixels()).zip(mask);
    for (idx, (((r, p), &inside), d)) in pixels.zip(diff.pixels_mut()).enumerate() {
        c.text_px += u64::from(inside);
        // Exact byte compare; both-opaque pixels have equal alpha, so alpha only counts
        // when one side is translucent.
        let delta = (0..4).map(|i| r[i].abs_diff(p[i])).max().unwrap_or(0);
        c.max_channel_delta = c.max_channel_delta.max(delta);
        *d = if delta == 0 {
            let luma = 0.299 * f32::from(r[0]) + 0.587 * f32::from(r[1]) + 0.114 * f32::from(r[2]);
            let gray = (luma * 0.3).round() as u8;
            Rgba([gray, gray, gray, 255])
        } else {
            let x = (idx as u32) % w;
            let y = (idx as u32) / w;
            let tile_idx = (y / CLUSTER_TILE) as usize * cols + (x / CLUSTER_TILE) as usize;
            if inside {
                c.diff_px_inside_text += 1;
                inside_tiles[tile_idx].record(x, y);
                Rgba([255, 255, 0, 255])
            } else {
                c.diff_px_outside_text += 1;
                c.diff_px_tol2_outside_text += u64::from(delta > 2);
                outside_tiles[tile_idx].record(x, y);
                Rgba([255, 0, 255, 255])
            }
        };
    }
    if c.text_px > 0 {
        c.text_diff_ratio = c.diff_px_inside_text as f64 / c.text_px as f64;
    }
    let mut regions = Vec::new();
    cluster_tiles(&outside_tiles, cols, rows, "outside_text", &mut regions);
    cluster_tiles(&inside_tiles, cols, rows, "inside_text", &mut regions);
    regions.sort_by(|a, b| {
        b.pixels
            .cmp(&a.pixels)
            .then_with(|| a.y.cmp(&b.y))
            .then_with(|| a.x.cmp(&b.x))
            .then_with(|| a.kind.cmp(b.kind))
    });
    regions.truncate(MAX_DIFF_REGIONS);
    (c, regions, diff)
}

/// Renders every case against each matching ref under `refs` using `Mode::Gate` and writes
/// `<out>/<screen>/<theme>@<W>x<H>.{ref,port,diff}.png`, `report.json` and `report.html`.
pub fn run(
    cases: &[Case],
    assets: Arc<dyn AssetSource>,
    refs: &Path,
    out: &Path,
    screen: Option<&str>,
) -> Result<Vec<Metrics>> {
    run_with_mode(cases, assets, refs, out, screen, Mode::Gate)
}

/// Renders every case matching `screen` against each ref under `refs` with `mode`.
pub fn run_with_mode(
    cases: &[Case],
    assets: Arc<dyn AssetSource>,
    refs: &Path,
    out: &Path,
    screen: Option<&str>,
    mode: Mode,
) -> Result<Vec<Metrics>> {
    let selected: Option<Vec<String>> = screen.map(|s| vec![s.to_owned()]);
    run_screens_with_mode(cases, assets, refs, out, selected.as_deref(), mode)
}

/// Renders every case matching `screens` (or all if `None`) against each ref under `refs`.
pub fn run_screens_with_mode(
    cases: &[Case],
    assets: Arc<dyn AssetSource>,
    refs: &Path,
    out: &Path,
    screens: Option<&[String]>,
    mode: Mode,
) -> Result<Vec<Metrics>> {
    let mut cx = headless(assets);
    let mut report = Vec::new();
    for case in cases
        .iter()
        .filter(|c| screens.is_none_or(|list| list.iter().any(|s| s == c.screen)))
    {
        let dir = refs.join(case.screen);
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut sizes: Vec<_> = entries
            .filter_map(|e| ref_size(e.ok()?.file_name().to_str()?, case.theme))
            .collect();
        sizes.sort();
        for (w, h) in sizes {
            let port = render_in(&mut cx, case, w, h)?;
            report.push(diff_ref_with_mode(
                refs,
                out,
                case.screen,
                case.theme,
                &port,
                mode,
            )?);
        }
    }
    fs::create_dir_all(out)?;
    fs::write(
        out.join("report.json"),
        serde_json::to_string_pretty(&report)?,
    )?;
    fs::write(out.join("report.html"), html(&report))?;
    Ok(report)
}

/// Diffs `port` (2x device px) against `refs/<screen>/<theme>@<W>x<H>.png` using `Mode::Gate`.
pub fn diff_ref(
    refs: &Path,
    out: &Path,
    screen: &str,
    theme: &str,
    port: &RgbaImage,
) -> Result<Metrics> {
    diff_ref_with_mode(refs, out, screen, theme, port, Mode::Gate)
}

/// Diffs `port` (2x device px) against `refs/<screen>/<theme>@<W>x<H>.png`, where `W`x`H`
/// is half its size, and writes `<out>/<screen>/<theme>@<W>x<H>.{ref,port,diff}.png`.
pub fn diff_ref_with_mode(
    refs: &Path,
    out: &Path,
    screen: &str,
    theme: &str,
    port: &RgbaImage,
    mode: Mode,
) -> Result<Metrics> {
    let (w, h) = (port.width() / 2, port.height() / 2);
    let stem = format!("{screen}/{theme}@{w}x{h}");
    let ref_path = refs.join(format!("{stem}.png"));
    let reference = image::open(&ref_path)
        .with_context(|| format!("reading {}", ref_path.display()))?
        .into_rgba8();
    let spec_path = refs.join(format!("{stem}.spec.json"));
    let spec: Spec = serde_json::from_slice(
        &fs::read(&spec_path).with_context(|| format!("reading {}", spec_path.display()))?,
    )
    .with_context(|| format!("parsing {}", spec_path.display()))?;
    ensure!(
        port.dimensions() == reference.dimensions(),
        "{stem}: port renders {:?} px, ref is {:?} px",
        port.dimensions(),
        reference.dimensions()
    );
    let (rw, rh) = reference.dimensions();
    let (counts, diff_regions, diff) = compare(&reference, port, &text_mask(&spec, rw, rh));
    let pass = evaluate_pass(&counts, mode);
    let m = Metrics {
        screen: screen.into(),
        theme: theme.into(),
        width: w,
        height: h,
        mode,
        pass,
        counts,
        diff_regions,
        ref_png: format!("{stem}.ref.png"),
        port_png: format!("{stem}.port.png"),
        diff_png: format!("{stem}.diff.png"),
    };
    fs::create_dir_all(out.join(screen))?;
    fs::copy(&ref_path, out.join(&m.ref_png))?;
    port.save(out.join(&m.port_png))?;
    diff.save(out.join(&m.diff_png))?;
    println!(
        "{} {} {w}x{h} [{}] outside={} text={:.3}% regions={} {}",
        m.screen,
        m.theme,
        m.mode.as_str(),
        m.counts.diff_px_outside_text,
        m.counts.text_diff_ratio * 100.,
        m.diff_regions.len(),
        if m.pass { "PASS" } else { "FAIL" }
    );
    Ok(m)
}

fn html(report: &[Metrics]) -> String {
    let mut s = String::from(
        "<!doctype html><meta charset=utf-8><title>codex-gpui parity</title><style>\
         body{font:13px system-ui;background:#1b1b1b;color:#ddd;margin:16px}\
         td,th{padding:1px 10px 1px 0;text-align:left}.PASS{color:#4c4}.FAIL{color:#e55}\
         .imgs{display:flex;gap:8px}.imgs figure{flex:1;margin:0}img{width:100%}</style>\
         <h1>codex-gpui parity</h1>",
    );
    for m in report {
        let c = &m.counts;
        let verdict = if m.pass { "PASS" } else { "FAIL" };
        let _ = write!(
            s,
            "<section><h2>{} {} {}x{} [{}] <span class={verdict}>{verdict}</span></h2><table>\
             <tr><td>mode<td>{}\
             <tr><td>total_px<td>{}<tr><td>diff_px_outside_text (gate 0)<td>{}\
             <tr><td>text_px<td>{}<tr><td>diff_px_inside_text<td>{}\
             <tr><td>text_diff_ratio (gate &le; {MAX_TEXT_DIFF_RATIO})<td>{:.5}\
             <tr><td>diff_px_tol2_outside_text<td>{}<tr><td>max_channel_delta<td>{}\
             <tr><td>diff_regions<td>{}</table>",
            m.screen,
            m.theme,
            m.width,
            m.height,
            m.mode.as_str(),
            m.mode.as_str(),
            c.total_px,
            c.diff_px_outside_text,
            c.text_px,
            c.diff_px_inside_text,
            c.text_diff_ratio,
            c.diff_px_tol2_outside_text,
            c.max_channel_delta,
            m.diff_regions.len(),
        );
        if !m.diff_regions.is_empty() {
            s.push_str("<table class=regions><tr><th>kind<th>x<th>y<th>w<th>h<th>pixels</tr>");
            for r in &m.diff_regions {
                let _ = write!(
                    s,
                    "<tr><td>{}<td>{}<td>{}<td>{}<td>{}<td>{}",
                    r.kind, r.x, r.y, r.w, r.h, r.pixels
                );
            }
            s.push_str("</table>");
        }
        let _ = write!(
            s,
            "<div class=imgs><figure><figcaption>ref</figcaption><a href=\"{r}\"><img src=\"{r}\"></a></figure>\
             <figure><figcaption>port</figcaption><a href=\"{p}\"><img src=\"{p}\"></a></figure>\
             <figure><figcaption>diff</figcaption><a href=\"{d}\"><img src=\"{d}\"></a></figure></div></section>",
            r = m.ref_png,
            p = m.port_png,
            d = m.diff_png,
        );
    }
    s
}

#[cfg(target_os = "macos")]
#[test]
fn frozen_home_capture_restores_live_scroll_masks() -> Result<()> {
    use gpui::PlatformWindow as _;
    use ui::screens::home::FinishedAnimation;
    std::panic::set_hook(Box::new(|info| {
        eprintln!("{info}");
        std::process::exit(101);
    }));

    let mut cx = headless(Arc::new(theme::Assets));
    cx.update(|cx| {
        cx.set_global(theme::Theme::dark());
        cx.set_reduce_motion(true);
    });
    let open = |window: &mut Window, cx: &mut App| {
        let home = ui::screens::home::build(window, cx);
        cx.new(|_| Root(home))
    };
    let windows: [AnyWindowHandle; 2] = [
        cx.open_window(size(px(1280.), px(832.)), open)?.into(),
        cx.open_window(size(px(1280.), px(832.)), open)?.into(),
    ];
    cx.test_window(windows[0]).activate();
    cx.run_until_parked();
    let live = cx.capture_screenshot(windows[0])?;
    let other_live = cx.capture_screenshot(windows[1])?;

    let frozen = capture_frozen(&mut cx, windows[0])?;
    assert!(
        frozen.get_pixel(936, 1390)[0] < live.get_pixel(936, 1390)[0],
        "finishing the original scroll animation must fade the folder edge"
    );
    assert_eq!(cx.capture_screenshot(windows[0])?, live);
    assert_eq!(cx.capture_screenshot(windows[1])?, other_live);
    cx.update_window(windows[0], |_, window, _| window.remove_window())?;
    assert!(capture_frozen(&mut cx, windows[0]).is_err());
    assert_eq!(cx.capture_screenshot(windows[1])?, other_live);
    assert!(cx.update(|cx| cx.reduce_motion()));
    assert!(!cx.update(|cx| cx.has_global::<FinishedAnimation>()));
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn main_panel_edge_matches_home_reference() -> Result<()> {
    std::panic::set_hook(Box::new(|info| {
        eprintln!("{info}");
        std::process::exit(101);
    }));

    for theme in ["dark", "light"] {
        let case = Case {
            screen: "home",
            theme,
            build: ui::screens::home::build,
        };
        let port = render(&case, Arc::new(theme::Assets), 1280, 832)?;
        let reference = image::open(format!(
            "{}/../../refs/home/{theme}@1280x832.png",
            env!("CARGO_MANIFEST_DIR")
        ))?
        .into_rgba8();
        for (region, [left, top, right, bottom]) in [
            ("top left corner", [680, 0, 704, 24]),
            ("bottom left corner", [680, 1640, 704, 1664]),
            ("right edge", [2558, 0, 2560, 1664]),
            ("Show tabs icon", [2496, 30, 2528, 62]),
        ] {
            let different = (top..bottom)
                .flat_map(|y| (left..right).map(move |x| (x, y)))
                .filter(|&(x, y)| port.get_pixel(x, y) != reference.get_pixel(x, y))
                .count();
            assert_eq!(different, 0, "{theme} {region}");
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn settings_text_and_selected_row_match_reference() -> Result<()> {
    std::panic::set_hook(Box::new(|info| {
        eprintln!("{info}");
        std::process::exit(101);
    }));

    let refs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../refs/settings");
    for theme in ["dark", "light"] {
        let case = Case {
            screen: "settings",
            theme,
            build: ui::screens::settings::build,
        };
        for (w, h) in [(1280, 832), (1440, 900)] {
            let port = render(&case, Arc::new(theme::Assets), w, h)?;
            let reference = image::open(refs.join(format!("{theme}@{w}x{h}.png")))?.into_rgba8();
            let spec: Spec = serde_json::from_slice(&fs::read(
                refs.join(format!("{theme}@{w}x{h}.spec.json")),
            )?)?;
            let mask = text_mask(&spec, w * 2, h * 2);
            let (counts, _, _) = compare(&reference, &port, &mask);
            assert!(
                counts.text_diff_ratio <= MAX_TEXT_DIFF_RATIO,
                "{theme} {w}x{h}: {:.2}% of text pixels differ",
                counts.text_diff_ratio * 100.
            );
        }
        let port = render(&case, Arc::new(theme::Assets), 1280, 832)?;
        let reference = image::open(refs.join(format!("{theme}@1280x832.png")))?.into_rgba8();
        for [left, right] in [[118, 134], [650, 666]] {
            let different = (844..908)
                .flat_map(|y| (left..right).map(move |x| (x, y)))
                .filter(|&(x, y)| port.get_pixel(x, y) != reference.get_pixel(x, y))
                .count();
            assert_eq!(different, 0, "{theme} selected row corners from x {left}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use manifest::{Manifest, ScreenStatus, parse_screen_arg};

    #[test]
    fn default_manifest_covers_all_29_refs_dirs() -> Result<()> {
        let m = Manifest::default_manifest()?;
        assert_eq!(m.schema_version, 1);
        assert_eq!(m.refs_dir, "refs");
        assert_eq!(m.app_version, "26.1120");
        assert_eq!(m.screens.len(), 29);
        let wired = m
            .screens
            .iter()
            .filter(|s| s.status == ScreenStatus::Wired)
            .count();
        let unwired = m
            .screens
            .iter()
            .filter(|s| s.status == ScreenStatus::Unwired)
            .count();
        let total_pngs: usize = m.screens.iter().map(|s| s.png_count).sum();
        assert_eq!(wired, 29);
        assert_eq!(unwired, 0);
        assert_eq!(total_pngs, 60);
        Ok(())
    }

    #[test]
    fn manifest_filter_by_screen_and_changed_paths() -> Result<()> {
        let m = Manifest::default_manifest()?;
        assert_eq!(
            parse_screen_arg("home, sidebar , ,diff"),
            vec!["home", "sidebar", "diff"]
        );

        let selected = m.filter_screens(&["home".into(), "plugins".into()], None, false);
        assert_eq!(
            selected.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            vec!["home", "plugins"]
        );

        let mut with_unwired = m.clone();
        with_unwired
            .screens
            .iter_mut()
            .find(|s| s.name == "plugins")
            .expect("plugins entry")
            .status = ScreenStatus::Unwired;
        let wired_only =
            with_unwired.filter_screens(&["home".into(), "plugins".into()], None, false);
        assert_eq!(
            wired_only
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            vec!["home"]
        );
        let selected_all =
            with_unwired.filter_screens(&["home".into(), "plugins".into()], None, true);
        assert_eq!(
            selected_all
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            vec!["home", "plugins"]
        );

        let changed = vec!["crates/ui/src/screens/diff.rs".to_owned()];
        let affected_wired = m.filter_screens(&[], Some(&changed), false);
        assert_eq!(
            affected_wired
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            vec!["diff", "diff-menu", "files-find"]
        );

        let affected_all = m.changed_screens_from_paths(&changed);
        assert!(affected_all.iter().any(|n| n == "diff"));
        assert!(affected_all.iter().any(|n| n == "diff-menu"));
        Ok(())
    }

    #[test]
    fn diff_regions_finds_exact_clusters_and_empty_diff() {
        let base = RgbaImage::from_pixel(64, 48, Rgba([10, 20, 30, 255]));
        let mask = vec![false; 64 * 48];
        let (counts, regions, _) = compare(&base, &base, &mask);
        assert_eq!(counts.diff_px_outside_text, 0);
        assert_eq!(counts.diff_px_inside_text, 0);
        assert!(regions.is_empty());

        let mut port = base.clone();
        let mut mask = vec![false; 64 * 48];
        // Cluster 1 (outside_text): 3 pixels at (2..5, 1)
        for x in 2..5 {
            port.put_pixel(x, 1, Rgba([255, 0, 0, 255]));
        }
        // Cluster 2 (inside_text): 10 pixels at (35..45, 36)
        for x in 35..45 {
            port.put_pixel(x, 36, Rgba([0, 255, 0, 255]));
            mask[36 * 64 + x as usize] = true;
        }
        let (counts, regions, _) = compare(&base, &port, &mask);
        assert_eq!(counts.diff_px_outside_text, 3);
        assert_eq!(counts.diff_px_inside_text, 10);
        assert_eq!(
            regions,
            vec![
                DiffRegion {
                    x: 35,
                    y: 36,
                    w: 10,
                    h: 1,
                    kind: "inside_text",
                    pixels: 10,
                },
                DiffRegion {
                    x: 2,
                    y: 1,
                    w: 3,
                    h: 1,
                    kind: "outside_text",
                    pixels: 3,
                },
            ]
        );
    }

    #[test]
    fn fast_mode_vs_gate_mode_verdict() {
        let failing_counts = Counts {
            total_px: 1000,
            diff_px_outside_text: 5,
            text_px: 100,
            diff_px_inside_text: 10,
            text_diff_ratio: 0.1,
            diff_px_tol2_outside_text: 5,
            max_channel_delta: 255,
        };
        assert!(!evaluate_pass(&failing_counts, Mode::Gate));
        assert!(evaluate_pass(&failing_counts, Mode::Fast));

        let passing_counts = Counts {
            total_px: 1000,
            diff_px_outside_text: 0,
            text_px: 1000,
            diff_px_inside_text: 2,
            text_diff_ratio: 0.002,
            diff_px_tol2_outside_text: 0,
            max_channel_delta: 40,
        };
        assert!(evaluate_pass(&passing_counts, Mode::Gate));
        assert!(evaluate_pass(&passing_counts, Mode::Fast));
    }

    #[test]
    fn default_refs_dir_is_refs() {
        assert_eq!(DEFAULT_REFS_DIR, "refs");
    }
}
