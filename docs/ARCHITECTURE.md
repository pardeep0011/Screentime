# Architecture

## Runtime model

The application starts a single tracker process and a native Windows UI. A second launch asks the existing instance to show its window instead of starting another tracker. The tracker runs on a dedicated thread and updates shared application state protected by a mutex.

## Tracking loop

The tracker wakes at approximately one-second intervals. It:
1. Reads local date and hour information.
2. Detects day rollover and saves the previous day's state.
3. Discards unusually long tick gaps so time spent during system sleep is not counted as active use.
4. Reads network adapter counters when network tracking is enabled.
5. Checks idle time and the foreground window.
6. Adds elapsed time to the foreground executable when the user is active.
7. Counts a pickup when activity resumes after an away period.
8. Checks configured per-application limits and displays a reminder when a limit is reached.
9. Flushes dirty daily state periodically.

## Windows integration

`src/platform.rs` contains the Windows implementation. It uses `windows-sys` to call Win32 APIs for foreground-window lookup, process image paths, idle time, system time, network interface counters, notifications, startup registration and other platform operations.

`src/win.rs` implements the native window/message loop and drawing integration. `src/gfx.rs` provides the custom canvas and drawing primitives. `src/ui.rs` builds the user-facing screens.

## Persistence

`src/store.rs` owns the local state model and text-file persistence. Daily records are stored separately from configuration such as limits, categories, paths, colours and settings.

## Platform status

The non-Windows platform code is a development stub. It is not a functional alternative backend. A real Linux port would need Linux desktop APIs for active-window identification, idle state, notifications, autostart and network counters. A real macOS port would need the corresponding macOS APIs and permission model.
