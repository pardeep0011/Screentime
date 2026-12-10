# Contributing

Thanks for taking an interest in ScreenTime.

## Before you start

- Search existing Issues before opening a new one.
- For a substantial change, open an issue or discussion first so the scope can be agreed.
- Keep pull requests focused on one bug fix or feature.
- Do not include personal usage data, Windows usernames, private paths, secrets or unrelated files in commits.

## Development environment

The supported application target is Windows x64.

You need:
- Rust stable via https://rustup.rs
- Visual Studio C++ Build Tools with the Desktop development with C++ workload
- Windows 10 or later

Build and validate from the repository root:

```powershell
cargo fmt --check
cargo test
cargo build --release
```

## Pull requests

A useful pull request includes:
- A clear description of the problem and the proposed change.
- Steps used to test it.
- Screenshots for visible UI changes.
- Notes about any Windows API behavior or permissions involved.
- Updated documentation when behavior, settings, data storage or supported platforms change.

Avoid unrelated formatting changes. Do not claim Linux or macOS support unless the native implementation has been completed and tested on that platform.

## Data and privacy

Use a separate Windows account or a test environment when testing changes that write usage data. Do not commit files from `%LOCALAPPDATA%\ScreenTime\` or exported usage reports.

## License

By submitting a contribution, you agree that it may be distributed under the project's MIT License.
