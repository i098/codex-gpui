//! `parity [--refs refs] [--out target/parity] [--manifest <path>] [--screen <name[,name...]>]
//! [--changed <git-ref>] [--all] [--list] [--mode <fast|gate>] [--gate] [--self-test]`

use anyhow::{Context as _, Result, bail, ensure};
use gpui::{AnyView, App, AppContext, IntoElement, Render, Styled, Window, div, rgb};
use image::Rgba;
use parity::{
    Case, DEFAULT_REFS_DIR, Mode,
    manifest::{Manifest, parse_screen_arg},
};
use std::{fs, path::PathBuf, process::Command, sync::Arc};

const USAGE: &str = "usage: parity [--refs <dir>] [--out target/parity] [--manifest <path>] \
[--screen <name[,name...]>] [--changed <git-ref>] [--all] [--list] \
[--mode <fast|gate>] [--gate] [--self-test]";

fn parse_mode(value: &str) -> Result<Mode> {
    match value {
        "gate" => Ok(Mode::Gate),
        "fast" => Ok(Mode::Fast),
        _ => bail!("invalid --mode '{value}' (expected 'fast' or 'gate')"),
    }
}

fn git_changed_files(git_ref: &str) -> Result<Vec<String>> {
    let output = Command::new("git")
        .args(["diff", "--name-only", git_ref])
        .output()
        .with_context(|| format!("running git diff --name-only {git_ref}"))?;
    ensure!(
        output.status.success(),
        "git diff --name-only {git_ref} failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect())
}

fn print_manifest_list(manifest: &Manifest) {
    println!(
        "{:<24} {:<8} {:>5}  {:<14} {}",
        "NAME", "STATUS", "PNGS", "THEMES", "SIZES"
    );
    for s in &manifest.screens {
        println!(
            "{:<24} {:<8} {:>5}  {:<14} {}",
            s.name,
            s.status.as_str(),
            s.png_count,
            s.themes.join(","),
            s.sizes.join(","),
        );
    }
}

fn main() -> Result<()> {
    #[cfg(target_os = "macos")]
    std::panic::set_hook(Box::new(|info| {
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), "{info}");
        std::process::exit(101);
    }));
    let mut refs = PathBuf::from(DEFAULT_REFS_DIR);
    let mut out = PathBuf::from("target/parity");
    let mut manifest_path: Option<PathBuf> = None;
    let mut selected_screens: Vec<String> = Vec::new();
    let mut changed_ref: Option<String> = None;
    let mut run_all = false;
    let mut list_only = false;
    let mut mode = Mode::Gate;
    let mut gate = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--refs" => refs = args.next().context(USAGE)?.into(),
            "--out" => out = args.next().context(USAGE)?.into(),
            "--manifest" => manifest_path = Some(args.next().context(USAGE)?.into()),
            "--screen" => selected_screens.extend(parse_screen_arg(&args.next().context(USAGE)?)),
            "--changed" => changed_ref = Some(args.next().context(USAGE)?),
            "--all" => run_all = true,
            "--list" => list_only = true,
            "--mode" => mode = parse_mode(&args.next().context(USAGE)?)?,
            "--gate" => gate = true,
            "--self-test" => return self_test(),
            _ => bail!(USAGE),
        }
    }

    let manifest = match &manifest_path {
        Some(path) => Manifest::load(path)?,
        None => Manifest::default_manifest()?,
    };
    if list_only {
        print_manifest_list(&manifest);
        return Ok(());
    }

    let screen_filter: Option<Vec<String>> = if run_all {
        let wired: Vec<String> = manifest
            .filter_screens(&[], None, false)
            .into_iter()
            .map(|s| s.name.clone())
            .collect();
        Some(wired)
    } else if let Some(git_ref) = &changed_ref {
        let changed = git_changed_files(git_ref)?;
        let affected: Vec<String> = manifest
            .filter_screens(&selected_screens, Some(&changed), false)
            .into_iter()
            .map(|s| s.name.clone())
            .collect();
        if affected.is_empty() {
            println!("no wired parity screens changed since {git_ref}");
            return Ok(());
        }
        Some(affected)
    } else if !selected_screens.is_empty() {
        Some(selected_screens)
    } else {
        None
    };

    let cases: Vec<Case> = ui::SCREENS
        .iter()
        .flat_map(|&(screen, build)| {
            ["dark", "light"].map(|theme| Case {
                screen,
                theme,
                build,
            })
        })
        .collect();
    let report = parity::run_screens_with_mode(
        &cases,
        Arc::new(theme::Assets),
        &refs,
        &out,
        screen_filter.as_deref(),
        mode,
    )?;
    println!("{}", out.join("report.html").display());
    if gate && report.iter().any(|m| !m.pass) {
        std::process::exit(1);
    }
    Ok(())
}

struct Solid;

impl Render for Solid {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div().size_full().bg(rgb(0x336699))
    }
}

fn solid(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| Solid).into()
}

/// Renders a solid view, saves it as a ref with 3 pixels changed outside its one text box
/// and 10 inside, then checks `run` counts exactly those.
fn self_test() -> Result<()> {
    let case = Case {
        screen: "selftest",
        theme: "dark",
        build: solid,
    };
    let root = PathBuf::from("target/parity-self-test");
    let _ = fs::remove_dir_all(&root);
    let dir = root.join("refs/selftest");
    fs::create_dir_all(&dir)?;

    let mut fake = parity::render(&case, Arc::new(()), 64, 48)?;
    ensure!(fake.dimensions() == (128, 96), "headless window not 2x");
    let red = Rgba([255, 0, 0, 255]);
    for x in 0..3 {
        fake.put_pixel(x, 0, red);
    }
    // Text box [10, 10, 10, 5] CSS px -> device px x 19..41, y 19..31 after 1 px inflation.
    for x in 25..35 {
        fake.put_pixel(x, 25, red);
    }
    fake.save(dir.join("dark@64x48.png"))?;
    fs::write(
        dir.join("dark@64x48.spec.json"),
        r#"{"viewport":[64,48,2],"texts":[{"rect":[10,10,10,5]}]}"#,
    )?;

    let report = parity::run(
        &[case],
        Arc::new(()),
        &root.join("refs"),
        &root.join("out"),
        None,
    )?;
    let [m] = report.as_slice() else {
        bail!("expected 1 report entry, got {}", report.len());
    };
    let c = &m.counts;
    assert_eq!(c.total_px, 128 * 96);
    assert_eq!(c.diff_px_outside_text, 3);
    assert_eq!(c.diff_px_tol2_outside_text, 3);
    assert_eq!(c.text_px, 22 * 12);
    assert_eq!(c.diff_px_inside_text, 10);
    assert!(!m.diff_regions.is_empty());
    assert!(!m.pass);
    println!("self-test ok: {c:?}");
    Ok(())
}
