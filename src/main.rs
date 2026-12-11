// No console window on Windows; the UI is the native Screen Time window.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod apps;
mod dates;
mod export;
mod gfx;
mod model;
mod platform;
mod store;
mod ui;
mod win;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// No keyboard/mouse input for this long => the user is away, stop counting.
pub const IDLE_LIMIT_SECS: u64 = 10 * 60;
const TICK: Duration = Duration::from_secs(1);
const FLUSH_EVERY: Duration = Duration::from_secs(30);
/// A gap longer than this between ticks means the PC slept; do not count it.
const MAX_GAP_SECS: f32 = 5.0;

fn load_state() -> store::State {
    let dir = platform::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let (y, m, d, _) = platform::local_ymd_h();
    let today_key = dates::key(y, m, d);
    store::State {
        today: store::load_day(&dir, &today_key),
        today_key,
        dirty: false,
        limits: store::load_limits(&dir),
        cat_override: store::load_categories(&dir),
        paths: store::load_paths(&dir),
        colors: store::load_colors(&dir),
        settings: store::load_settings(&dir),
        dir,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let background = args.iter().any(|a| a == "--background");

    // Development helper (non-Windows only): render every screen to image files.
    #[cfg(not(windows))]
    if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        let out = args.get(i + 1).cloned().unwrap_or_else(|| ".".into());
        win::snapshot(Arc::new(Mutex::new(load_state())), &out);
        return;
    }

    // Single instance: a second launch just asks the running copy to show its window.
    if !platform::single_instance() {
        if !background {
            platform::show_existing_instance();
        }
        return;
    }

    let shared: store::Shared = Arc::new(Mutex::new(load_state()));
    {
        let sh = shared.clone();
        let _ = std::thread::Builder::new()
            .name("tracker".into())
            .stack_size(256 * 1024)
            .spawn(move || track(sh));
    }
    // Runs the window's message loop (blocks). With --background it starts hidden.
    win::run(shared, !background);
}

fn track(shared: store::Shared) {
    let mut last = Instant::now();
    let mut last_flush = Instant::now();
    let mut carry = 0f32;
    let mut away = false; // true after idle/lock/sleep => next activity is a "pickup"
    let mut notified: HashSet<String> = HashSet::new();
    // internet usage: previous counter per adapter + sub-kilobyte remainders
    let mut net_prev: HashMap<u64, (u64, u64)> = HashMap::new();
    let mut net_rem = (0u64, 0u64);

    loop {
        std::thread::sleep(TICK);
        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f32();
        last = now;

        let (y, m, d, hour) = platform::local_ymd_h();
        let key = dates::key(y, m, d);

        // Day rollover: save yesterday, start a fresh day.
        let track_net = {
            let mut st = store::lock(&shared);
            if st.today_key != key {
                store::save_day(&st.dir, &st.today_key, &st.today);
                st.today = store::DayData::default();
                st.today_key = key;
                st.dirty = false;
                notified.clear();
            }
            st.settings.track_net
        };

        if dt > MAX_GAP_SECS {
            // Computer was asleep / suspended: drop the gap.
            away = true;
            carry = 0.0;
            net_prev.clear();
            continue;
        }

        // ---- internet usage (counts all traffic, even while you are away) ----
        if track_net {
            if let Some(now_counters) = platform::net_counters() {
                let (mut dn, mut up) = (0u64, 0u64);
                let mut cur: HashMap<u64, (u64, u64)> = HashMap::new();
                for (id, rx, tx) in now_counters {
                    // An adapter seen for the first time only sets a baseline,
                    // otherwise its lifetime total would show up as one spike.
                    if let Some(&(prx, ptx)) = net_prev.get(&id) {
                        dn += rx.saturating_sub(prx);
                        up += tx.saturating_sub(ptx);
                    }
                    cur.insert(id, (rx, tx));
                }
                net_prev = cur;
                net_rem.0 += dn;
                net_rem.1 += up;
                let (kd, ku) = (net_rem.0 / 1024, net_rem.1 / 1024);
                if kd > 0 || ku > 0 {
                    net_rem.0 %= 1024;
                    net_rem.1 %= 1024;
                    let mut st = store::lock(&shared);
                    let h = hour as usize;
                    st.today.net_dn[h] = st.today.net_dn[h].saturating_add(kd as u32);
                    st.today.net_up[h] = st.today.net_up[h].saturating_add(ku as u32);
                    st.dirty = true;
                }
            }
        } else {
            net_prev.clear();
        }

        // ---- screen time ----
        let mut counted: Option<(String, Option<String>)> = None;
        if platform::idle_secs() >= IDLE_LIMIT_SECS {
            away = true;
        } else {
            match platform::foreground_app() {
                Some((exe, _)) if exe == "lockapp.exe" || exe == "logonui.exe" => {
                    away = true;
                }
                Some((exe, _)) if exe == "screentime.exe" => {
                    // Never record ScreenTime itself as user activity.
                }
                Some(app) => counted = Some(app),
                None => {}
            }
        }

        if let Some((exe, path)) = counted {
            carry += dt;
            let whole = carry as u32;
            carry -= whole as f32;

            let mut st = store::lock(&shared);
            if away {
                st.today.pickups[hour as usize] += 1;
                away = false;
            }
            if whole > 0 {
                st.today.add(&exe, hour as usize, whole);
                st.dirty = true;
            }
            // Remember where the program lives so its icon can be shown.
            if let Some(p) = path {
                if st.paths.get(&exe) != Some(&p) {
                    st.paths.insert(exe.clone(), p);
                    store::save_paths(&st.dir, &st.paths);
                }
            }
            if let Some(&limit) = st.limits.get(&exe) {
                if st.today.total_for(&exe) >= limit * 60 && notified.insert(exe.clone()) {
                    let name = apps::builtin(&exe).0;
                    drop(st);
                    platform::notify(
                        "Screen Time",
                        &format!("You've reached your daily limit of {limit} min for {name}."),
                    );
                }
            }
        }

        if last_flush.elapsed() >= FLUSH_EVERY {
            last_flush = Instant::now();
            platform::trim_memory();
            let snapshot = {
                let mut st = store::lock(&shared);
                if st.dirty {
                    st.dirty = false;
                    Some((st.dir.clone(), st.today_key.clone(), st.today.clone()))
                } else {
                    None
                }
            };
            if let Some((dir, key, data)) = snapshot {
                store::save_day(&dir, &key, &data);
            }
        }
    }
}
