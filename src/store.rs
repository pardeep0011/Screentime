//! Persistence. One tiny text file per day (`2026-12-09.tsv`) with lines of
//! `name<TAB>hour<TAB>value`, plus small settings files. Plain text keeps the
//! code small, is crash-safe (atomic rename) and opens in any editor.
//!
//! Day file rows:
//!   chrome.exe   9   120      seconds of use in hour 9
//!   __pickups__  9   2        pickups in hour 9
//!   __net_dn__   9   51200    kilobytes downloaded in hour 9
//!   __net_up__   9   1024     kilobytes uploaded in hour 9

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

pub const PICKUP: &str = "__pickups__";
pub const NET_DN: &str = "__net_dn__";
pub const NET_UP: &str = "__net_up__";

#[derive(Clone, Default)]
pub struct DayData {
    pub apps: HashMap<String, [u32; 24]>,
    pub pickups: [u32; 24],
    pub net_dn: [u32; 24], // KB
    pub net_up: [u32; 24], // KB
}

impl DayData {
    pub fn add(&mut self, exe: &str, hour: usize, secs: u32) {
        if let Some(h) = self.apps.get_mut(exe) {
            h[hour.min(23)] += secs;
        } else {
            let mut h = [0u32; 24];
            h[hour.min(23)] = secs;
            self.apps.insert(exe.to_string(), h);
        }
    }

    pub fn total_for(&self, exe: &str) -> u32 {
        self.apps.get(exe).map(|h| h.iter().sum()).unwrap_or(0)
    }
}

/// User preferences (persisted in settings.tsv).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    /// 0 = follow system, 1 = light, 2 = dark
    pub appearance: u8,
    /// 0 = bars, 1 = line, 2 = area, 3 = donut
    pub chart: u8,
    /// 0 = color by app, 1 = color by category
    pub group: u8,
    pub track_net: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            appearance: 0,
            chart: 0,
            group: 0,
            track_net: true,
        }
    }
}

pub struct State {
    pub dir: PathBuf,
    pub today_key: String,
    pub today: DayData,
    pub dirty: bool,
    /// exe -> daily limit in minutes
    pub limits: BTreeMap<String, u32>,
    /// exe -> category chosen by the user
    pub cat_override: HashMap<String, String>,
    /// exe -> full path of the program (used to read its icon)
    pub paths: HashMap<String, String>,
    /// exe -> 0xRRGGBB color that identifies the app everywhere
    pub colors: HashMap<String, u32>,
    pub settings: Settings,
}

pub type Shared = Arc<Mutex<State>>;

pub fn lock(s: &Shared) -> MutexGuard<'_, State> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

fn day_path(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.tsv"))
}

pub fn load_day(dir: &Path, key: &str) -> DayData {
    let mut d = DayData::default();
    let Ok(text) = fs::read_to_string(day_path(dir, key)) else {
        return d;
    };
    for line in text.lines() {
        let mut it = line.split('\t');
        let (Some(exe), Some(h), Some(s)) = (it.next(), it.next(), it.next()) else {
            continue;
        };
        let (Ok(h), Ok(s)) = (h.parse::<usize>(), s.parse::<u32>()) else {
            continue;
        };
        if h > 23 {
            continue;
        }
        match exe {
            PICKUP => d.pickups[h] += s,
            NET_DN => d.net_dn[h] += s,
            NET_UP => d.net_up[h] += s,
            _ => d.add(exe, h, s),
        }
    }
    d
}

/// All days that have a data file, as "YYYY-MM-DD" keys (oldest first).
pub fn list_days(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    let key = name.strip_suffix(".tsv")?;
                    crate::dates::parse_key(key)?;
                    Some(key.to_string())
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn write_atomic(path: &Path, contents: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, contents)?;
    fs::rename(&tmp, path)
}

pub fn save_day(dir: &Path, key: &str, d: &DayData) {
    let mut out = String::with_capacity(d.apps.len() * 48 + 64);
    let mut names: Vec<&String> = d.apps.keys().collect();
    names.sort();
    for exe in names {
        for (h, &s) in d.apps[exe].iter().enumerate() {
            if s > 0 {
                out.push_str(&format!("{exe}\t{h}\t{s}\n"));
            }
        }
    }
    for (name, arr) in [
        (PICKUP, &d.pickups),
        (NET_DN, &d.net_dn),
        (NET_UP, &d.net_up),
    ] {
        for (h, &v) in arr.iter().enumerate() {
            if v > 0 {
                out.push_str(&format!("{name}\t{h}\t{v}\n"));
            }
        }
    }
    let _ = write_atomic(&day_path(dir, key), &out);
}

fn load_pairs(path: &Path) -> Vec<(String, String)> {
    let Ok(text) = fs::read_to_string(path) else {
        return vec![];
    };
    text.lines()
        .filter_map(|l| {
            let (a, b) = l.split_once('\t')?;
            Some((a.to_string(), b.trim().to_string()))
        })
        .collect()
}

fn save_pairs<'a>(path: &Path, rows: impl Iterator<Item = (&'a String, String)>) {
    let s: String = rows.map(|(a, b)| format!("{a}\t{b}\n")).collect();
    let _ = write_atomic(path, &s);
}

pub fn load_limits(dir: &Path) -> BTreeMap<String, u32> {
    load_pairs(&dir.join("limits.tsv"))
        .into_iter()
        .filter_map(|(e, m)| Some((e, m.parse::<u32>().ok().filter(|m| *m > 0)?)))
        .collect()
}

pub fn save_limits(dir: &Path, l: &BTreeMap<String, u32>) {
    save_pairs(
        &dir.join("limits.tsv"),
        l.iter().map(|(e, m)| (e, m.to_string())),
    );
}

pub fn load_categories(dir: &Path) -> HashMap<String, String> {
    load_pairs(&dir.join("categories.tsv"))
        .into_iter()
        .filter(|(_, c)| crate::apps::is_category(c))
        .collect()
}

pub fn save_categories(dir: &Path, c: &HashMap<String, String>) {
    let mut rows: Vec<_> = c.iter().collect();
    rows.sort();
    save_pairs(
        &dir.join("categories.tsv"),
        rows.into_iter().map(|(e, c)| (e, c.clone())),
    );
}

pub fn load_paths(dir: &Path) -> HashMap<String, String> {
    load_pairs(&dir.join("paths.tsv")).into_iter().collect()
}

pub fn save_paths(dir: &Path, p: &HashMap<String, String>) {
    let mut rows: Vec<_> = p.iter().collect();
    rows.sort();
    save_pairs(
        &dir.join("paths.tsv"),
        rows.into_iter().map(|(e, p)| (e, p.clone())),
    );
}

pub fn load_colors(dir: &Path) -> HashMap<String, u32> {
    load_pairs(&dir.join("colors.tsv"))
        .into_iter()
        .filter_map(|(e, c)| Some((e, u32::from_str_radix(c.trim_start_matches('#'), 16).ok()?)))
        .collect()
}

pub fn save_colors(dir: &Path, c: &HashMap<String, u32>) {
    let mut rows: Vec<_> = c.iter().collect();
    rows.sort();
    save_pairs(
        &dir.join("colors.tsv"),
        rows.into_iter().map(|(e, c)| (e, format!("{c:06x}"))),
    );
}

pub fn load_settings(dir: &Path) -> Settings {
    let mut s = Settings::default();
    for (k, v) in load_pairs(&dir.join("settings.tsv")) {
        let n: u8 = v.parse().unwrap_or(0);
        match k.as_str() {
            "appearance" if n <= 2 => s.appearance = n,
            "chart" if n <= 3 => s.chart = n,
            "group" if n <= 1 => s.group = n,
            "track_net" => s.track_net = n != 0,
            _ => {}
        }
    }
    s
}

pub fn save_settings(dir: &Path, s: &Settings) {
    let rows = [
        ("appearance".to_string(), s.appearance.to_string()),
        ("chart".to_string(), s.chart.to_string()),
        ("group".to_string(), s.group.to_string()),
        ("track_net".to_string(), (s.track_net as u8).to_string()),
    ];
    save_pairs(
        &dir.join("settings.tsv"),
        rows.iter().map(|(a, b)| (a, b.clone())),
    );
}

/// Gives every app its own stable color: a well-known brand color if there is
/// one, otherwise the next palette color nobody else is using yet.
pub fn color_for(st: &mut State, exe: &str) -> u32 {
    if let Some(&c) = st.colors.get(exe) {
        return c;
    }
    let used: HashSet<u32> = st.colors.values().copied().collect();
    let c = crate::apps::brand_color(exe)
        .filter(|c| !used.contains(c))
        .or_else(|| {
            crate::apps::PALETTE
                .iter()
                .copied()
                .find(|c| !used.contains(c))
        })
        .unwrap_or_else(|| {
            let h = exe
                .bytes()
                .fold(7usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
            crate::apps::PALETTE[h % crate::apps::PALETTE.len()]
        });
    st.colors.insert(exe.to_string(), c);
    save_colors(&st.dir, &st.colors);
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("st-test-{tag}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn roundtrip() {
        let dir = tmpdir("rt");
        let mut d = DayData::default();
        d.add("chrome.exe", 9, 120);
        d.add("chrome.exe", 10, 30);
        d.pickups[9] = 2;
        d.net_dn[9] = 5000;
        d.net_up[10] = 70;
        save_day(&dir, "2026-12-09", &d);
        let back = load_day(&dir, "2026-12-09");
        assert_eq!(back.total_for("chrome.exe"), 150);
        assert_eq!(back.pickups[9], 2);
        assert_eq!(back.net_dn[9], 5000);
        assert_eq!(back.net_up[10], 70);
        assert_eq!(list_days(&dir), vec!["2026-12-09".to_string()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_roundtrip() {
        let dir = tmpdir("set");
        let s = Settings {
            appearance: 2,
            chart: 3,
            group: 1,
            track_net: false,
        };
        save_settings(&dir, &s);
        assert_eq!(load_settings(&dir), s);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn colors_are_distinct() {
        let dir = tmpdir("col");
        let mut st = State {
            dir: dir.clone(),
            today_key: String::new(),
            today: DayData::default(),
            dirty: false,
            limits: BTreeMap::new(),
            cat_override: HashMap::new(),
            paths: HashMap::new(),
            colors: HashMap::new(),
            settings: Settings::default(),
        };
        let a = color_for(&mut st, "aaa.exe");
        let b = color_for(&mut st, "bbb.exe");
        assert_ne!(a, b);
        assert_eq!(a, color_for(&mut st, "aaa.exe"), "color must be stable");
        assert_eq!(load_colors(&dir).get("bbb.exe"), Some(&b));
        let _ = fs::remove_dir_all(&dir);
    }
}
