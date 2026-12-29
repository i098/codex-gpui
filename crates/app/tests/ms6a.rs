//! MS6a replays the original's switch toggle and `Worked for` disclosure at 60 Hz
//! (`refs/interactions/ms6a.json`). Run on macOS: `cargo test -p app --test ms6a -- --nocapture`.
//! Switch: the thumb centre follows the `translate` track and the uncovered track end follows
//! the `background-color` track (150 ms `ease-out` both ways, also under reduced motion).
//! Disclosure: the chevron's principal axis follows the `rotate` track; the answer below moves
//! down by the content height, which follows the content's `opacity` track; the content is
//! gone at the end of the close track. Under reduced motion the content is instant.
//! Tolerance: one 8-bit level, 0.5 CSS px, 2.5 deg; one 60 Hz frame for the content height only.
//! Keyboard toggling (Enter, Space) is recorded but not replayed: the port's controls are not
//! focusable yet.
#![cfg(target_os = "macos")]
use crate::common;

use anyhow::{Context as _, Result, ensure};
use common::{Fx, GREETING};
use image::RgbaImage;
use serde_json::Value;
use std::time::Duration;

fn recording() -> Result<Value> {
    Ok(serde_json::from_str(include_str!(
        "../../../refs/interactions/ms6a.json"
    ))?)
}

/// Device pixel (the window is 2x) as `[r, g, b]`.
fn px3(image: &RgbaImage, x: u32, y: u32) -> [f64; 3] {
    let p = image.get_pixel(x, y).0;
    [p[0] as f64, p[1] as f64, p[2] as f64]
}

fn ms(sample: &Value) -> Duration {
    Duration::from_secs_f64(sample[0].as_f64().unwrap() / 1000.)
}

fn value(sample: &Value) -> f64 {
    sample[1].as_f64().unwrap()
}

/// Steps the clock through `samples` (`[ms, ...]`) from `elapsed` and calls `check` at each.
fn replay(
    fx: &mut Fx,
    samples: &[Value],
    mut elapsed: Duration,
    mut check: impl FnMut(&mut Fx, usize, &Value) -> Result<()>,
) -> Result<Duration> {
    for (index, sample) in samples.iter().enumerate() {
        let time = ms(sample);
        if time < elapsed {
            continue;
        }
        fx.advance(time - elapsed)?;
        elapsed = time;
        check(fx, index, sample)?;
    }
    Ok(elapsed)
}

/// The recorded values `frames` before and after `index`: the allowed range. The samples are
/// exact (paused, seeked) and the port clock is exact, so CSS tracks get no time slack; the
/// live content height lags its track by up to one frame.
fn bracket(
    samples: &[Value],
    index: usize,
    frames: usize,
    f: impl Fn(&Value) -> f64,
) -> (f64, f64) {
    let before = f(&samples[index.saturating_sub(frames)]);
    let after = f(&samples[(index + frames).min(samples.len() - 1)]);
    (before.min(after), before.max(after))
}

fn within(observed: f64, (low, high): (f64, f64), eps: f64) -> bool {
    (low - eps..=high + eps).contains(&observed)
}

/// The samples of the track of `property` in a step's `tracks`.
fn track<'a>(tracks: &'a Value, property: &str) -> &'a [Value] {
    let mut tracks = tracks.as_array().unwrap().iter();
    let track = tracks.find(|t| t["property"] == property).unwrap();
    track["samples"].as_array().unwrap()
}

// --- Switch ---

fn color_dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).abs()).sum()
}

fn srgb_bytes(c: gpui::Rgba) -> [f64; 3] {
    [c.r as f64 * 255., c.g as f64 * 255., c.b as f64 * 255.]
}

fn switch_colors(card: [f64; 3], p: f64) -> ([f64; 3], [f64; 3]) {
    let off_track = gpui::Rgba {
        r: 1.,
        g: 1.,
        b: 1.,
        a: 0.1,
    };
    let on_track = gpui::Rgba {
        r: 1.,
        g: 1.,
        b: 1.,
        a: 1.,
    };
    let off_thumb = gpui::Rgba {
        r: 1.,
        g: 1.,
        b: 1.,
        a: 1.,
    };
    let on_thumb = gpui::Rgba {
        r: 0.,
        g: 0.,
        b: 0.,
        a: 1.,
    };
    let mixed = ui::motion::mix_oklab(off_track, on_track, p as f32);
    let track = [
        mixed.r as f64 * 255. * mixed.a as f64 + card[0] * (1. - mixed.a as f64),
        mixed.g as f64 * 255. * mixed.a as f64 + card[1] * (1. - mixed.a as f64),
        mixed.b as f64 * 255. * mixed.a as f64 + card[2] * (1. - mixed.a as f64),
    ];
    let thumb = ui::motion::mix_oklab(off_thumb, on_thumb, p as f32);
    (track, srgb_bytes(thumb))
}

fn locate_switch(image: &RgbaImage, approx: (f32, f32)) -> Result<[u32; 4]> {
    let (ax, ay) = ((approx.0 * 2.) as i32, (approx.1 * 2.) as i32);
    let x_start = (ax - 100).max(0) as u32;
    let x_end = (ax + 100).min(image.width() as i32) as u32;
    let y_start = (ay - 60).max(0) as u32;
    let y_end = (ay + 60).min(image.height() as i32) as u32;
    let (mut left, mut top, mut right, mut bottom) = (x_end, y_end, 0u32, 0u32);
    for y in y_start..y_end {
        for x in x_start..x_end {
            let p = px3(image, x, y);
            if p[0] > 200. && p[1] > 200. && p[2] > 200. {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x);
                bottom = bottom.max(y);
            }
        }
    }
    ensure!(
        left <= right && top <= bottom,
        "rest switch track not found near {approx:?}"
    );
    let (w, h) = (right - left + 1, bottom - top + 1);
    ensure!(
        (60..=68).contains(&w) && (36..=44).contains(&h),
        "unexpected rest switch track bounds {w}x{h} at ({left}, {top})"
    );
    Ok([left, top, w, h])
}

fn thumb_inset(
    image: &RgbaImage,
    track: [u32; 4],
    track_rgb: [f64; 3],
    thumb_rgb: [f64; 3],
) -> Option<f64> {
    if color_dist(track_rgb, thumb_rgb) < 60. {
        return None;
    }
    let radius = track[3] as f64 / 2. - 2.;
    let cy = track[1] as f64 + track[3] as f64 / 2.;
    let x_min = track[0] as f64 + track[3] as f64 / 2.;
    let x_max = track[0] as f64 + track[2] as f64 - track[3] as f64 / 2.;
    let track_left = track[0] as f64 + 0.5;
    let (mut sum, mut n) = (0., 0.);
    for y in track[1] + 6..track[1] + track[3] - 6 {
        let fy = y as f64 + 0.5;
        for x in track[0]..track[0] + track[2] {
            let fx = x as f64 + 0.5;
            let cx = fx.clamp(x_min, x_max);
            if (fx - cx).hypot(fy - cy) > radius {
                continue;
            }
            let p = px3(image, x, y);
            if color_dist(p, thumb_rgb) < color_dist(p, track_rgb) {
                sum += fx;
                n += 1.;
            }
        }
    }
    (n > 0.).then(|| (sum / n - track_left) / 2. - 8.)
}

#[test]
fn switch_follows_recorded_tracks() -> Result<()> {
    let recording = recording()?;
    let switch = &recording["switch"];
    let steps = switch["steps"].as_array().unwrap();
    let off = &steps.iter().find(|s| s["step"] == "click-off").unwrap()["tracks"];
    let translate = track(off, "translate");
    for reduced in [false, true] {
        let mut fx = Fx::new()?;
        fx.cx.update(|cx| cx.set_reduce_motion(reduced));
        fx.keys("cmd-,")?;
        fx.hover((640., 22.))?;
        let rest = fx.shot()?;
        let at = fx.at("settings", switch["label"].as_str().unwrap())?;
        let track_rect = locate_switch(&rest, at)?;
        let card = px3(&rest, track_rect[0] + track_rect[2] + 8, track_rect[1] + 20);
        let (on_track, on_thumb) = switch_colors(card, 1.);
        let inset = thumb_inset(&rest, track_rect, on_track, on_thumb).context("rest thumb")?;
        ensure!((inset - 14.).abs() <= 0.5, "rest thumb inset {inset}");
        for mirror in [false, true] {
            let name = if mirror { "click-on" } else { "click-off" };
            fx.click(at)?;
            replay(&mut fx, translate, Duration::ZERO, |fx, index, sample| {
                let image = fx.shot()?;
                let expected_inset = |s: &Value| if mirror { 16. - value(s) } else { value(s) };
                let p = ((expected_inset(sample) - 2.) / 12.).clamp(0., 1.);
                let (track_rgb, thumb_rgb) = switch_colors(card, p);
                if let Some(observed) = thumb_inset(&image, track_rect, track_rgb, thumb_rgb) {
                    ensure!(
                        within(observed, bracket(translate, index, 0, expected_inset), 0.5),
                        "{name} reduced={reduced} at {:?}: thumb inset {observed:.2} px, expected {:?}",
                        ms(sample),
                        bracket(translate, index, 0, expected_inset)
                    );
                }
                let x = if expected_inset(sample) >= 10. {
                    track_rect[0] + 6
                } else {
                    track_rect[0] + track_rect[2] - 6
                };
                let observed = px3(&image, x, track_rect[1] + 20);
                let expected = |s: &Value| {
                    let p = ((expected_inset(s) - 2.) / 12.).clamp(0., 1.);
                    switch_colors(card, p).0
                };
                for (channel, &observed) in observed.iter().enumerate() {
                    let range = bracket(translate, index, 0, |s| expected(s)[channel]);
                    ensure!(
                        within(observed, range, 1.5),
                        "{name} reduced={reduced} at {:?}: track channel {channel} is {}, expected {range:?}",
                        ms(sample),
                        observed
                    );
                }
                Ok(())
            })?;
            fx.advance(Duration::from_millis(100))?;
        }
    }
    Ok(())
}

// --- Disclosure ---

/// Orientation of the glyph's principal axis in `window` (device px), in degrees, from the
/// second moments of the pixels that differ from `bg`. Rotating the glyph rotates the axis.
fn axis_angle(image: &RgbaImage, window: [u32; 4], bg: [f64; 3]) -> f64 {
    let weight = |x, y| {
        let p = px3(image, x, y);
        let d = (0..3).map(|i| (p[i] - bg[i]).abs()).sum::<f64>() / 3.;
        if d > 24. { d } else { 0. }
    };
    let mut m = [0.; 6];
    for y in window[1]..window[1] + window[3] {
        for x in window[0]..window[0] + window[2] {
            let (w, x, y) = (weight(x, y), x as f64, y as f64);
            for (i, v) in [1., x, y, x * x, y * y, x * y].iter().enumerate() {
                m[i] += w * v;
            }
        }
    }
    let [m00, m10, m01, m20, m02, m11] = m;
    let (u20, u02, u11) = (
        m20 - m10 * m10 / m00,
        m02 - m01 * m01 / m00,
        m11 - m10 * m01 / m00,
    );
    (0.5 * (2. * u11).atan2(u20 - u02)).to_degrees()
}

/// Angle difference on the 180 degree axis circle.
fn axis_delta(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(180.);
    d.min(180. - d)
}

/// Vertical offset (device px, at most `max`) at which `strip` of `reference` best matches
/// `image`.
fn strip_offset(reference: &RgbaImage, image: &RgbaImage, strip: [u32; 4], max: u32) -> u32 {
    (0..=max)
        .min_by_key(|&dy| {
            let mut error = 0u64;
            for y in strip[1]..strip[1] + strip[3] {
                for x in strip[0]..strip[0] + strip[2] {
                    let a = px3(reference, x, y);
                    let b = px3(image, x, y + dy);
                    error += (0..3).map(|i| (a[i] - b[i]).abs() as u64).sum::<u64>();
                }
            }
            error
        })
        .unwrap()
}

/// The collapsed disclosure in the greeting thread, in device px: `(label_left, hairline_y,
/// chevron_center)`. The hairline is the first full-width row of one non-background colour;
/// the chevron is the last glyph cluster of the row above it (the path starts 5.08 px into
/// its 14 px box, whose centre is 14.5 px above the hairline).
fn locate(rest: &RgbaImage) -> Result<(u32, u32, (f64, f64))> {
    let bg = px3(rest, 1000, 150);
    let differs = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| (a[i] - b[i]).abs()).sum::<f64>() > 12.;
    let hairline = (300..1000)
        .find(|&y| {
            let c = px3(rest, 1100, y);
            differs(c, bg) && (1100..2300).step_by(4).all(|x| px3(rest, x, y) == c)
        })
        .context("no hairline")?;
    let occupied: Vec<bool> = (0..2560)
        .map(|x| (hairline - 50..hairline - 8).any(|y| differs(px3(rest, x, y), bg)))
        .collect();
    let mut clusters = Vec::new();
    let mut x = 860;
    while x < 1400 {
        if occupied[x] {
            let start = x;
            while x < 1400 && (x..x + 12).any(|i| occupied[i]) {
                x += 1;
            }
            clusters.push((start, x));
        }
        x += 1;
    }
    let label_left = clusters.first().context("no label")?.0 as u32;
    let chevron_left = clusters.last().context("no chevron")?.0 as f64;
    Ok((
        label_left,
        hairline,
        (chevron_left + 2. * 1.92, hairline as f64 - 2. * 14.5),
    ))
}

#[test]
fn disclosure_follows_recorded_tracks() -> Result<()> {
    let recording = recording()?;
    let steps = recording["disclosure"]["steps"].as_array().unwrap();
    let mut located = None;
    for reduced in [false, true] {
        let mut fx = Fx::new()?;
        fx.cx.update(|cx| cx.set_reduce_motion(reduced));
        fx.click(fx.at("home", "Change the greeting")?)?;
        fx.wait_thread(GREETING)?;
        fx.hover((640., 22.))?;
        let rest = fx.shot()?;
        let (label_left, hairline, center) = *located.get_or_insert(locate(&rest)?);
        let window = [center.0 as u32 - 11, center.1 as u32 - 11, 22, 22];
        let at = ((label_left as f32 + 40.) / 2., center.1 as f32 / 2.);
        let bg = px3(&rest, window[0] + 1, window[1] + 1);
        let rest_angle = axis_angle(&rest, window, bg);
        ensure!(
            axis_delta(rest_angle, 90.) < 3.,
            "rest chevron axis {rest_angle:.1}"
        );
        // The answer's first text line under the hairline: the strip the content pushes down.
        let first_text = (hairline + 4..hairline + 120)
            .find(|&y| {
                (label_left..label_left + 600)
                    .any(|x| px3(&rest, x, y).iter().sum::<f64>() > bg.iter().sum::<f64>() + 90.)
            })
            .context("no answer text")?;
        let strip = [label_left, first_text - 2, 600, 36];
        // The content's natural height: fully open, then closed again.
        fx.click(at)?;
        fx.advance(Duration::from_millis(400))?;
        let natural = strip_offset(&rest, &fx.shot()?, strip, 400);
        ensure!(natural > 40, "open content height {natural} device px");
        fx.click(at)?;
        fx.advance(Duration::from_millis(400))?;
        ensure!(
            strip_offset(&rest, &fx.shot()?, strip, 400) == 0,
            "content left after close"
        );
        let max = natural + 4;
        let natural = natural as f64;
        for step in steps
            .iter()
            .filter(|s| s["step"].as_str().unwrap().starts_with("click-"))
        {
            let name = step["step"].as_str().unwrap();
            let open = name.contains("open");
            let (angles, content) = (
                track(&step["tracks"], "rotate"),
                track(&step["tracks"], "opacity"),
            );
            fx.click(at)?;
            let height = |fx: &mut Fx| -> Result<f64> {
                Ok(strip_offset(&rest, &fx.shot()?, strip, max) as f64)
            };
            let check_content = |h: f64, index: usize, sample: &Value| -> Result<()> {
                let range = bracket(content, index, 1, |s| value(s) * natural);
                ensure!(
                    within(h, range, 1.5),
                    "{name} at {:?}: content {h} device px, expected {range:?}",
                    ms(sample)
                );
                Ok(())
            };
            if reduced {
                let h = height(&mut fx)?;
                ensure!(
                    h == if open { natural } else { 0. },
                    "{name} reduced: content {h} of {natural} device px"
                );
            }
            // Chevron: 150 ms, checked at its own samples; the content alongside.
            let elapsed = replay(&mut fx, angles, Duration::ZERO, |fx, index, sample| {
                let image = fx.shot()?;
                let observed = axis_delta(axis_angle(&image, window, bg), rest_angle);
                let range = bracket(angles, index, 0, value);
                ensure!(
                    within(observed, range, 2.5),
                    "{name} reduced={reduced} at {:?}: chevron at {observed:.1} deg, expected {range:?}",
                    ms(sample)
                );
                if !reduced {
                    check_content(
                        strip_offset(&rest, &image, strip, max) as f64,
                        index,
                        sample,
                    )?;
                }
                Ok(())
            })?;
            // The content's remaining 300 ms open track.
            replay(&mut fx, content, elapsed, |fx, index, sample| {
                if reduced {
                    return Ok(());
                }
                check_content(height(fx)?, index, sample)
            })?;
            let h = height(&mut fx)?;
            ensure!(
                h == if open { natural } else { 0. },
                "{name} settled: content {h} of {natural} device px"
            );
        }
    }
    Ok(())
}
