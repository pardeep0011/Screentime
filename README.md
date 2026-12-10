<div align="center">

# ScreenTime

**A lightweight, native screen-time tracker for Windows, written in Rust.**

Track application usage, pickups and network activity. Review daily and weekly patterns, set app limits, and keep your data on your own PC.

[![Release](https://img.shields.io/github/v/release/pardeep0011/Screentime?display_name=tag&label=release)](https://github.com/pardeep0011/Screentime/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/language-Rust-orange.svg)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/platform-Windows-0078D4.svg)](#platform-support)

[Download for Windows](https://github.com/pardeep0011/Screentime/releases) · [Report a bug](https://github.com/pardeep0011/Screentime/issues) · [Read the privacy policy](PRIVACY.md)

</div>

---

## Overview

ScreenTime is a small native Windows desktop application inspired by the Screen Time experience on macOS. It records which application owns the foreground window, estimates time spent in each application, counts pickups after periods of inactivity, and measures total network-adapter traffic.

The interface is rendered by the application itself. It does not embed a browser, WebView or local web server.

**The current release targets Windows only.** Linux and macOS support are roadmap items, not available builds.

## Screenshots

| App usage | Pickups |
|---|---|
| ![App Usage](screenshots/app-usage.webp) | ![Pickups](screenshots/pickups.webp) |

| Internet usage | App limits |
|---|---|
| ![Internet usage](screenshots/internet-usage.webp) | ![App limits](screenshots/app-limits.webp) |

| Settings | Desktop |
|---|---|
| ![Settings](screenshots/settings.webp) | ![ScreenTime on desktop](screenshots/desktop.webp) |

## Features

### App Usage
- Daily and weekly usage views.
- Total screen-time summary and a most-used application list.
- Per-application chart colours.
- Application icons where Windows makes them available, with a coloured fallback tile otherwise.

### Pickups
- Counts returns to the PC after an away period.
- Away is detected after 10 minutes without keyboard or mouse input, when the lock screen is active, or when the computer sleeps.

### Internet
- Tracks downloaded and uploaded bytes across physical Ethernet, Wi-Fi and supported mobile network adapters.
- Daily and weekly summaries, hourly charts and busiest-hour information.
- Measures total traffic for the PC, not per-application network usage.
- Can be disabled in Settings.

### App Limits
- Configure a daily time limit for an application.
- Displays a reminder when the configured limit is reached.
- The current implementation is a reminder; it does not forcibly block or close applications.

### Settings and exports
- System, Light and Dark appearance modes.
- Bar, Line, Area and Donut chart styles.
- Colour charts by Apps or Categories.
- Optional start-on-sign-in behavior.
- CSV and JSON export to `Documents\ScreenTime Exports`.
- Quit the tracker from Settings.

## Download and install

1. Open [GitHub Releases](https://github.com/pardeep0011/Screentime/releases).
2. Download `ScreenTime-Setup.exe` from the latest release.
3. Run the installer and follow its prompts.
4. Launch **Screen Time** from the Start menu or desktop shortcut.

The Windows installer currently bundles the Microsoft Visual C++ Redistributable x64 installer. The setup may request permission to install or update the Microsoft runtime.

Only download release builds from this repository.

## Build from source

### Requirements

- Windows 10 or later, x64.
- Rust stable toolchain: install through [rustup](https://rustup.rs/).
- Microsoft Visual Studio C++ Build Tools (Desktop development with C++) for the MSVC target.
- Inno Setup 6 only if you want to rebuild the Windows installer.

### Compile

Open PowerShell in the repository directory:

```powershell
cargo build --release
```

The executable is created at:

```text
target\release\screentime.exe
```

Useful validation commands:

```powershell
cargo fmt --check
cargo test
cargo build --release
```

The application uses a Windows subsystem build, so launching the executable does not open a console window.

### Build the installer

The installer is built with Inno Setup 6. The release installer script and the Visual C++ Redistributable are maintained as release/build inputs. If you are rebuilding the installer, place the official Microsoft `vc_redist.x64.exe` at `redist\VC_redist.x64.exe`, then compile `installer.iss` from the repository root with Inno Setup Compiler.

The redistributable is distributed by Microsoft. Do not replace it with unofficial runtime DLL downloads.

## How it works

ScreenTime has two main activities:

1. A background tracker wakes once per second, reads the active application and idle state, and updates the in-memory daily state.
2. The native window displays the stored usage, charts, limits, settings and exports.

The tracker periodically flushes changed daily data to disk. Long gaps between tracker ticks are discarded so that time spent asleep is not counted as active screen time.

### Platform implementation

The current implementation uses Win32 APIs through the `windows-sys` crate for:
- Foreground-window and process information.
- Keyboard/mouse idle time.
- Local time and system tick count.
- Network interface byte counters.
- Window creation, drawing and message handling.
- Per-user startup registration and notifications.

The project includes non-Windows development stubs to allow parts of the codebase to be built or inspected outside Windows. These stubs are **not a working Linux or macOS application**.

### Source layout

| Path | Purpose |
|---|---|
| `src/main.rs` | Application entry point and tracking loop |
| `src/platform.rs` | Platform helpers and Windows-specific system integration |
| `src/win.rs` | Native Windows window and message handling |
| `src/gfx.rs` | Custom drawing, canvas and graphics primitives |
| `src/ui.rs` | Application screens and UI interactions |
| `src/model.rs` | Screen-time data model |
| `src/store.rs` | Local persistence and settings |
| `src/apps.rs` | Application names, categories and display metadata |
| `src/dates.rs` | Date keys and date-related helpers |
| `src/export.rs` | CSV and JSON export |
| `assets/` | Application icon assets |
| `tools/` | Asset-generation helper scripts |
| `MEMORY-OPTIMIZATION.md` | Memory optimization notes and measurement guidance |

## Data storage

The application stores its data locally in:

```text
%LOCALAPPDATA%\ScreenTime\
```

The directory contains small daily data files and settings/configuration files, including app limits, category overrides, paths, colours and preferences.

To reset ScreenTime, quit the application and delete that directory. This permanently deletes the local usage history and settings.

Exports are written to:

```text
Documents\ScreenTime Exports\
```

## Privacy

ScreenTime is designed for local use:
- Usage records and settings are stored on the local PC.
- The application does not include an account, analytics service or telemetry client.
- The application does not upload usage records.
- Network usage tracking reads local network-adapter counters; it is not a network connection made by ScreenTime.
- CSV and JSON exports are created only when the user requests them.

See [PRIVACY.md](PRIVACY.md) for the detailed data inventory and [SECURITY.md](SECURITY.md) for vulnerability reporting.

## Performance and memory

The project includes memory-conscious implementation choices:
- The Windows renderer can draw into a caller-owned DIB-backed pixel buffer rather than allocating and copying a second full frame.
- The glyph bitmap cache is bounded.
- The application icon cache is bounded.
- Owned canvas storage reuses vector capacity when resized.

These are implementation details, not a promise of a fixed RAM ceiling. Actual working-set and private-bytes measurements depend on screen size, fonts, icons, Windows resources and runtime conditions. See [MEMORY-OPTIMIZATION.md](MEMORY-OPTIMIZATION.md) for measurement instructions and caveats.

## Current limitations

The current Windows release does **not** provide:
- Website or browser-tab tracking.
- Per-application internet usage.
- Automatic blocking or closing of an app when its limit is reached.
- Downtime scheduling.
- Content and privacy restrictions.
- A Linux or macOS production build.
- Cloud sync or cross-device aggregation.

## Roadmap

- [x] Native Windows interface and tracking.
- [x] Daily and weekly application-usage views.
- [x] Pickup tracking and total network usage.
- [x] Per-app daily limits with reminders.
- [x] CSV and JSON export.
- [x] Windows installer.
- [ ] Linux desktop integration and application tracking.
- [ ] RPM packaging for Fedora/RHEL-compatible distributions.
- [ ] macOS application tracking and native integration.
- [ ] macOS `.app` bundle and DMG packaging.

Roadmap items are plans, not promises or completed features. Cross-platform support requires native platform implementations and testing on those operating systems.

## Development tools and acknowledgements

ScreenTime was developed with assistance from the following tools:

- **Zed** — primary code editor.
- **Claude** — AI-assisted development and vibe-coding workflow.
- **ChatGPT** — code review, performance analysis and memory-optimization assistance.
- **Kimi K2** — assistance with creating the Windows installer.

These tools assisted the development workflow; project ownership, release decisions and responsibility for the code remain with the project maintainer.

## Contributing

Bug reports, feature suggestions and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request.

For bugs, include:
- ScreenTime version.
- Windows version and architecture.
- Steps to reproduce.
- Expected and actual behavior.
- Relevant screenshots or logs, after removing personal information.

## Security

Please do not publish security vulnerabilities in public issues. Follow the private reporting instructions in [SECURITY.md](SECURITY.md).

## License

ScreenTime is distributed under the [MIT License](LICENSE).

---

<div align="center">

**ScreenTime** · Built with Rust · Local-first desktop software

</div>
