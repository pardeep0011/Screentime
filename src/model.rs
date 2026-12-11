//! Turns stored day files into what the UI shows (names, categories, ranges).

use crate::{apps, dates, store};
use std::collections::HashMap;
use store::{DayData, Shared};

#[derive(Clone)]
pub struct AppDay {
    pub exe: String,
    pub name: String,
    pub cat: String,
    pub color: u32,
    pub h: [u32; 24],
}

impl AppDay {
    pub fn total(&self) -> u32 {
        self.h.iter().sum()
    }
}

#[derive(Clone, Default)]
pub struct DayView {
    pub days: i64, // days since 1970-01-01
    pub pickups: [u32; 24],
    pub net_dn: [u32; 24], // KB
    pub net_up: [u32; 24], // KB
    pub apps: Vec<AppDay>,
}

pub struct Model {
    shared: Shared,
    /// Finished days never change, so keep them in memory instead of re-reading files.
    cache: HashMap<i64, DayData>,
}

impl Model {
    pub fn new(shared: Shared) -> Model {
        Model {
            shared,
            cache: HashMap::new(),
        }
    }

    pub fn range(&mut self, from: i64, to: i64) -> Vec<DayView> {
        let (dir, today_key, today, over) = {
            let st = store::lock(&self.shared);
            (
                st.dir.clone(),
                st.today_key.clone(),
                st.today.clone(),
                st.cat_override.clone(),
            )
        };
        let mut st = store::lock(&self.shared);
        let today_days = dates::parse_key(&today_key).unwrap_or(i64::MAX);
        if self.cache.len() > 120 {
            self.cache.clear();
        }
        let mut out = Vec::new();
        for day in from..=to {
            let data = if day == today_days {
                today.clone()
            } else {
                self.cache
                    .entry(day)
                    .or_insert_with(|| store::load_day(&dir, &dates::key_from_days(day)))
                    .clone()
            };
            let mut apps_v: Vec<AppDay> = data
                .apps
                .iter()
                .filter(|(_, h)| h.iter().any(|&v| v > 0))
                .map(|(exe, h)| {
                    let (name, cat) = apps::builtin(exe);
                    let cat = over.get(exe).cloned().unwrap_or_else(|| cat.to_string());
                    let color = store::color_for(&mut st, exe);
                    AppDay {
                        exe: exe.clone(),
                        name,
                        cat,
                        color,
                        h: *h,
                    }
                })
                .collect();
            apps_v.sort_by(|a, b| a.exe.cmp(&b.exe));
            out.push(DayView {
                days: day,
                pickups: data.pickups,
                net_dn: data.net_dn,
                net_up: data.net_up,
                apps: apps_v,
            });
        }
        out
    }

    /// Per-app seconds used today (live, from memory).
    pub fn used_today(&self) -> HashMap<String, u32> {
        let st = store::lock(&self.shared);
        st.today
            .apps
            .iter()
            .map(|(e, h)| (e.clone(), h.iter().sum()))
            .collect()
    }
}
