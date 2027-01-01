# Parity and proof

Pixel parity of the native Codex Desktop in Rust with the original Codex app, checked against the original renderer.

## Parity method

Parity runs as a 3-stage cached pipeline so day-to-day checks stay fast on Linux while pixel-exact gating runs on macOS Metal:

1. **Stage 1 — Original renderer captures (`refs/`):** All 60 registered captures come from macOS Codex `26.1120.50957` (SF Pro, no `BlinkMacSystemFont` in `nodes` or `texts`, and no `Update available` button). In `files-find/dark@1280x832`, Find in file selects the first `the` in `notes.txt` (`1 / 5 results`). The original selection toolbar shows `Add to chat` and `Edit` below that match, overlapping the next two lines. `python3 tools/test_ref_versions.py` checks for this state. Non-screen directories keep their existing macOS captures: `refs/error-shell/{crash-page,loader}` come from macOS Codex `26.1007` (commit `5688bd8c`, via `tools/route1/exp-recovery.mjs`), and `refs/pull-requests/{open-all,merged-detail}` come from macOS live GitHub PR captures (commit `f0188072`, no `spec.json`). `refs/` is the default reference directory. `crates/parity/manifest.json` wires all 29 screens (wired=29, unwired=0; 60 PNGs), so `parity --all` runs every `refs/` capture. `python3 tools/check_ref_versions.py` checks `crates/parity/manifest.json` against `refs/`, rejects `patch-*` crops and `paint_patches` calls, rejects legacy reference readers, and caps positioned `@<x>_<y>.png` icons at the shrink-only limit in `tools/ref_versions_allowlist.json`.
2. **Stage 2 — Fast Linux manifest run (`agents`):** The single `parity` manifest binary runs on Linux with `WgpuHeadlessRenderer` + Mesa Lavapipe (`--mode fast`), performing layout, text, state, and diff-region checks across the registered screens without waiting on macOS.
3. **Stage 3 — macOS Metal pixel gate:** On macOS (GitHub-hosted `macos-15` arm64), `parity` renders with `MetalHeadlessRenderer` + `textsys` + Skia (`--mode gate --gate`), enforcing 0 px outside text boxes and <= 0.5% inside text boxes. It runs on changed screens (`--changed <ref>` / `--screen <name>`) and runs all screens nightly (`--all --gate`).

Run the `parity` binary directly with `blaze`:

```sh
blaze run -p parity -- --refs refs --out target/parity [--mode fast|gate] [--screen <name>] [--changed <ref>] [--all] [--gate]
```

### CLI flags

- `--refs <dir>`: reference directory (default `refs`).
- `--out <dir>`: output directory for `report.html`, `report.json`, and ref/port/diff PNGs (default `target/parity`).
- `--manifest <path>`: path to the parity screen manifest.
- `--screen <name>`: screen name(s), comma-separated.
- `--changed <ref>`: run only screens affected relative to the given git ref (e.g. `origin/main`).
- `--all`: run all screens in the manifest.
- `--list`: print available screens and exit.
- `--mode fast|gate`: select fast layout/region checks (`fast`) or strict pixel gate (`gate`).
- `--gate`: exit with code 1 if any case fails.
- `--self-test`: verify diff accounting against a synthetic solid-view reference.

Gate thresholds:

- All pixels outside the text boxes must be equal.
- Inside the text boxes (inflated 1 device px), at most 0.5% of the pixels can be different.
- `--gate` exits with code 1 if any case fails.
- The report is in `target/parity/` (`report.html`, `report.json`, and the ref, port and diff PNGs).

The `parity-mac` workflow runs Stage 3 on GitHub's hosted macOS arm64 runner (`macos-15`), building `parity` with `blaze` 0.20261202.1, for a PR head, a screen subset, or changed screens relative to a git ref, and also runs all screens nightly (`cron: '0 7 * * *'`). It uploads the report as an artifact and prints the `Parity gate:` numbers in its summary. It is not a required check.

`tools/parity/publish.sh <out_dir>` uploads a report to the public R2 evidence bucket.
It prints a Markdown table for a PR body.

## Regenerate inputs

| Input | Command | Notes |
|---|---|---|
| References | `node tools/route1/capture-all.mjs [screen...]` | Start the renderer, the tunnels and the server first, as `tools/route1/README.md` tells. |
| Fixtures | `node tools/fixtures/record.mjs [step...]` | Records real app-server sessions on the Mac; see `fixtures/README.md`. |
| Theme tokens | `uv run --with playwright python tools/extract/theme.py` | Writes `crates/theme/src/tokens.rs`. |
| Fonts | `uv run --with fonttools --with brotli python tools/extract/fonts.py` | Converts the bundled woff2 files to TTF. |
| Icon SVGs | `python3 tools/extract/icons.py` | Writes `assets/icons/<name>.svg` from the references. |
| Icon images | `uv run -p /usr/bin/python3 --with numpy --with pillow tools/icons/build.py` | Fits the per-pixel icon images in `assets/icons/px/` and `tools/icons/check.json`. Set `CHROME_HEADLESS_SHELL` to the executable path on a Mac to render locally instead of using the `mac` SSH host. The fitter preserves independent default artwork such as slider ticks and the Settings app icon. The app icon is an `<img>` without a complete source in the references, so the fitter also keeps its position images and its entries in `check.json`. It excludes docked footer controls drawn in their own layer, so they cannot override Home icons at the same position. |
| Skia binaries | `tools/shapes/skia.sh` | Builds Skia with Chromium's defines and uploads it for `SKIA_BINARIES_URL`. |
| Hairline scanner package | `tools/shapes/build-skia-hairline.py` | Builds `skia-hairline-sys` against the installed Skia archive twice and writes the versioned package and receipt. |

Run `python3 -m unittest tools.icons.test_build` with NumPy and Pillow to check the fitter. For each alpha, the fitter rounds each channel at the midpoint of the required source values. This minimizes the worst rounding error across the captured backgrounds.

In `tools/icons/check.json`, `name: null` means no installed SVG matches the viewBox, path data and SVG transforms. Dynamic installed-plugin brand logos (`rounded-2xs icon-leading`) are excluded from static icon extraction and checks. Rotated arrows may share a path but cannot share a fitted image. `fitted: false` means the selected image does not reproduce that occurrence, for example when a dialog overlay or menu highlight changes the pixels behind it. `covered: true` marks uses under a translucent background or shadow, `runtime: true` marks glyphs left to runtime Skia rasterization in `RUNTIME`, and `alt_bg: true` marks highlighted menu rows that cannot share a fitted PNG with the resting row background at the same position. The isolated Metal icon test checks flat uncovered fitted cases directly and reports skipped, covered, runtime, alt-background, and unfitted counts separately. Use the full screen gate to check overlays and runtime layers.

The labs `tools/shapes/run.sh`, `tools/shapes/blur.sh` and `tools/text/measure.sh` compare shapes, blur and text with Chromium case by case.

## Live preview

```sh
scripts/live-preview.sh 18500
```

The script watches `crates`, `assets`, `fixtures` and the Cargo files. On a change it builds the single `parity` manifest binary with `blaze build -p parity --bin parity` (configurable via `BLAZE_BIN` and `PARITY_BIN`), then runs `parity --refs "$REFS_DIR" --out "$OUT/parity" --mode fast` (with `--screen "$LIVE_SCREENS"` if set, otherwise `--all`).
It publishes changed `ref`, `port`, and `diff` PNGs into `$OUT/img/` (using `cmp` to keep version stamps stable for unchanged PNGs), reads `report.json` metrics into `status.json`, and serves `$LIVE_OUT` (default `/sdc-disk/tmp/cgx/live-preview`) on `127.0.0.1`.
The page polls `status.json` every second. It shows the build state, last good build time, per-screen pass/fail metrics (`outside`, `text_pct`, `regions`, `mode`), side-by-side `ref` / `port` / `diff` images, and compiler output when the build fails.

The host runs it as the `systemd --user` unit `codex-gpui-live-preview` (`ExecStart` is this script in the checkout), published on the tailnet:

```sh
systemctl --user enable --now codex-gpui-live-preview
sudo -n tailscale serve --bg --https=18500 http://127.0.0.1:18500
```

The link is `https://agents.tailc4c9b.ts.net:18500`. The unit watches the checkout that its `ExecStart` names, so point it at a checkout that stays.

## Live proof

```sh
tools/mac.sh 'cargo run -p app --example live_turn'
```

The example runs the real root view, headless, on a real `codex app-server`.
With `CODEX_GPUI_ACP` set, it runs on that ACP agent instead and also checks the ACP toast.
It types a prompt into the Home composer with key events and pushes Enter.
It waits for `turn/completed` and checks that the thread view shows `pong`.
It prints the transcript and saves `live-1-home.png`, `live-2-streaming.png` and `live-3-done.png`.
`$LIVE_ROOT` (default `/tmp/cgx-mac`) holds the project, the Codex home and the screenshots.

Thread model, reasoning effort, and permission changes use `thread/settings/update`.
Reviewer changes also use `turn/settings/update` during an active turn.
The composer applies `thread/settings/updated` without changing the draft.
Older servers keep the next-turn settings path.
Run `cargo test -p app --test app_tests -- live_thread_settings::` to check these requests and the fallback.

## Frame benchmark

```sh
tools/mac.sh 'cargo run -p app --release --example bench'
```

The example runs the real root view, headless at 1280x832 @2x, on a replayed app-server with 60 Recents and a 40-turn chat.
It sends key, mouse and scroll-wheel events and prints, for each scenario, the p50, p95 and max milliseconds from an input to the end of its frame.
The animation scenarios (sidebar and changes-panel toggles in a chat) also count every frame of the animation, at simulated 120 Hz ticks.
The `fps @120Hz` column gives the frames per second that a 120 Hz display shows when each frame takes its CPU time.
The bench also prints the time from launch to the first ready frame.
The 120 Hz frame budget is 8.3 ms.
With `BENCH_SHOT=<dir>`, it saves every 20th frame, so that you can compare the pixels of two builds.

## Current parity

All 29 manifest entries are wired (0 unwired), covering 60 reference PNGs; `parity --all` executes every `refs/` directory.

The table records the newest finished hosted parity run: [run 53054525149](https://github.com/i098/codex-gpui/actions/runs/53054525149) on commit `727a22b3`.
It compared 60 cases across 29 screens: 18 cases pass on 6 screens (home, sidebar, composer, settings, composer-rest and composer-typed), and 42 cases differ across 23 screens (thread, diff, automations, terminal, mobile, chat-options, chat-options-organize, chat-options-sort, diff-menu, files-find, files-markdown, files-open, files-tabs, mobile-continuation, mode-menu, plugins, profile-menu, screenshot, skills, thread-approval, thread-code, thread-tools and thread-worked).

Each cell shows the different pixels outside the text boxes, then the different-pixel ratio inside the text boxes.
A case passes at `0 / ≤0.500%`; a cell outside that limit is marked **fail**.
`—` means the screen has no reference at that size.

| Screen | Theme | 1280x832 | 1440x900 |
|---|---|---|---|
| automations | dark | 295 / 0.067% **fail** | 295 / 0.067% **fail** |
| automations | light | 299 / 0.067% **fail** | 299 / 0.067% **fail** |
| chat-options | dark | 9278 / 0.721% **fail** | — |
| chat-options-organize | dark | 17200 / 1.085% **fail** | — |
| chat-options-sort | dark | 16655 / 0.970% **fail** | — |
| composer | dark | 0 / 0.000% | 0 / 0.000% |
| composer | light | 0 / 0.000% | 0 / 0.000% |
| composer-rest | dark | 0 / 0.000% | — |
| composer-typed | dark | 0 / 0.000% | — |
| diff | dark | 443136 / 17.078% **fail** | 477315 / 20.602% **fail** |
| diff | light | 454489 / 18.578% **fail** | 486993 / 21.259% **fail** |
| diff-menu | dark | 276236 / 3.548% **fail** | — |
| files-find | dark | 23995 / 2.395% **fail** | — |
| files-markdown | dark | 76956 / 16.680% **fail** | — |
| files-open | dark | 84330 / 8.117% **fail** | — |
| files-tabs | dark | 206832 / 12.270% **fail** | — |
| home | dark | 0 / 0.000% | 0 / 0.000% |
| home | light | 0 / 0.000% | 0 / 0.000% |
| mobile | dark | 44702 / 0.257% **fail** | 50075 / 0.257% **fail** |
| mobile | light | 44666 / 0.256% **fail** | 49815 / 0.256% **fail** |
| mobile-continuation | dark | 37337 / 0.334% **fail** | — |
| mode-menu | dark | 10921 / 5.286% **fail** | — |
| plugins | dark | 58014 / 28.469% **fail** | — |
| profile-menu | dark | 16787 / 2.546% **fail** | — |
| profile-menu | light | 32391 / 2.553% **fail** | — |
| screenshot | dark | 1543 / 9.912% **fail** | 1388 / 0.937% **fail** |
| screenshot | light | 1583 / 9.902% **fail** | 1569 / 9.902% **fail** |
| settings | dark | 0 / 0.046% | 0 / 0.043% |
| settings | light | 0 / 0.070% | 0 / 0.066% |
| sidebar | dark | 0 / 0.007% | 0 / 0.007% |
| sidebar | light | 0 / 0.000% | 0 / 0.000% |
| skills | dark | 105265 / 13.869% **fail** | — |
| terminal | dark | 11578 / 5.451% **fail** | 173020 / 15.588% **fail** |
| terminal | light | 28842 / 9.185% **fail** | 108917 / 21.494% **fail** |
| thread | dark | 9128 / 3.847% **fail** | 381746 / 50.898% **fail** |
| thread | light | 37491 / 16.882% **fail** | 363814 / 44.355% **fail** |
| thread-approval | dark | 33285 / 16.699% **fail** | — |
| thread-code | dark | 70244 / 24.475% **fail** | — |
| thread-tools | dark | 36781 / 12.577% **fail** | — |
| thread-worked | dark | 9139 / 3.399% **fail** | — |
