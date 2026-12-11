//! Export everything that is stored into CSV or JSON files.
//! Files go to `Documents\ScreenTime Exports` and are never overwritten
//! silently: each export gets the current date and time in its name.

use crate::{apps, dates, platform, store};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

fn stamp() -> String {
    let (y, m, d, h) = platform::local_ymd_h();
    format!("{}-h{:02}", dates::key(y, m, d), h)
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn jstr(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

struct Snapshot {
    dir: PathBuf,
    over: HashMap<String, String>,
    days: Vec<(String, store::DayData)>,
}

fn snapshot(shared: &store::Shared) -> Snapshot {
    let (dir, today_key, today, over) = {
        let st = store::lock(shared);
        (
            st.dir.clone(),
            st.today_key.clone(),
            st.today.clone(),
            st.cat_override.clone(),
        )
    };
    let mut keys = store::list_days(&dir);
    if !keys.contains(&today_key) {
        keys.push(today_key.clone());
        keys.sort();
    }
    let days = keys
        .into_iter()
        .map(|k| {
            let d = if k == today_key {
                today.clone()
            } else {
                store::load_day(&dir, &k)
            };
            (k, d)
        })
        .collect();
    Snapshot { dir, over, days }
}

fn category_of(over: &HashMap<String, String>, exe: &str) -> String {
    over.get(exe)
        .cloned()
        .unwrap_or_else(|| apps::builtin(exe).1.to_string())
}

fn out_dir() -> std::io::Result<PathBuf> {
    let d = platform::export_dir();
    fs::create_dir_all(&d)?;
    Ok(d)
}

/// Writes usage, pickups and internet CSV files. Returns the folder and the
/// first file written (so Explorer can highlight it).
pub fn export_csv(shared: &store::Shared) -> std::io::Result<(PathBuf, PathBuf)> {
    let snap = snapshot(shared);
    let dir = out_dir()?;
    let st = stamp();

    let mut usage = String::from("date,hour,app,executable,category,seconds\n");
    let mut pick = String::from("date,hour,pickups\n");
    let mut net = String::from("date,hour,downloaded_bytes,uploaded_bytes\n");
    for (key, d) in &snap.days {
        let mut names: Vec<&String> = d.apps.keys().collect();
        names.sort();
        for exe in names {
            let (name, _) = apps::builtin(exe);
            let cat = category_of(&snap.over, exe);
            for (h, &s) in d.apps[exe].iter().enumerate() {
                if s > 0 {
                    usage.push_str(&format!(
                        "{key},{h},{},{},{},{s}\n",
                        csv_field(&name),
                        csv_field(exe),
                        csv_field(&cat)
                    ));
                }
            }
        }
        for h in 0..24 {
            if d.pickups[h] > 0 {
                pick.push_str(&format!("{key},{h},{}\n", d.pickups[h]));
            }
            if d.net_dn[h] > 0 || d.net_up[h] > 0 {
                net.push_str(&format!(
                    "{key},{h},{},{}\n",
                    d.net_dn[h] as u64 * 1024,
                    d.net_up[h] as u64 * 1024
                ));
            }
        }
    }
    let first = dir.join(format!("ScreenTime-app-usage-{st}.csv"));
    fs::write(&first, usage)?;
    fs::write(dir.join(format!("ScreenTime-pickups-{st}.csv")), pick)?;
    fs::write(dir.join(format!("ScreenTime-internet-{st}.csv")), net)?;
    let _ = &snap.dir;
    Ok((dir, first))
}

fn arr(a: &[u32; 24]) -> String {
    let v: Vec<String> = a.iter().map(|x| x.to_string()).collect();
    format!("[{}]", v.join(","))
}

/// Writes one JSON file with every day, app, pickup and internet figure.
pub fn export_json(shared: &store::Shared) -> std::io::Result<(PathBuf, PathBuf)> {
    let snap = snapshot(shared);
    let dir = out_dir()?;
    let mut o = String::from("{\n  \"generated_by\": \"Screen Time for Windows\",\n");
    o.push_str("  \"notes\": \"usage_seconds_by_hour and the internet arrays hold 24 values (hour 0 to 23). internet values are bytes.\",\n");
    o.push_str("  \"days\": [\n");
    for (i, (key, d)) in snap.days.iter().enumerate() {
        o.push_str(&format!(
            "    {{\n      \"date\": {},\n      \"apps\": [\n",
            jstr(key)
        ));
        let mut names: Vec<&String> = d.apps.keys().collect();
        names.sort();
        for (j, exe) in names.iter().enumerate() {
            let h = &d.apps[*exe];
            let (name, _) = apps::builtin(exe);
            o.push_str(&format!(
                "        {{\"app\": {}, \"executable\": {}, \"category\": {}, \"total_seconds\": {}, \"usage_seconds_by_hour\": {}}}{}\n",
                jstr(&name),
                jstr(exe),
                jstr(&category_of(&snap.over, exe)),
                h.iter().sum::<u32>(),
                arr(h),
                if j + 1 < names.len() { "," } else { "" }
            ));
        }
        let dn: Vec<u64> = d.net_dn.iter().map(|k| *k as u64 * 1024).collect();
        let up: Vec<u64> = d.net_up.iter().map(|k| *k as u64 * 1024).collect();
        let list = |v: &Vec<u64>| {
            format!(
                "[{}]",
                v.iter()
                    .map(|x| x.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            )
        };
        o.push_str(&format!(
            "      ],\n      \"pickups_by_hour\": {},\n      \"internet\": {{\"downloaded_bytes_by_hour\": {}, \"uploaded_bytes_by_hour\": {}}}\n    }}{}\n",
            arr(&d.pickups),
            list(&dn),
            list(&up),
            if i + 1 < snap.days.len() { "," } else { "" }
        ));
    }
    o.push_str("  ]\n}\n");
    let path = dir.join(format!("ScreenTime-export-{}.json", stamp()));
    fs::write(&path, o)?;
    Ok((dir, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_quoting() {
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("plain"), "plain");
    }

    #[test]
    fn json_escape() {
        assert_eq!(jstr("a\"b\\c"), "\"a\\\"b\\\\c\"");
    }
}
