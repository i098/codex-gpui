<h1 align="center">🦀 codex-gpui</h1>

<div align="center">

**A native, fast, lightweight Codex Desktop in Rust for macOS and Linux, built with GPUI.**

[![CI](https://img.shields.io/github/actions/workflow/status/i098/codex-gpui/ci.yml?branch=main&style=for-the-badge&logo=githubactions&logoColor=white&label=CI)](https://github.com/i098/codex-gpui/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/i098/codex-gpui?style=for-the-badge&logo=github&label=&color=blue)](https://github.com/i098/codex-gpui/releases/latest)
[![License: MIT](https://img.shields.io/badge/MIT-teal?style=for-the-badge)](LICENSE)
[![Stars](https://img.shields.io/github/stars/i098/codex-gpui?style=for-the-badge&logo=github&color=orange)](https://github.com/i098/codex-gpui/stargazers)

[Install](https://github.com/i098/codex-gpui/releases/latest) · [Docs](#more-docs) · [Changelog](CHANGELOG.md) · [Contribute](CONTRIBUTING.md)

</div>

codex-gpui is an open-source Rust port of the Codex section of the macOS ChatGPT app. It is for people who want a small, quick desktop client for OpenAI Codex. The app is built with [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui) and drives the real `codex app-server` over stdio, the same JSON-RPC transport that the original uses.

The goal is pixel parity with the original: the same layout, text, colors and icons, device pixel for device pixel.

## Features

- **[Pixel parity](docs/parity.md):** a harness renders each screen headless and compares it with the original renderer; the page lists what is and is not proven.
- **[Real Codex backend](docs/architecture.md):** the app talks to `codex app-server` and does not reimplement Codex.
- **[Full feature set](docs/features.md):** computer use, SSH, terminals, skills, connectors, ACP, cloud transport, sign-in, onboarding and the Security workbench.
- **[Menus and native links](docs/interaction.md):** permission menus, command-menu actions and deep links.
- **[In-app updates](docs/release.md):** release bundles, update policy and versions.
- **Small and quick:** it starts in 0.2 to 1.4 s and idles at 155 MB of memory (see [Performance](#performance)).

## Quick start

1. **Install:** download the macOS Apple silicon `.dmg`, the Linux `AppImage` or the Linux `deb` from the [latest release](https://github.com/i098/codex-gpui/releases/latest).
2. **Provide `codex`:** the app uses the first `codex` binary that it finds: `$CODEX_BIN`, the ChatGPT app's bundled one, or `codex` on `PATH`.
3. **Build from source:** the toolchain is Rust 1.98.1; `rust-toolchain.toml` pins it, so `rustup` installs it on the first build.

   ```sh
   cargo run -p app --release
   ```

Setup from a clean machine: [setup.md](setup.md). Requirements, flags, environment variables and tests: [Build and run](docs/build-and-run.md).

## Performance

Measured against the original Codex app (26.1029; 26.1103 for size) on the same account-free fixture:

| Metric | Original | codex-gpui |
| --- | --- | --- |
| Cold start to sidebar rows painted (median) | 11 079 ms | 1 378 ms |
| Warm start to sidebar rows painted (median) | 9 295 ms | 204 ms |
| Idle memory, RSS at +30 s (all processes), no thread link | 2 034 MB | 155 MB |
| Idle memory, RSS at +30 s, with thread link | 2 118 MB | 181 MB |
| Idle memory, `phys_footprint` at +90 s, no thread link | 798 MB | 93 MB |
| Idle memory, `phys_footprint` at +90 s, with thread link | 892 MB | 123 MB |
| Idle CPU, window visible, no thread link | 2.2 % of one core | 0.7 % |
| Idle CPU, window visible, with thread link | 31.9 % | 0.7 % |
| Idle CPU, window hidden, no thread link | 0.7 % | 0.2 % |
| App size, `.app` (`du -sh`) | 1.9 GB (1 964 200 KB) | 107 MB (109 204 KB), arm64 |
| Download size (`ditto` zip) | 815 MB | 56.2 MB |
| Download size, macOS `.dmg` | not measured | 60.8 MB |

How to reproduce: [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

## How it works

```mermaid
flowchart LR
    UI["codex-gpui window (GPUI)"] -->|"JSON-RPC over stdio"| S["codex app-server"]
    S -->|"threads, items, notifications"| UI
    R["Original renderer references"] -->|"pixel compare"| P["parity harness"]
    UI --> P
```

The window sends requests to `codex app-server` and shows each item and notification that it returns. The parity harness renders the same screens and compares them with the original. See [Architecture](docs/architecture.md) for the crates and the data flow.

## Repository layout

- [`crates/`](crates/): the Rust workspace: `app` (binary), `bridge` (app-server client), `ui`, `theme`, `shapes`, `textsys` and `parity`.
- [`docs/`](docs/): build, architecture, parity, features, release and flow documentation.
- [`tools/`](tools/): reference capture, extraction and parity scripts.
- [`refs/`](refs/): original-renderer reference screenshots and specs.
- [`fixtures/`](fixtures/): recorded data for tests and the parity harness.
- [`vendor/`](vendor/): vendored and forked third-party crates.
- [`scripts/`](scripts/): helper scripts.
- [`assets/`](assets/): bundled app assets.

## More docs

| Doc | Content |
| --- | --- |
| [Build and run](docs/build-and-run.md) | Requirements, CI notes, build flags, run modes, tests |
| [Features and runtime setup](docs/features.md) | Computer use, SSH, terminals, skills, connectors, ACP, cloud transport, sign-in, onboarding, Security workbench |
| [Updates, releases and live QA](docs/release.md) | Update policy, release bundle, in-app updates, versions, live QA build |
| [Architecture](docs/architecture.md) | Crates, data flow, design |
| [Parity and proof](docs/parity.md) | Parity method, regenerate inputs, live preview and proof, frame benchmark, current parity |
| [Menus and native links](docs/interaction.md) | Permission-menu replay, command-menu actions, deep links |
| [Computer use contract](docs/computer-use-contract.md) | Computer Use integration contract |
| [Flows](docs/flows.md) | Flow parity: original vs port |
| [Inventory](docs/inventory.md) | Screen and flow inventory (data in `inventory.json`) |
| [Proof matrix](docs/proof-matrix.md) | Census proof command |
| [Windows](docs/windows.md) | Native windows |
| [Contributing](CONTRIBUTING.md) | Read it before you open a pull request |
| [Security](.github/SECURITY.md) | Report security issues |
| [Code of conduct](CODE_OF_CONDUCT.md) | Community rules |
| [Changelog](CHANGELOG.md) | Release history |

## License

MIT License: use, copy, modify and distribute the code with the license notice. See [LICENSE](LICENSE). Vendored and forked third-party code keeps its own license in its directory.
