# ScreenTime v0.3 memory optimization patch

This patch preserves the existing tracking, charts, themes, notifications,
exports, icon display, and background behavior. It changes memory ownership
and cache limits only.

## Changes

1. **One framebuffer on Windows.** `Canvas` can now borrow a caller-owned pixel
   buffer. The Windows renderer creates its Canvas over the DIB section, so it
   no longer allocates a second `Vec<u32>` or copies the whole frame into the
   DIB on every render. Headless rendering and tests still use an owned buffer.
2. **Bounded glyph cache.** The glyph bitmap cache is capped at 512 entries
   (previously it could reach roughly 1,501 entries before being cleared).
   Glyphs are rasterized again if they have been evicted. Text rendering is
   unchanged.
3. **Bounded application icon cache.** The UI icon cache is cleared at 64
   entries. Icons are loaded again when needed. Real icons and fallback tiles
   remain supported.
4. **Capacity reuse.** The owned Canvas resize path now resizes its vector
   instead of allocating a new vector each time.

## Important lifetime rule

The Windows `Canvas` borrows the DIB's pixel pointer. The window code must drop
`Canvas` before destroying or replacing the DIB. The resize and hide paths in
this patch enforce that order. Do not retain the borrowed Canvas beyond the
lifetime of its DIB.

## Validation status

The source archive was modified in this environment, but Rust tooling (`cargo`,
`rustc`, and `rustfmt`) is not installed here. Therefore this patch has **not**
been compiled or runtime-tested. Build and test it on Windows before replacing
your working copy. In particular, validate resize, hide/show, DPI changes,
animations, and all UI screens.

## Build on Windows

From the project directory in PowerShell:

```powershell
cargo fmt --check
cargo test
cargo build --release
```

## Measure all three memory values

Run the release build, then run this in PowerShell while the window is visible
and again with `--background`:

```powershell
$p = Get-Process screentime
$privateWs = (Get-Counter '\Process(screentime*)\Working Set - Private').CounterSamples |
    Where-Object { $_.InstanceName -like 'screentime*' } |
    Select-Object -First 1 -ExpandProperty CookedValue

[pscustomobject]@{
    WorkingSetMB        = [math]::Round($p.WorkingSet64 / 1MB, 2)
    PrivateWorkingSetMB = if ($privateWs) { [math]::Round($privateWs / 1MB, 2) } else { 'Use PerfMon' }
    PrivateBytesMB      = [math]::Round($p.PrivateMemorySize64 / 1MB, 2)
}
```

If the counter path does not resolve on your Windows language/version, use
Performance Monitor's **Process > Working Set - Private** counter for the
`screentime` process instance. `Private Bytes` is committed private memory,
not the same as resident RAM. Windows may also retain shared image pages and
kernel/GDI allocations that are not controlled by Rust's allocator.

A hard 6 MB ceiling for every metric while a full-size native UI is visible is
not guaranteed by these source changes. The DIB itself uses 4 bytes per pixel
(about 1.98 MiB at 960 x 540), before process code, fonts, icons, and Windows
resources. The purpose of this patch is to remove avoidable duplication and
bound the largest application-owned caches, then measure the remaining floor.
