# Release process

## Current release

- Version: `0.3.0`
- Windows installer asset: `ScreenTime-Setup.exe`
- Architecture: x86-64 Windows
- Runtime: Microsoft Visual C++ Redistributable x64 is bundled by the installer.

## Publishing a GitHub release

1. Build and test the release on Windows.
2. Calculate the SHA-256 hash of the installer:

   ```powershell
   Get-FileHash .\ScreenTime-Setup.exe -Algorithm SHA256
   ```

3. Create a Git tag such as `v0.3.0`.
4. Create a GitHub Release from that tag.
5. Upload `ScreenTime-Setup.exe` as a release asset.
6. Include concise release notes, supported OS/architecture, installation notes and the SHA-256 hash.
7. Test the downloaded installer on a clean Windows x64 machine before announcing the release.

Do not commit large compiled installers or runtime redistributables into the source tree. Attach them to GitHub Releases instead.

## Future platform packages

Linux RPM and macOS DMG packages should only be published after native platform support has been implemented and tested. The current non-Windows stubs are not distributable builds.
