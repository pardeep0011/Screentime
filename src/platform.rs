//! OS-specific helpers. The Windows half uses a handful of tiny Win32 calls
//! (no COM, no WinRT, no heavy crates). The non-Windows half is a stub that
//! lets the rest of the program be developed and tested on Linux/macOS.

use crate::gfx::Icon;
use std::path::PathBuf;

pub const WINDOW_CLASS: &str = "ScreenTimeRsWindow";
/// Posted to the running instance when the user launches the exe again.
pub const WM_SHOW_REQUEST: u32 = 0x8000 + 1;

// ---------------------------------------------------------------- Windows --
#[cfg(windows)]
mod imp {
    use super::{Icon, PathBuf, WINDOW_CLASS, WM_SHOW_REQUEST};
    use std::ffi::c_void;
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, SYSTEMTIME,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        FreeMibTable, GetIfTable2, IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, MIB_IF_TABLE2,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetTickCount};
    use windows_sys::Win32::System::Threading::{
        CreateMutexW, GetCurrentProcess, OpenProcess, QueryFullProcessImageNameW,
        SetProcessWorkingSetSize, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, DestroyIcon, FindWindowW, GetForegroundWindow, GetIconInfo,
        GetWindowThreadProcessId, MessageBoxW, PostMessageW, PrivateExtractIconsW, HICON, ICONINFO,
        MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MB_TOPMOST,
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const IF_TYPE_WWANPP: u32 = 243;
    const IF_TYPE_WWANPP2: u32 = 244;

    pub fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Local (year, month, day, hour).
    pub fn local_ymd_h() -> (i32, u32, u32, u32) {
        let mut st = SYSTEMTIME {
            wYear: 0,
            wMonth: 0,
            wDayOfWeek: 0,
            wDay: 0,
            wHour: 0,
            wMinute: 0,
            wSecond: 0,
            wMilliseconds: 0,
        };
        unsafe { GetLocalTime(&mut st) };
        (
            st.wYear as i32,
            st.wMonth as u32,
            st.wDay as u32,
            st.wHour as u32,
        )
    }

    /// Seconds since the last keyboard/mouse input.
    pub fn idle_secs() -> u64 {
        let mut li = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        unsafe {
            if GetLastInputInfo(&mut li) == 0 {
                return 0;
            }
            (GetTickCount().wrapping_sub(li.dwTime) / 1000) as u64
        }
    }

    /// (lower-cased file name like "chrome.exe", full path if readable) of the
    /// program that owns the foreground window.
    pub fn foreground_app() -> Option<(String, Option<String>)> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if (hwnd as usize) == 0 {
                return None;
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 {
                return None;
            }
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if (h as usize) == 0 {
                // Elevated / protected process we are not allowed to inspect.
                return Some(("(protected app)".to_string(), None));
            }
            let mut buf = [0u16; 520];
            let mut len: u32 = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(h);
            if ok == 0 || len == 0 {
                return None;
            }
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            let name = full
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or("")
                .trim()
                .to_lowercase();
            if name.is_empty() {
                None
            } else {
                Some((name, Some(full)))
            }
        }
    }

    /// Byte counters per real network adapter (Wi-Fi, Ethernet, mobile):
    /// (adapter id, bytes downloaded, bytes uploaded) since the adapter came
    /// up. Virtual adapters are skipped so traffic is not counted twice.
    pub fn net_counters() -> Option<Vec<(u64, u64, u64)>> {
        unsafe {
            let mut table: *mut MIB_IF_TABLE2 = null_mut();
            if GetIfTable2(&mut table) != 0 || table.is_null() {
                return None;
            }
            let n = (*table).NumEntries as usize;
            let rows = (*table).Table.as_ptr();
            let mut out = Vec::new();
            for i in 0..n {
                let r = &*rows.add(i);
                let real_kind = r.Type == IF_TYPE_ETHERNET_CSMACD
                    || r.Type == IF_TYPE_IEEE80211
                    || r.Type == IF_TYPE_WWANPP
                    || r.Type == IF_TYPE_WWANPP2;
                let hardware = (r.InterfaceAndOperStatusFlags._bitfield & 1) != 0;
                if real_kind && hardware && r.OperStatus == IfOperStatusUp {
                    out.push((r.InterfaceIndex as u64, r.InOctets, r.OutOctets));
                }
            }
            FreeMibTable(table as *const c_void);
            Some(out)
        }
    }

    /// Reads the program's own icon (largest available up to 64px).
    pub fn load_icon(path: &str) -> Option<Icon> {
        unsafe {
            let wpath = wide(path);
            for size in [64, 32] {
                let mut hicon: HICON = null_mut();
                let mut id: u32 = 0;
                let n =
                    PrivateExtractIconsW(wpath.as_ptr(), 0, size, size, &mut hicon, &mut id, 1, 0);
                if n == 0 || n == u32::MAX || hicon.is_null() {
                    continue;
                }
                let icon = hicon_to_icon(hicon);
                DestroyIcon(hicon);
                if icon.is_some() {
                    return icon;
                }
            }
            None
        }
    }

    unsafe fn dib_bits(hbm: *mut c_void, w: i32, h: i32) -> Option<Vec<u32>> {
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut buf = vec![0u32; (w * h) as usize];
        let hdc = GetDC(null_mut());
        let lines = GetDIBits(
            hdc,
            hbm,
            0,
            h as u32,
            buf.as_mut_ptr() as *mut c_void,
            &mut bmi,
            DIB_RGB_COLORS,
        );
        ReleaseDC(null_mut(), hdc);
        if lines == 0 {
            None
        } else {
            Some(buf)
        }
    }

    unsafe fn hicon_to_icon(hicon: HICON) -> Option<Icon> {
        let mut ii: ICONINFO = std::mem::zeroed();
        if GetIconInfo(hicon, &mut ii) == 0 {
            return None;
        }
        let result = (|| {
            if ii.hbmColor.is_null() {
                return None; // old black-and-white icon, not worth showing
            }
            let mut bm: BITMAP = std::mem::zeroed();
            if GetObjectW(
                ii.hbmColor,
                std::mem::size_of::<BITMAP>() as i32,
                &mut bm as *mut _ as *mut c_void,
            ) == 0
            {
                return None;
            }
            let (w, h) = (bm.bmWidth, bm.bmHeight);
            if w <= 0 || h <= 0 || w > 512 || h > 512 {
                return None;
            }
            let mut px = dib_bits(ii.hbmColor, w, h)?;
            let has_alpha = px.iter().any(|p| (p >> 24) != 0);
            if !has_alpha {
                // Older icon without an alpha channel: use its AND-mask instead.
                let mask = if ii.hbmMask.is_null() {
                    None
                } else {
                    dib_bits(ii.hbmMask, w, h)
                };
                for (i, p) in px.iter_mut().enumerate() {
                    let transparent = mask
                        .as_ref()
                        .map(|m| (m[i] & 0x00ff_ffff) != 0)
                        .unwrap_or(false);
                    *p = (*p & 0x00ff_ffff) | if transparent { 0 } else { 0xff00_0000 };
                }
            }
            if px.iter().all(|p| (p >> 24) == 0) {
                return None;
            }
            Some(Icon {
                w: w as usize,
                h: h as usize,
                px,
            })
        })();
        if !ii.hbmColor.is_null() {
            DeleteObject(ii.hbmColor);
        }
        if !ii.hbmMask.is_null() {
            DeleteObject(ii.hbmMask);
        }
        result
    }

    /// Hands freed memory pages back to Windows so Task Manager shows only
    /// what the app really needs right now.
    pub fn trim_memory() {
        unsafe {
            SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }

    pub fn data_dir() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
            .unwrap_or_else(std::env::temp_dir);
        base.join("ScreenTime")
    }

    /// Folder where exports are written: Documents\ScreenTime Exports.
    pub fn export_dir() -> PathBuf {
        let home = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let docs = home.join("Documents");
        let base = if docs.is_dir() { docs } else { home };
        base.join("ScreenTime Exports")
    }

    /// Opens Explorer with the file highlighted.
    pub fn reveal_in_explorer(path: &std::path::Path) {
        let _ = Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }

    /// True if this is the first running copy. The mutex handle is kept for
    /// the lifetime of the process on purpose (never closed).
    pub fn single_instance() -> bool {
        let name = wide("Local\\ScreenTimeRsSingleInstance");
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if (h as usize) == 0 {
                return true; // could not check; better to run than to refuse
            }
            GetLastError() != ERROR_ALREADY_EXISTS
        }
    }

    /// Asks the already-running copy to show its window.
    pub fn show_existing_instance() {
        let class = wide(WINDOW_CLASS);
        unsafe {
            let hwnd = FindWindowW(class.as_ptr(), std::ptr::null());
            if (hwnd as usize) != 0 {
                // We were just launched by the user, so we may hand them the foreground.
                AllowSetForegroundWindow(u32::MAX); // ASFW_ANY
                PostMessageW(hwnd, WM_SHOW_REQUEST, 0, 0);
            }
        }
    }

    /// Non-blocking popup (runs on its own short-lived thread).
    pub fn notify(title: &str, msg: &str) {
        let (t, m) = (wide(title), wide(msg));
        let _ = std::thread::Builder::new()
            .stack_size(128 * 1024)
            .spawn(move || unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    m.as_ptr(),
                    t.as_ptr(),
                    MB_OK | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND,
                );
            });
    }

    pub fn autostart_get() -> bool {
        Command::new("reg")
            .args(["query", RUN_KEY, "/v", "ScreenTime"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    pub fn autostart_set(on: bool) -> bool {
        let mut cmd = Command::new("reg");
        if on {
            let exe = match std::env::current_exe() {
                Ok(p) => p,
                Err(_) => return false,
            };
            let value = format!("\"{}\" --background", exe.display());
            cmd.args([
                "add",
                RUN_KEY,
                "/v",
                "ScreenTime",
                "/t",
                "REG_SZ",
                "/d",
                &value,
                "/f",
            ]);
        } else {
            cmd.args(["delete", RUN_KEY, "/v", "ScreenTime", "/f"]);
        }
        cmd.creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}

// ------------------------------------------------------------ non-Windows --
#[cfg(not(windows))]
mod imp {
    use super::{Icon, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    pub fn local_ymd_h() -> (i32, u32, u32, u32) {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let days = secs.div_euclid(86_400);
        let hour = (secs.rem_euclid(86_400) / 3600) as u32;
        let (y, m, d) = crate::dates::civil_from_days(days);
        (y, m, d, hour)
    }

    pub fn idle_secs() -> u64 {
        0
    }

    /// For development: set SCREENTIME_FAKE_EXE=code.exe to simulate a foreground app.
    pub fn foreground_app() -> Option<(String, Option<String>)> {
        let exe = std::env::var("SCREENTIME_FAKE_EXE")
            .ok()
            .filter(|s| !s.is_empty())?;
        Some((exe.clone(), Some(format!("/fake/{exe}"))))
    }

    /// Linux development stand-in: counters from /proc/net/dev (skips loopback).
    pub fn net_counters() -> Option<Vec<(u64, u64, u64)>> {
        let text = std::fs::read_to_string("/proc/net/dev").ok()?;
        let mut out = Vec::new();
        for (i, line) in text.lines().skip(2).enumerate() {
            let (name, rest) = line.split_once(':')?;
            if name.trim() == "lo" {
                continue;
            }
            let f: Vec<u64> = rest
                .split_whitespace()
                .filter_map(|v| v.parse().ok())
                .collect();
            if f.len() >= 9 {
                out.push((i as u64, f[0], f[8]));
            }
        }
        Some(out)
    }

    /// Development stand-in: a synthetic icon when SCREENTIME_FAKE_ICONS=1,
    /// so the icon drawing code can be checked without Windows.
    pub fn load_icon(path: &str) -> Option<Icon> {
        std::env::var("SCREENTIME_FAKE_ICONS").ok()?;
        let seed = path
            .bytes()
            .fold(5u32, |a, b| a.wrapping_mul(33).wrapping_add(b as u32));
        let (w, h) = (48usize, 48usize);
        let mut px = vec![0u32; w * h];
        let (r, g, b) = (
            (seed & 255) as f32,
            ((seed >> 8) & 255) as f32,
            ((seed >> 16) & 255) as f32,
        );
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = (x as f32 - 23.5, y as f32 - 23.5);
                if dx * dx + dy * dy < 22.0 * 22.0 {
                    let t = y as f32 / h as f32;
                    let c = |v: f32| ((v * (1.0 - t * 0.5)) as u32).min(255);
                    px[y * w + x] = 0xff00_0000 | (c(r) << 16) | (c(g) << 8) | c(b);
                }
            }
        }
        Some(Icon { w, h, px })
    }

    pub fn trim_memory() {}

    pub fn data_dir() -> PathBuf {
        if let Some(d) = std::env::var_os("SCREENTIME_DIR") {
            return PathBuf::from(d);
        }
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        home.join(".local/share/screentime")
    }

    pub fn export_dir() -> PathBuf {
        if let Some(d) = std::env::var_os("SCREENTIME_EXPORT_DIR") {
            return PathBuf::from(d);
        }
        std::env::temp_dir().join("ScreenTime Exports")
    }

    pub fn reveal_in_explorer(_path: &std::path::Path) {}
    pub fn single_instance() -> bool {
        true
    }
    pub fn show_existing_instance() {}
    pub fn notify(title: &str, msg: &str) {
        eprintln!("[notify] {title}: {msg}");
    }
    pub fn autostart_get() -> bool {
        false
    }
    pub fn autostart_set(_on: bool) -> bool {
        false
    }
}

pub use imp::*;
