//! The Screen Time window contents, drawn directly with the software
//! renderer (no browser, no web view, no GUI toolkit). Immediate-mode style:
//! every frame the layout is recomputed and each clickable region is
//! registered as a "hit". Platform independent; win.rs only feeds it events.

use crate::gfx::*;
use crate::model::{DayView, Model};
use crate::{apps, dates, export, platform, store};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::time::{Duration, Instant};

const SIDE: f32 = 200.0;
/// Height of the invisible strip at the top that drags the window.
pub const CAPTION_H: f32 = 30.0;
/// Corner radius of the window.
pub const CORNER: f32 = 14.0;
const CHART_H: f32 = 176.0;
const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const LIMIT_STEPS: [u32; 16] = [
    0, 5, 10, 15, 30, 45, 60, 90, 120, 150, 180, 240, 300, 360, 480, 720,
];
const OTHER_GREY: Color = rgb(0x8e8e93);
const DOWN_BLUE: Color = rgb(0x0a84ff);
const UP_ORANGE: Color = rgb(0xff9f0a);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    Usage,
    Pickups,
    Internet,
    Limits,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Day,
    Week,
}

/// Things the window shell has to do for us (the traffic-light buttons).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum WinCmd {
    Close,
    Minimize,
    Zoom,
}

#[derive(Clone, PartialEq, Debug)]
enum Act {
    Nav(View),
    SetMode(Mode),
    Prev,
    Next,
    More,
    OpenApp(String),
    Bar(usize),
    AddLimit,
    Autostart,
    ToggleNet,
    SetAppearance(u8),
    SetChart(u8),
    SetGroup(u8),
    ExportCsv,
    ExportJson,
    Quit,
    Win(WinCmd),
    MMinus,
    MPlus,
    MCatPrev,
    MCatNext,
    MSave,
    MCancel,
    MRemove,
    Pick(String),
    Nothing,
}

#[derive(Clone)]
enum Modal {
    Limit {
        exe: String,
        name: String,
        minutes: u32,
        cat: usize,
        had_limit: bool,
    },
    Picker {
        apps: Vec<(String, String)>,
    },
}

#[derive(Clone, Copy)]
pub struct Theme {
    bg: Color,
    side: Color,
    card: Color,
    line: Color,
    txt: Color,
    sub: Color,
    sel: Color,
    seg: Color,
    segsel: Color,
    grid: Color,
    track: Color,
}

impl Theme {
    pub fn light() -> Theme {
        Theme {
            bg: rgb(0xf5f5f7),
            side: rgb(0xececf0),
            card: rgb(0xffffff),
            line: rgb(0xe3e3e8),
            txt: rgb(0x1d1d1f),
            sub: rgb(0x86868b),
            sel: rgb(0x0a84ff),
            seg: rgb(0xe3e3e8),
            segsel: rgb(0xffffff),
            grid: rgb(0xe8e8ed),
            track: rgb(0xececf0),
        }
    }
    pub fn dark() -> Theme {
        Theme {
            bg: rgb(0x1e1e1e),
            side: rgb(0x2a2a2c),
            card: rgb(0x2c2c2e),
            line: rgb(0x3a3a3c),
            txt: rgb(0xf5f5f7),
            sub: rgb(0x98989d),
            sel: rgb(0x0a84ff),
            seg: rgb(0x3a3a3c),
            segsel: rgb(0x636366),
            grid: rgb(0x3a3a3c),
            track: rgb(0x3a3a3c),
        }
    }
}

pub fn cat_color(cat: &str) -> Color {
    match cat {
        "Productivity & Finance" => rgb(0x0a84ff),
        "Social" => rgb(0xff9f0a),
        "Entertainment" => rgb(0xff375f),
        "Creativity" => rgb(0xbf5af2),
        "Information & Reading" => rgb(0x30b0c7),
        "Games" => rgb(0x30d158),
        "Utilities" => rgb(0x8e8e93),
        _ => rgb(0x636366),
    }
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [l(a[0], b[0]), l(a[1], b[1]), l(a[2], b[2]), l(a[3], b[3])]
}

pub fn fmt(secs: f32) -> String {
    let s = secs.round() as u32;
    if s < 60 {
        return format!("{s}s");
    }
    let m = s / 60;
    if m < 60 {
        return format!("{m}m");
    }
    let (h, r) = (m / 60, m % 60);
    if r > 0 {
        format!("{h}h {r}m")
    } else {
        format!("{h}h")
    }
}

fn fmt_axis(secs: f32) -> String {
    if secs >= 3600.0 {
        format!("{}h", (secs / 3600.0).round() as u32)
    } else {
        format!("{}m", (secs / 60.0).round() as u32)
    }
}

/// Kilobytes -> "850 KB", "12.4 MB", "3.20 GB".
pub fn fmt_kb(kb: f32) -> String {
    if kb < 1.0 {
        "0 KB".to_string()
    } else if kb < 1024.0 {
        format!("{} KB", kb.round() as u32)
    } else if kb < 1024.0 * 1024.0 {
        let mb = kb / 1024.0;
        if mb >= 100.0 {
            format!("{} MB", mb.round() as u32)
        } else {
            format!("{:.1} MB", mb)
        }
    } else {
        format!("{:.2} GB", kb / 1024.0 / 1024.0)
    }
}

fn nice_max(v: f32, steps: &[f32]) -> f32 {
    steps
        .iter()
        .copied()
        .find(|&s| v <= s)
        .unwrap_or(*steps.last().unwrap())
}

/// Rounds up to 1, 2 or 5 times a power of ten (for chart axes).
fn nice_ceil(v: f32) -> f32 {
    if v <= 0.0 {
        return 1.0;
    }
    let exp = 10f32.powf(v.log10().floor());
    let m = v / exp;
    let step = if m <= 1.0 {
        1.0
    } else if m <= 2.0 {
        2.0
    } else if m <= 5.0 {
        5.0
    } else {
        10.0
    };
    step * exp
}

fn weekday(days: i64) -> usize {
    (days + 4).rem_euclid(7) as usize
}

fn day_label(days: i64) -> String {
    let (_, m, d) = dates::civil_from_days(days);
    format!("{} {}", d, MONTHS[(m - 1) as usize])
}

fn hour_label(h: usize) -> &'static str {
    [
        "12 AM", "1 AM", "2 AM", "3 AM", "4 AM", "5 AM", "6 AM", "7 AM", "8 AM", "9 AM", "10 AM",
        "11 AM", "12 PM", "1 PM", "2 PM", "3 PM", "4 PM", "5 PM", "6 PM", "7 PM", "8 PM", "9 PM",
        "10 PM", "11 PM",
    ][h.min(23)]
}

/// Slightly springy easing used by every glass control.
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let (c1, c3) = (1.15f32, 2.15f32);
    let u = t - 1.0;
    1.0 + c3 * u * u * u + c1 * u * u
}

struct Anim {
    from: f32,
    to: f32,
    t0: Instant,
}

struct Series {
    label: String,
    color: Color,
    vals: Vec<f32>,
}

impl Series {
    fn total(&self) -> f32 {
        self.vals.iter().sum()
    }
}

struct Chart<'a> {
    cols: Vec<Vec<(Color, f32)>>,
    labels: Vec<(String, bool)>, // x axis label, is_today
    tips: Vec<String>,
    ymax: f32,
    avg: f32,
    axis: &'a dyn Fn(f32) -> String,
    clickable: bool,
    gap: f32,
    show_labels_every: Option<usize>,
    /// 0 = bars, 1 = line, 2 = area
    style: u8,
    accent: Color,
    per_series_lines: bool,
}

pub struct App {
    shared: store::Shared,
    model: Model,
    pub view: View,
    pub mode: Mode,
    pub off: i64,
    show_all: bool,
    scroll: f32,
    content_h: f32,
    view_h: f32,
    mx: f32,
    my: f32,
    data: Vec<DayView>,
    limits: Vec<(String, String, u32)>,
    used_today: HashMap<String, u32>,
    hits: Vec<(Rect, Act)>,
    tip: Option<String>,
    modal: Option<Modal>,
    toast: Option<(String, Instant, u64)>,
    pub th: Theme,
    system_dark: bool,
    settings: store::Settings,
    autostart: bool,
    data_dir: String,
    ticks: u32,
    icons: HashMap<String, Option<Icon>>,
    anims: HashMap<&'static str, Anim>,
    animating: bool,
    now: Instant,
    win_cmd: Option<WinCmd>,
}

impl App {
    pub fn new(shared: store::Shared) -> App {
        let (data_dir, settings) = {
            let st = store::lock(&shared);
            (st.dir.display().to_string(), st.settings)
        };
        let mut a = App {
            model: Model::new(shared.clone()),
            shared,
            view: View::Usage,
            mode: Mode::Day,
            off: 0,
            show_all: false,
            scroll: 0.0,
            content_h: 0.0,
            view_h: 700.0,
            mx: -1.0,
            my: -1.0,
            data: vec![],
            limits: vec![],
            used_today: HashMap::new(),
            hits: vec![],
            tip: None,
            modal: None,
            toast: None,
            th: Theme::light(),
            system_dark: false,
            settings,
            autostart: false,
            data_dir,
            ticks: 0,
            icons: HashMap::new(),
            anims: HashMap::new(),
            animating: false,
            now: Instant::now(),
            win_cmd: None,
        };
        a.apply_theme();
        a.refresh();
        a
    }

    // ----------------------------------------------------------- settings --

    fn apply_theme(&mut self) {
        let dark = match self.settings.appearance {
            1 => false,
            2 => true,
            _ => self.system_dark,
        };
        self.th = if dark { Theme::dark() } else { Theme::light() };
    }

    /// Called by the window shell with what Windows currently uses.
    pub fn set_system_dark(&mut self, dark: bool) {
        self.system_dark = dark;
        self.apply_theme();
    }

    fn change_settings(&mut self, f: impl FnOnce(&mut store::Settings)) {
        f(&mut self.settings);
        {
            let mut st = store::lock(&self.shared);
            st.settings = self.settings;
            store::save_settings(&st.dir, &st.settings);
        }
        self.apply_theme();
    }

    /// Saves today's counts to disk (called when the app is going away).
    pub fn flush(&self) {
        let st = store::lock(&self.shared);
        store::save_day(&st.dir, &st.today_key, &st.today);
    }

    pub fn take_win_cmd(&mut self) -> Option<WinCmd> {
        self.win_cmd.take()
    }

    pub fn animating(&self) -> bool {
        self.animating
    }

    /// True where dragging should move the window (the thin top strip,
    /// except over the three round buttons).
    pub fn is_caption(&self, x: f32, y: f32) -> bool {
        y < CAPTION_H && !(x < 84.0)
    }

    pub fn on_show(&mut self) {
        self.refresh();
        self.autostart = platform::autostart_get();
    }

    /// Window hidden: give back memory that is only needed while it is visible.
    pub fn on_hide(&mut self) {
        self.icons.clear();
        self.anims.clear();
        self.modal = None;
    }

    fn today_days(&self) -> i64 {
        let (y, m, d, _) = platform::local_ymd_h();
        dates::days_from_civil(y, m, d)
    }

    fn range(&self) -> (i64, i64) {
        let t = self.today_days();
        match self.mode {
            Mode::Day => (t - self.off, t - self.off),
            Mode::Week => (t - self.off * 7 - 6, t - self.off * 7),
        }
    }

    pub fn refresh(&mut self) {
        let (a, b) = self.range();
        self.data = self.model.range(a, b);
        self.used_today = self.model.used_today();
        let st = store::lock(&self.shared);
        self.limits = st
            .limits
            .iter()
            .map(|(e, m)| (e.clone(), apps::builtin(e).0, *m))
            .collect();
    }

    // ------------------------------------------------------------ events --

    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let before = self.hot_idx();
        self.mx = x;
        self.my = y;
        before != self.hot_idx() || self.tip.is_some()
    }

    fn hot_idx(&self) -> Option<usize> {
        self.hits
            .iter()
            .rposition(|(r, a)| *a != Act::Nothing && r.contains(self.mx, self.my))
    }

    pub fn wants_hand(&self) -> bool {
        self.hot_idx().is_some()
    }

    pub fn wheel(&mut self, lines: f32) -> bool {
        if self.modal.is_some() {
            return false;
        }
        let old = self.scroll;
        self.scroll =
            (self.scroll - lines * 48.0).clamp(0.0, (self.content_h - self.view_h).max(0.0));
        old != self.scroll
    }

    pub fn escape(&mut self) -> bool {
        self.modal.take().is_some()
    }

    pub fn tick(&mut self) -> bool {
        self.ticks += 1;
        let mut repaint = false;
        if let Some((_, t, ms)) = &self.toast {
            if t.elapsed() > Duration::from_millis(*ms) {
                self.toast = None;
            }
            repaint = true;
        }
        if self.ticks % 5 == 0 && self.modal.is_none() {
            self.refresh();
            repaint = true;
        }
        repaint
    }

    fn say(&mut self, s: &str) {
        self.toast = Some((s.to_string(), Instant::now(), 2200));
    }

    fn say_long(&mut self, s: &str) {
        self.toast = Some((s.to_string(), Instant::now(), 4500));
    }

    pub fn click(&mut self, x: f32, y: f32) -> bool {
        self.mx = x;
        self.my = y;
        let Some(idx) = self.hot_idx() else {
            return false;
        };
        let act = self.hits[idx].1.clone();
        self.run(act);
        true
    }

    fn run(&mut self, act: Act) {
        match act {
            Act::Nav(v) => {
                self.view = v;
                self.scroll = 0.0;
                self.show_all = false;
                if v == View::Settings {
                    self.autostart = platform::autostart_get();
                }
                self.refresh();
            }
            Act::SetMode(m) => {
                self.mode = m;
                self.off = 0;
                self.scroll = 0.0;
                self.refresh();
            }
            Act::Prev => {
                self.off += 1;
                self.refresh();
            }
            Act::Next => {
                if self.off > 0 {
                    self.off -= 1;
                    self.refresh();
                }
            }
            Act::More => self.show_all = !self.show_all,
            Act::Bar(i) => {
                if let Some(d) = self.data.get(i) {
                    self.off = self.today_days() - d.days;
                    self.mode = Mode::Day;
                    self.refresh();
                }
            }
            Act::OpenApp(exe) => self.open_limit(&exe),
            Act::AddLimit => {
                let t = self.today_days();
                let mut tot: HashMap<String, (String, u32)> = HashMap::new();
                for d in self.model.range(t - 29, t) {
                    for a in d.apps {
                        let e = tot.entry(a.exe.clone()).or_insert((a.name.clone(), 0));
                        e.1 += a.total();
                    }
                }
                let mut v: Vec<(String, String, u32)> =
                    tot.into_iter().map(|(e, (n, s))| (e, n, s)).collect();
                v.sort_by(|a, b| b.2.cmp(&a.2));
                let list: Vec<(String, String)> =
                    v.into_iter().take(8).map(|(e, n, _)| (e, n)).collect();
                if list.is_empty() {
                    self.say("Use your PC a little first, then add a limit");
                } else {
                    self.modal = Some(Modal::Picker { apps: list });
                }
            }
            Act::Autostart => {
                let want = !self.autostart;
                platform::autostart_set(want);
                self.autostart = platform::autostart_get();
                if self.autostart != want {
                    self.say("Couldn't change the startup setting");
                }
            }
            Act::ToggleNet => self.change_settings(|s| s.track_net = !s.track_net),
            Act::SetAppearance(v) => self.change_settings(|s| s.appearance = v),
            Act::SetChart(v) => self.change_settings(|s| s.chart = v),
            Act::SetGroup(v) => self.change_settings(|s| s.group = v),
            Act::ExportCsv => match export::export_csv(&self.shared) {
                Ok((_, first)) => {
                    platform::reveal_in_explorer(&first);
                    self.say_long("Exported 3 CSV files to Documents > ScreenTime Exports");
                }
                Err(e) => self.say_long(&format!("Export failed: {e}")),
            },
            Act::ExportJson => match export::export_json(&self.shared) {
                Ok((_, file)) => {
                    platform::reveal_in_explorer(&file);
                    self.say_long("Exported JSON to Documents > ScreenTime Exports");
                }
                Err(e) => self.say_long(&format!("Export failed: {e}")),
            },
            Act::Quit => {
                self.flush();
                std::process::exit(0);
            }
            Act::Win(cmd) => self.win_cmd = Some(cmd),
            Act::MMinus => {
                if let Some(Modal::Limit { minutes, .. }) = &mut self.modal {
                    *minutes = LIMIT_STEPS
                        .iter()
                        .rev()
                        .copied()
                        .find(|&v| v < *minutes)
                        .unwrap_or(0);
                }
            }
            Act::MPlus => {
                if let Some(Modal::Limit { minutes, .. }) = &mut self.modal {
                    *minutes = LIMIT_STEPS
                        .iter()
                        .copied()
                        .find(|&v| v > *minutes)
                        .unwrap_or(*minutes);
                }
            }
            Act::MCatPrev | Act::MCatNext => {
                if let Some(Modal::Limit { cat, .. }) = &mut self.modal {
                    let n = apps::CATEGORIES.len() + 1;
                    *cat = if act == Act::MCatNext {
                        (*cat + 1) % n
                    } else {
                        (*cat + n - 1) % n
                    };
                }
            }
            Act::MCancel => self.modal = None,
            Act::MRemove => {
                if let Some(Modal::Limit { minutes, .. }) = &mut self.modal {
                    *minutes = 0;
                }
                self.run(Act::MSave);
            }
            Act::MSave => {
                if let Some(Modal::Limit {
                    exe, minutes, cat, ..
                }) = self.modal.take()
                {
                    {
                        let mut st = store::lock(&self.shared);
                        if minutes == 0 {
                            st.limits.remove(&exe);
                        } else {
                            st.limits.insert(exe.clone(), minutes);
                        }
                        store::save_limits(&st.dir, &st.limits);
                        if cat == 0 {
                            st.cat_override.remove(&exe);
                        } else {
                            st.cat_override
                                .insert(exe.clone(), apps::CATEGORIES[cat - 1].to_string());
                        }
                        store::save_categories(&st.dir, &st.cat_override);
                    }
                    self.refresh();
                    self.say("Saved");
                }
            }
            Act::Pick(exe) => self.open_limit(&exe),
            Act::Nothing => {}
        }
    }

    pub fn open_limit(&mut self, exe: &str) {
        let st = store::lock(&self.shared);
        let minutes = st.limits.get(exe).copied().unwrap_or(0);
        let cat = st
            .cat_override
            .get(exe)
            .and_then(|c| apps::CATEGORIES.iter().position(|x| x == c))
            .map(|i| i + 1)
            .unwrap_or(0);
        drop(st);
        self.modal = Some(Modal::Limit {
            exe: exe.to_string(),
            name: apps::builtin(exe).0,
            minutes: if minutes == 0 { 60 } else { minutes },
            cat,
            had_limit: minutes > 0,
        });
    }

    // --------------------------------------------------------- animation --

    /// Smoothly moves a value toward `target`. Returns (value, stretch) where
    /// stretch rises and falls during the move: it makes knobs and pills
    /// squash like a drop of liquid. Keeps the window repainting while moving.
    fn anim(&mut self, key: &'static str, target: f32, dur_ms: f32) -> (f32, f32) {
        let now = self.now;
        let a = self.anims.entry(key).or_insert(Anim {
            from: target,
            to: target,
            t0: now.checked_sub(Duration::from_secs(5)).unwrap_or(now),
        });
        let mut t = ((now.duration_since(a.t0).as_secs_f32() * 1000.0) / dur_ms).clamp(0.0, 1.0);
        let mut cur = a.from + (a.to - a.from) * ease(t);
        if (a.to - target).abs() > 1e-4 {
            a.from = cur;
            a.to = target;
            a.t0 = now;
            t = 0.0;
            cur = a.from;
        }
        let moving = t < 1.0 && (a.to - a.from).abs() > 1e-4;
        if moving {
            self.animating = true;
        }
        let stretch = if moving { (t * PI).sin() } else { 0.0 };
        (cur, stretch)
    }

    // ----------------------------------------------------------- drawing --

    fn hit(&mut self, r: Rect, a: Act) -> bool {
        let hot = r.contains(self.mx, self.my);
        self.hits.push((r, a));
        hot
    }

    pub fn draw(&mut self, c: &mut Canvas) {
        let (w, h) = c.logical_size();
        self.view_h = h;
        self.hits.clear();
        self.tip = None;
        self.now = Instant::now();
        self.animating = false;
        let th = self.th;
        c.clear(th.bg);

        // The modal sits above everything: while it is open the page behind
        // is drawn without hover so nothing "lights up" underneath it.
        let (real_mx, real_my) = (self.mx, self.my);
        if self.modal.is_some() {
            self.mx = -1.0;
            self.my = -1.0;
        }

        c.fill_rect(Rect::new(0.0, 0.0, SIDE, h), th.side);
        c.fill_rect(Rect::new(SIDE - 1.0, 0.0, 1.0, h), th.line);
        self.draw_sidebar(c);

        c.set_clip(Some(Rect::new(SIDE, 0.0, w - SIDE, h)));
        let cw = (w - SIDE - 56.0).clamp(280.0, 760.0);
        let cx = SIDE + (w - SIDE - cw) / 2.0;
        let y = CAPTION_H + 10.0 - self.scroll;
        let data = std::mem::take(&mut self.data);
        let limits = self.limits.clone();
        let end = match self.view {
            View::Usage => self.draw_usage(c, &data, cx, y, cw),
            View::Pickups => self.draw_pickups(c, &data, cx, y, cw),
            View::Internet => self.draw_internet(c, &data, cx, y, cw),
            View::Limits => self.draw_limits(c, &limits, cx, y, cw),
            View::Settings => self.draw_settings(c, cx, y, cw),
        };
        self.data = data;
        self.content_h = end + self.scroll + 30.0;
        self.scroll = self.scroll.clamp(0.0, (self.content_h - h).max(0.0));
        // scrolled content slides under the (invisible) title strip
        c.fill_rect(Rect::new(SIDE, 0.0, w - SIDE, CAPTION_H - 4.0), th.bg);

        if let Some(tip) = self.tip.take() {
            let tw = c.text_width(&tip, 12.0, true) + 20.0;
            let tx = (self.mx + 12.0).min(w - tw - 8.0);
            let ty = (self.my - 40.0).max(6.0);
            c.rrect(Rect::new(tx, ty, tw, 26.0), 7.0, rgb(0x323234));
            c.text(tx + 10.0, ty + 5.0, &tip, 12.0, true, rgb(0xffffff));
        }
        c.set_clip(None);

        self.mx = real_mx;
        self.my = real_my;
        if let Some(m) = self.modal.clone() {
            self.draw_modal(c, &m, w, h);
        }
        if let Some((msg, _, _)) = &self.toast {
            let msg = msg.clone();
            let shown = c.fit(&msg, w - SIDE - 60.0, 13.0, false);
            let tw = c.text_width(&shown, 13.0, false) + 32.0;
            let tx = SIDE + (w - SIDE - tw) / 2.0;
            c.rrect(Rect::new(tx, h - 54.0, tw, 34.0), 10.0, rgb(0x323234));
            c.text(tx + 16.0, h - 45.0, &shown, 13.0, false, rgb(0xffffff));
        }
        // fine outline so the rounded window reads against any wallpaper
        c.rrect_stroke(Rect::new(0.0, 0.0, w, h), CORNER, 1.0, alpha(th.txt, 38));
    }

    fn card(&self, c: &mut Canvas, r: Rect) {
        c.rrect(r, 12.0, self.th.line);
        c.rrect(
            Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0),
            11.0,
            self.th.card,
        );
    }

    // ------------------------------------------------- liquid-glass bits --

    /// Sliding glass pill behind the selected item of a segmented control.
    fn glass_seg(
        &mut self,
        c: &mut Canvas,
        r: Rect,
        labels: &[&str],
        sel: usize,
        key: &'static str,
        acts: Vec<Act>,
    ) {
        let th = self.th;
        c.rrect(r, 9.0, th.seg);
        let n = labels.len();
        let sw = (r.w - 4.0) / n as f32;
        let (pos, st) = self.anim(key, sel as f32, 360.0);
        let pw = sw + st * 12.0;
        let px = (r.x + 2.0 + pos * sw - st * 6.0).clamp(r.x + 1.0, r.x + r.w - 1.0 - pw);
        let pill = Rect::new(px, r.y + 2.0, pw, r.h - 4.0);
        c.rrect(
            Rect::new(pill.x, pill.y + 1.5, pill.w, pill.h),
            7.5,
            [0, 0, 0, 44],
        );
        c.rrect(pill, 7.5, th.segsel);
        c.rrect_grad(
            Rect::new(pill.x + 1.0, pill.y + 1.0, pill.w - 2.0, pill.h * 0.55),
            6.5,
            [255, 255, 255, 80],
            [255, 255, 255, 0],
        );
        c.rrect_stroke(pill, 7.5, 1.0, [255, 255, 255, 70]);
        for (i, l) in labels.iter().enumerate() {
            let cell = Rect::new(r.x + 2.0 + i as f32 * sw, r.y + 2.0, sw, r.h - 4.0);
            self.hit(cell, acts[i].clone());
            c.text_center(
                cell.x + cell.w / 2.0,
                cell.y + (cell.h - 15.0) / 2.0,
                l,
                13.0,
                i == sel,
                th.txt,
            );
        }
    }

    /// iOS/macOS-style switch whose knob stretches like glass while it slides.
    fn glass_toggle(&mut self, c: &mut Canvas, key: &'static str, r: Rect, on: bool, act: Act) {
        let th = self.th;
        self.hit(Rect::new(r.x - 6.0, r.y - 6.0, r.w + 12.0, r.h + 12.0), act);
        let (v, st) = self.anim(key, if on { 1.0 } else { 0.0 }, 440.0);
        c.rrect(r, r.h / 2.0, lerp_color(th.seg, rgb(0x30d158), v));
        c.rrect_stroke(r, r.h / 2.0, 1.0, [0, 0, 0, 26]);
        let kh = r.h - 4.0;
        let kw0 = kh * 1.25;
        let travel = r.w - 4.0 - kw0;
        let kw = kw0 + st * 10.0;
        let cxk = r.x + 2.0 + v * travel + kw0 / 2.0;
        let kx = (cxk - kw / 2.0).clamp(r.x + 1.0, r.x + r.w - 1.0 - kw);
        let k = Rect::new(kx, r.y + 2.0, kw, kh);
        c.rrect(Rect::new(k.x, k.y + 1.5, k.w, k.h), kh / 2.0, [0, 0, 0, 50]);
        c.rrect_grad(k, kh / 2.0, [255, 255, 255, 255], [232, 235, 240, 255]);
        c.rrect_grad(
            Rect::new(k.x + 3.0, k.y + 2.0, k.w - 6.0, kh * 0.45),
            kh * 0.22,
            [255, 255, 255, 230],
            [255, 255, 255, 0],
        );
        c.rrect_stroke(k, kh / 2.0, 1.0, [0, 0, 0, 24]);
    }

    fn draw_sidebar(&mut self, c: &mut Canvas) {
        let th = self.th;

        // traffic lights
        let lights = [
            (22.0, rgb(0xff5f57), WinCmd::Close),
            (42.0, rgb(0xfebc2e), WinCmd::Minimize),
            (62.0, rgb(0x28c840), WinCmd::Zoom),
        ];
        let over = Rect::new(10.0, 4.0, 66.0, 24.0).contains(self.mx, self.my);
        for (x, col, cmd) in lights {
            self.hit(Rect::new(x - 9.0, 7.0, 18.0, 18.0), Act::Win(cmd));
            c.circle(x, 16.0, 6.0, col);
            c.ring(x, 16.0, 5.6, 1.0, [0, 0, 0, 40]);
            if over {
                let g = [0, 0, 0, 150];
                match cmd {
                    WinCmd::Close => {
                        c.line(x - 2.2, 13.8, x + 2.2, 18.2, 1.3, g);
                        c.line(x - 2.2, 18.2, x + 2.2, 13.8, 1.3, g);
                    }
                    WinCmd::Minimize => c.line(x - 2.8, 16.0, x + 2.8, 16.0, 1.4, g),
                    WinCmd::Zoom => {
                        c.line(x - 2.8, 16.0, x + 2.8, 16.0, 1.4, g);
                        c.line(x, 13.2, x, 18.8, 1.4, g);
                    }
                }
            }
        }

        c.text(20.0, 44.0, "Screen Time", 12.0, true, th.sub);
        let items = [
            (View::Usage, "App Usage", rgb(0x0a84ff)),
            (View::Pickups, "Pickups", rgb(0xff9f0a)),
            (View::Internet, "Internet", rgb(0x32ade6)),
            (View::Limits, "App Limits", rgb(0xbf5af2)),
            (View::Settings, "Settings", rgb(0x8e8e93)),
        ];
        let top = 68.0;
        let step = 38.0;
        let sel_idx = items.iter().position(|i| i.0 == self.view).unwrap_or(0);
        let (pos, st) = self.anim("nav", sel_idx as f32, 380.0);
        let ph = 34.0 + st * 6.0;
        let py = top + pos * step - st * 3.0;
        let pill = Rect::new(10.0, py, SIDE - 20.0, ph);
        c.rrect(
            Rect::new(pill.x, pill.y + 1.5, pill.w, pill.h),
            9.0,
            [0, 0, 0, 30],
        );
        c.rrect_grad(pill, 9.0, lerp_color(th.sel, rgb(0xffffff), 0.12), th.sel);
        c.rrect_grad(
            Rect::new(pill.x + 1.0, pill.y + 1.0, pill.w - 2.0, pill.h * 0.5),
            8.0,
            [255, 255, 255, 70],
            [255, 255, 255, 0],
        );
        c.rrect_stroke(pill, 9.0, 1.0, [255, 255, 255, 60]);

        for (i, (v, label, col)) in items.iter().enumerate() {
            let r = Rect::new(10.0, top + i as f32 * step, SIDE - 20.0, 34.0);
            let hot = self.hit(r, Act::Nav(*v));
            let on = self.view == *v;
            if hot && !on {
                c.rrect(r, 9.0, [127, 127, 127, 40]);
            }
            let (ix, iy) = (r.x + 10.0, r.y + 6.0);
            c.rrect_grad(
                Rect::new(ix, iy, 22.0, 22.0),
                6.0,
                lerp_color(*col, rgb(0xffffff), 0.18),
                *col,
            );
            let w = rgb(0xffffff);
            let (cx, cy) = (ix + 11.0, iy + 11.0);
            match i {
                0 => {
                    c.rrect(Rect::new(ix + 5.0, iy + 11.0, 3.0, 6.0), 1.0, w);
                    c.rrect(Rect::new(ix + 9.5, iy + 5.0, 3.0, 12.0), 1.0, w);
                    c.rrect(Rect::new(ix + 14.0, iy + 8.5, 3.0, 8.5), 1.0, w);
                }
                1 => {
                    c.line(cx, iy + 17.0, cx, iy + 6.0, 2.0, w);
                    c.line(cx - 4.0, iy + 10.0, cx, iy + 6.0, 2.0, w);
                    c.line(cx + 4.0, iy + 10.0, cx, iy + 6.0, 2.0, w);
                }
                2 => {
                    c.circle(cx, iy + 16.5, 1.5, w);
                    for rad in [4.0f32, 7.2, 10.2] {
                        c.arc_stroke(cx, iy + 16.5, rad, -2.2, -0.94, 1.7, w);
                    }
                }
                3 => {
                    c.ring(cx, cy, 6.0, 1.8, w);
                    c.line(cx, cy, cx, cy - 3.5, 1.6, w);
                    c.line(cx, cy, cx + 2.8, cy + 1.0, 1.6, w);
                }
                _ => {
                    c.ring(cx, cy, 4.2, 2.4, w);
                    for k in 0..8 {
                        let a = k as f32 * std::f32::consts::FRAC_PI_4;
                        c.line(
                            cx + a.cos() * 5.2,
                            cy + a.sin() * 5.2,
                            cx + a.cos() * 7.2,
                            cy + a.sin() * 7.2,
                            2.0,
                            w,
                        );
                    }
                }
            }
            c.text(
                r.x + 42.0,
                r.y + 8.0,
                label,
                13.0,
                on,
                if on { rgb(0xffffff) } else { th.txt },
            );
        }
    }

    fn chevron(&self, c: &mut Canvas, cx: f32, cy: f32, right: bool, col: Color) {
        let d = if right { -1.0 } else { 1.0 };
        c.line(cx + 2.5 * d, cy - 5.0, cx - 2.5 * d, cy, 2.0, col);
        c.line(cx - 2.5 * d, cy, cx + 2.5 * d, cy + 5.0, 2.0, col);
    }

    /// App icon (or a colored letter tile when the icon can't be read).
    fn app_icon(
        &mut self,
        c: &mut Canvas,
        x: f32,
        y: f32,
        size: f32,
        exe: &str,
        name: &str,
        color: Color,
    ) {
        if !self.icons.contains_key(exe) {
            // Only remember the result once we know where the app lives; the
            // path is recorded the first time the app is seen in front.
            let path = store::lock(&self.shared).paths.get(exe).cloned();
            if let Some(p) = path {
                let icon = platform::load_icon(&p);
                // A bounded cache prevents large app collections from retaining
                // hundreds of decoded icon bitmaps for the whole session.
                if self.icons.len() >= 64 {
                    self.icons.clear();
                }
                self.icons.insert(exe.to_string(), icon);
            }
        }
        if let Some(Some(icon)) = self.icons.get(exe) {
            c.draw_icon(Rect::new(x, y, size, size), icon);
        } else {
            c.rrect_grad(
                Rect::new(x, y, size, size),
                size * 0.24,
                lerp_color(color, rgb(0xffffff), 0.2),
                color,
            );
            let letter: String = name
                .chars()
                .next()
                .map(|ch| ch.to_uppercase().collect())
                .unwrap_or_default();
            c.text_center(
                x + size / 2.0,
                y + size * 0.26,
                &letter,
                size * 0.47,
                true,
                rgb(0xffffff),
            );
        }
    }

    /// Title, Day/Week control and the date navigator. Returns the y below them.
    fn header(&mut self, c: &mut Canvas, title: &str, cx: f32, y: f32, cw: f32) -> f32 {
        let th = self.th;
        c.text(cx, y, title, 22.0, true, th.txt);
        let seg = Rect::new(cx + cw - 150.0, y + 1.0, 150.0, 28.0);
        let sel = if self.mode == Mode::Day { 0 } else { 1 };
        self.glass_seg(
            c,
            seg,
            &["Day", "Week"],
            sel,
            "seg_mode",
            vec![Act::SetMode(Mode::Day), Act::SetMode(Mode::Week)],
        );
        let by = y + 42.0;
        let prev = Rect::new(cx, by, 28.0, 28.0);
        let hot = self.hit(prev, Act::Prev);
        c.rrect(prev, 7.0, if hot { th.line } else { th.seg });
        self.chevron(c, cx + 14.0, by + 14.0, false, th.txt);
        let (a, b) = self.range();
        let lbl = match self.mode {
            Mode::Day => match self.off {
                0 => "Today".to_string(),
                1 => "Yesterday".to_string(),
                _ => format!("{}, {}", WEEKDAYS[weekday(a)], day_label(a)),
            },
            Mode::Week => format!("{} - {}", day_label(a), day_label(b)),
        };
        c.text_center(cx + 28.0 + 90.0, by + 5.0, &lbl, 13.0, true, th.txt);
        let next = Rect::new(cx + 28.0 + 180.0, by, 28.0, 28.0);
        if self.off > 0 {
            let hot = self.hit(next, Act::Next);
            c.rrect(next, 7.0, if hot { th.line } else { th.seg });
            self.chevron(c, next.x + 14.0, by + 14.0, true, th.txt);
        } else {
            c.rrect(next, 7.0, alpha(th.seg, 120));
            self.chevron(c, next.x + 14.0, by + 14.0, true, alpha(th.sub, 120));
        }
        y + 86.0
    }

    // ------------------------------------------------------------ charts --

    /// Draws the grid and the data in the chosen style. `top` is the y of the
    /// plot area; returns the y after the x labels.
    fn chart(
        &mut self,
        c: &mut Canvas,
        ch: &Chart,
        left: f32,
        right_axis: f32,
        top: f32,
        height: f32,
    ) -> f32 {
        let th = self.th;
        let right = right_axis - 44.0;
        let cw = right - left;
        for f in [0.0f32, 0.5, 1.0] {
            let gy = top + height * (1.0 - f);
            c.fill_rect(Rect::new(left, gy, cw, 1.0), th.grid);
            c.text(
                right + 8.0,
                gy - 7.0,
                &(ch.axis)(ch.ymax * f),
                11.0,
                false,
                th.sub,
            );
        }
        let n = ch.cols.len();
        let bw = (cw - ch.gap * (n as f32 - 1.0)) / n as f32;
        let x_of = |i: usize| left + i as f32 * (bw + ch.gap) + bw / 2.0;
        let y_of = |v: f32| top + height * (1.0 - (v / ch.ymax).clamp(0.0, 1.0));

        // hover band + tooltip (same for every style)
        let mut hover: Option<usize> = None;
        for i in 0..n {
            let col_rect = Rect::new(
                left + i as f32 * (bw + ch.gap) - ch.gap / 2.0,
                top,
                bw + ch.gap,
                height,
            );
            let hot = if ch.clickable {
                self.hit(col_rect, Act::Bar(i))
            } else {
                col_rect.contains(self.mx, self.my)
            };
            if hot {
                c.rrect(col_rect, 4.0, [127, 127, 127, 28]);
                self.tip = Some(ch.tips[i].clone());
                hover = Some(i);
            }
        }

        let totals: Vec<f32> = ch
            .cols
            .iter()
            .map(|s| s.iter().map(|x| x.1).sum())
            .collect();
        match ch.style {
            1 => {
                // line
                let nser = ch.cols.first().map(|s| s.len()).unwrap_or(0);
                let lines: Vec<(Color, Vec<f32>)> = if ch.per_series_lines {
                    (0..nser)
                        .map(|k| (ch.cols[0][k].0, ch.cols.iter().map(|s| s[k].1).collect()))
                        .collect()
                } else {
                    vec![(ch.accent, totals.clone())]
                };
                for (col, vals) in &lines {
                    let pts: Vec<(f32, f32)> = vals
                        .iter()
                        .enumerate()
                        .map(|(i, v)| (x_of(i), y_of(*v)))
                        .collect();
                    if !ch.per_series_lines && pts.len() >= 2 {
                        let mut poly = pts.clone();
                        poly.push((pts[pts.len() - 1].0, top + height));
                        poly.push((pts[0].0, top + height));
                        c.fill_poly(&poly, alpha(*col, 46));
                    }
                    for k in 1..pts.len() {
                        c.line(pts[k - 1].0, pts[k - 1].1, pts[k].0, pts[k].1, 2.6, *col);
                    }
                    for (i, p) in pts.iter().enumerate() {
                        if n <= 8 || hover == Some(i) {
                            c.circle(p.0, p.1, 5.0, *col);
                            c.circle(p.0, p.1, 2.6, th.card);
                        }
                    }
                }
            }
            2 => {
                // stacked area
                let nser = ch.cols.first().map(|s| s.len()).unwrap_or(0);
                let mut below = vec![0f32; n];
                for k in 0..nser {
                    let above: Vec<f32> = (0..n).map(|i| below[i] + ch.cols[i][k].1).collect();
                    if above.iter().zip(&below).any(|(a, b)| a > b) {
                        let mut poly: Vec<(f32, f32)> =
                            (0..n).map(|i| (x_of(i), y_of(above[i]))).collect();
                        poly.extend((0..n).rev().map(|i| (x_of(i), y_of(below[i]))));
                        c.fill_poly(&poly, alpha(ch.cols[0][k].0, 232));
                    }
                    below = above;
                }
            }
            _ => {
                // stacked bars
                for (i, segs) in ch.cols.iter().enumerate() {
                    let x = left + i as f32 * (bw + ch.gap);
                    let top_idx = segs.iter().rposition(|s| s.1 > 0.0);
                    let mut bottom = top + height;
                    for (j, (col, v)) in segs.iter().enumerate() {
                        if *v <= 0.0 {
                            continue;
                        }
                        let sh = (v / ch.ymax).min(1.0) * height;
                        let rt = if Some(j) == top_idx {
                            (bw / 2.0).min(4.0)
                        } else {
                            0.0
                        };
                        if sh >= 0.6 {
                            c.rrect4(Rect::new(x, bottom - sh, bw, sh), [rt, rt, 0.0, 0.0], *col);
                        }
                        bottom -= sh;
                    }
                }
            }
        }
        if ch.avg > 0.0 {
            let ay = y_of(ch.avg);
            c.dashed_hline(left, ay, cw, 1.5, 4.0, 3.0, th.sel);
            c.text_right(right, ay - 16.0, "avg", 11.0, true, th.sel);
        }
        let ly = top + height + 7.0;
        for (i, (label, today)) in ch.labels.iter().enumerate() {
            if let Some(every) = ch.show_labels_every {
                if i % every != 0 {
                    continue;
                }
            }
            c.text_center(
                x_of(i),
                ly,
                label,
                11.0,
                *today,
                if *today { th.txt } else { th.sub },
            );
        }
        ly + 18.0
    }

    /// Donut chart in place of the plot area. Returns nothing; draws into
    /// the area `top..top+height` centered in `left..right`.
    #[allow(clippy::too_many_arguments)]
    fn donut(
        &mut self,
        c: &mut Canvas,
        series: &[Series],
        left: f32,
        right: f32,
        top: f32,
        height: f32,
        center_text: &str,
    ) {
        let th = self.th;
        let total: f32 = series.iter().map(|s| s.total()).sum();
        let (cx, cy) = ((left + right) / 2.0, top + height / 2.0);
        let (r_out, r_in) = (height / 2.0 - 4.0, height / 2.0 - 30.0);
        if total <= 0.0 {
            c.ring_arc(cx, cy, r_in, r_out, 0.0, TAU, th.track);
        } else {
            let mut a = -FRAC_PI_2;
            let gap = if series.len() > 1 { 0.035 } else { 0.0 };
            // hovered slice?
            let (dx, dy) = (self.mx - cx, self.my - cy);
            let dist = (dx * dx + dy * dy).sqrt();
            let mut hot: Option<usize> = None;
            if dist >= r_in && dist <= r_out + 6.0 {
                let t = (dy.atan2(dx) + FRAC_PI_2).rem_euclid(TAU);
                let mut acc = 0.0;
                for (i, s) in series.iter().enumerate() {
                    let span = s.total() / total * TAU;
                    if t >= acc && t < acc + span {
                        hot = Some(i);
                    }
                    acc += span;
                }
            }
            for (i, s) in series.iter().enumerate() {
                let span = s.total() / total * TAU;
                if span <= 0.0 {
                    continue;
                }
                let grow = if hot == Some(i) { 4.0 } else { 0.0 };
                let (a0, a1) = (
                    a + gap / 2.0,
                    (a + span - gap / 2.0).max(a + gap / 2.0 + 0.01),
                );
                c.ring_arc(cx, cy, r_in, r_out + grow, a0, a1, s.color);
                a += span;
            }
            if let Some(i) = hot {
                let s = &series[i];
                self.tip = Some(format!(
                    "{}: {} ({}%)",
                    s.label,
                    self.fmt_series(s),
                    (s.total() / total * 100.0).round() as u32
                ));
            }
        }
        c.text_center(cx, cy - 18.0, center_text, 24.0, true, th.txt);
        c.text_center(cx, cy + 10.0, "Total", 12.0, false, th.sub);
    }

    fn fmt_series(&self, s: &Series) -> String {
        if self.view == View::Internet {
            fmt_kb(s.total())
        } else {
            fmt(s.total())
        }
    }

    /// Lays out colored legend entries in rows; returns positions and height.
    fn legend_layout(
        c: &mut Canvas,
        items: &[(Color, String, String)],
        inner_w: f32,
    ) -> (Vec<(f32, f32)>, f32) {
        let mut pos = vec![];
        let (mut lx, mut ly) = (0.0f32, 0.0f32);
        for (_, label, val) in items {
            let w = 17.0 + c.text_width(label, 13.0, true) + 8.0 + c.text_width(val, 13.0, false);
            if lx > 0.0 && lx + w > inner_w {
                lx = 0.0;
                ly += 24.0;
            }
            pos.push((lx, ly));
            lx += w + 22.0;
        }
        let h = if items.is_empty() {
            0.0
        } else {
            ly + 24.0 + 28.0
        };
        (pos, h)
    }

    fn legend_draw(
        &self,
        c: &mut Canvas,
        items: &[(Color, String, String)],
        pos: &[(f32, f32)],
        x: f32,
        y: f32,
    ) {
        let th = self.th;
        if items.is_empty() {
            return;
        }
        for ((col, label, val), (lx, ly)) in items.iter().zip(pos) {
            let (px, py) = (x + lx, y + 14.0 + ly);
            c.circle(px + 5.0, py + 8.0, 5.0, *col);
            let w = c.text(px + 17.0, py, label, 13.0, true, th.txt);
            c.text(px + 17.0 + w + 8.0, py, val, 13.0, false, th.sub);
        }
    }

    /// Splits the range into colored series: the busiest apps (each in its
    /// own color) or the categories.
    fn build_series(&self, data: &[DayView]) -> Vec<Series> {
        let npts = if self.mode == Mode::Day {
            24
        } else {
            data.len()
        };
        let point_vals = |a: &crate::model::AppDay, di: usize| -> Vec<f32> {
            if self.mode == Mode::Day {
                a.h.iter().map(|v| *v as f32).collect()
            } else {
                let mut v = vec![0f32; npts];
                v[di] = a.total() as f32;
                v
            }
        };
        let mut out: Vec<Series> = vec![];
        if self.settings.group == 1 {
            for cat in apps::CATEGORIES {
                let mut vals = vec![0f32; npts];
                for (di, d) in data.iter().enumerate() {
                    for a in d.apps.iter().filter(|a| a.cat == *cat) {
                        for (i, v) in point_vals(a, di).iter().enumerate() {
                            vals[i] += v;
                        }
                    }
                }
                if vals.iter().sum::<f32>() > 0.0 {
                    out.push(Series {
                        label: cat.to_string(),
                        color: cat_color(cat),
                        vals,
                    });
                }
            }
        } else {
            let mut per_app: HashMap<&str, (String, u32, Vec<f32>)> = HashMap::new();
            for (di, d) in data.iter().enumerate() {
                for a in &d.apps {
                    let e = per_app.entry(a.exe.as_str()).or_insert((
                        a.name.clone(),
                        a.color,
                        vec![0f32; npts],
                    ));
                    for (i, v) in point_vals(a, di).iter().enumerate() {
                        e.2[i] += v;
                    }
                }
            }
            let mut list: Vec<(&str, (String, u32, Vec<f32>))> = per_app.into_iter().collect();
            list.sort_by(|a, b| {
                let (ta, tb) = (a.1 .2.iter().sum::<f32>(), b.1 .2.iter().sum::<f32>());
                tb.partial_cmp(&ta)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.0.cmp(b.0))
            });
            let mut other = vec![0f32; npts];
            for (i, (_, (name, color, vals))) in list.into_iter().enumerate() {
                if i < 5 {
                    out.push(Series {
                        label: name,
                        color: rgb(color),
                        vals,
                    });
                } else {
                    for (k, v) in vals.iter().enumerate() {
                        other[k] += v;
                    }
                }
            }
            if other.iter().sum::<f32>() > 0.0 {
                out.push(Series {
                    label: "Other apps".to_string(),
                    color: OTHER_GREY,
                    vals: other,
                });
            }
        }
        out.sort_by(|a, b| {
            b.total()
                .partial_cmp(&a.total())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        // "Other apps" always sits on top of the stack
        if let Some(i) = out.iter().position(|s| s.label == "Other apps") {
            let o = out.remove(i);
            out.push(o);
        }
        out
    }

    fn cols_of(series: &[Series], n: usize) -> Vec<Vec<(Color, f32)>> {
        (0..n)
            .map(|i| {
                series
                    .iter()
                    .map(|s| (s.color, s.vals.get(i).copied().unwrap_or(0.0)))
                    .collect()
            })
            .collect()
    }

    fn x_labels(&self, data: &[DayView]) -> (Vec<(String, bool)>, Vec<String>, f32, Option<usize>) {
        match self.mode {
            Mode::Day => (
                (0..24)
                    .map(|h| (hour_label(h).to_string(), false))
                    .collect(),
                (0..24).map(|h| hour_label(h).to_string()).collect(),
                3.0,
                Some(6),
            ),
            Mode::Week => {
                let today = self.today_days();
                (
                    data.iter()
                        .map(|d| (WEEKDAYS[weekday(d.days)].to_string(), d.days == today))
                        .collect(),
                    data.iter()
                        .map(|d| format!("{} {}", WEEKDAYS[weekday(d.days)], day_label(d.days)))
                        .collect(),
                    10.0,
                    None,
                )
            }
        }
    }

    // ------------------------------------------------------------- views --

    fn draw_usage(&mut self, c: &mut Canvas, data: &[DayView], cx: f32, y: f32, cw: f32) -> f32 {
        let th = self.th;
        let mut y = self.header(c, "App Usage", cx, y, cw);
        let mut totals: HashMap<String, (String, String, u32, u32)> = HashMap::new();
        for d in data {
            for a in &d.apps {
                let e = totals.entry(a.exe.clone()).or_insert((
                    a.name.clone(),
                    a.cat.clone(),
                    a.color,
                    0,
                ));
                e.3 += a.total();
            }
        }
        let mut list: Vec<(String, String, String, u32, u32)> = totals
            .into_iter()
            .map(|(e, (n, c, col, s))| (e, n, c, col, s))
            .collect();
        list.sort_by(|a, b| b.4.cmp(&a.4).then(a.0.cmp(&b.0)));
        let total: f32 = list.iter().map(|a| a.4 as f32).sum();
        let ndays = data.len().max(1) as f32;

        let series = self.build_series(data);
        let npts = if self.mode == Mode::Day {
            24
        } else {
            data.len()
        };
        let cols = Self::cols_of(&series, npts);
        let mx = cols
            .iter()
            .map(|s| s.iter().map(|x| x.1).sum::<f32>())
            .fold(0.0, f32::max);
        let (labels, names, gap, every) = self.x_labels(data);
        let tips: Vec<String> = names
            .iter()
            .zip(&cols)
            .map(|(n, s)| format!("{}: {}", n, fmt(s.iter().map(|x| x.1).sum())))
            .collect();
        let (ymax, avg) = match self.mode {
            Mode::Day => (nice_max(mx, &[900.0, 1800.0, 2700.0, 3600.0]), 0.0),
            Mode::Week => (
                nice_max(
                    mx,
                    &[
                        3600.0, 7200.0, 14400.0, 21600.0, 28800.0, 43200.0, 57600.0, 86400.0,
                    ],
                ),
                total / ndays,
            ),
        };

        let mut sorted: Vec<&Series> = series.iter().collect();
        sorted.sort_by(|a, b| {
            b.total()
                .partial_cmp(&a.total())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let items: Vec<(Color, String, String)> = sorted
            .iter()
            .map(|s| (s.color, s.label.clone(), fmt(s.total())))
            .collect();
        let (lpos, legend_h) = Self::legend_layout(c, &items, cw - 40.0);

        let card_h = 94.0 + CHART_H + 28.0 + legend_h + 8.0;
        self.card(c, Rect::new(cx, y, cw, card_h));
        c.text(cx + 20.0, y + 18.0, "SCREEN TIME", 11.0, true, th.sub);
        let big = if self.mode == Mode::Week {
            total / ndays
        } else {
            total
        };
        let bw_ = c.text(cx + 20.0, y + 34.0, &fmt(big), 34.0, true, th.txt);
        if self.mode == Mode::Week {
            c.text(
                cx + 20.0 + bw_ + 10.0,
                y + 52.0,
                "Daily average",
                13.0,
                false,
                th.sub,
            );
        }
        let after = if self.settings.chart == 3 {
            self.donut(
                c,
                &series,
                cx + 20.0,
                cx + cw - 20.0,
                y + 94.0,
                CHART_H,
                &fmt(total),
            );
            y + 94.0 + CHART_H + 28.0
        } else {
            let axis = fmt_axis;
            let chart = Chart {
                cols,
                labels,
                tips,
                ymax,
                avg,
                axis: &axis,
                clickable: self.mode == Mode::Week,
                gap,
                show_labels_every: every,
                style: self.settings.chart,
                accent: th.sel,
                per_series_lines: false,
            };
            self.chart(c, &chart, cx + 20.0, cx + cw - 20.0, y + 94.0, CHART_H)
        };
        if !items.is_empty() {
            let sy = after + 8.0;
            c.fill_rect(Rect::new(cx + 20.0, sy, cw - 40.0, 1.0), th.line);
            self.legend_draw(c, &items, &lpos, cx + 20.0, sy);
        }
        y += card_h + 16.0;

        // Most Used
        let shown = if self.show_all {
            list.len()
        } else {
            list.len().min(8)
        };
        let more = list.len() > 8;
        let body_h = if list.is_empty() {
            110.0
        } else {
            shown as f32 * 56.0 + if more { 34.0 } else { 0.0 }
        };
        let card = Rect::new(cx, y, cw, 46.0 + body_h + 10.0);
        self.card(c, card);
        c.text(cx + 20.0, y + 18.0, "MOST USED", 11.0, true, th.sub);
        let mut ry = y + 42.0;
        if list.is_empty() {
            c.text_center(
                cx + cw / 2.0,
                ry + 28.0,
                "No activity recorded yet.",
                14.0,
                true,
                th.txt,
            );
            c.text_center(
                cx + cw / 2.0,
                ry + 52.0,
                "Keep using your PC - usage shows up here within a minute.",
                12.0,
                false,
                th.sub,
            );
        } else {
            let top = list[0].4.max(1) as f32;
            for (exe, name, cat, color, secs) in list.iter().take(shown) {
                self.app_row(
                    c,
                    Rect::new(cx + 8.0, ry, cw - 16.0, 52.0),
                    exe,
                    name,
                    cat,
                    rgb(*color),
                    *secs as f32 / top,
                    &fmt(*secs as f32),
                    None,
                );
                ry += 56.0;
            }
            if more {
                let r = Rect::new(cx + 14.0, ry + 2.0, 120.0, 26.0);
                self.hit(r, Act::More);
                c.text(
                    r.x + 6.0,
                    r.y + 4.0,
                    if self.show_all {
                        "Show Less"
                    } else {
                        "Show More"
                    },
                    13.0,
                    false,
                    th.sel,
                );
            }
        }
        y + card.h
    }

    #[allow(clippy::too_many_arguments)]
    fn app_row(
        &mut self,
        c: &mut Canvas,
        r: Rect,
        exe: &str,
        name: &str,
        cat: &str,
        color: Color,
        frac: f32,
        right: &str,
        right_col: Option<Color>,
    ) {
        let th = self.th;
        if self.hit(r, Act::OpenApp(exe.to_string())) {
            c.rrect(r, 8.0, [127, 127, 127, 26]);
        }
        self.app_icon(c, r.x + 8.0, r.y + 9.0, 34.0, exe, name, color);
        let tx = r.x + 54.0;
        let rw = c.text_width(right, 13.0, true).max(56.0);
        let max_w = r.w - 54.0 - rw - 24.0;
        let nm = c.fit(name, max_w, 13.0, true);
        c.text(tx, r.y + 4.0, &nm, 13.0, true, th.txt);
        c.text(tx, r.y + 21.0, cat, 11.5, false, th.sub);
        c.rrect(Rect::new(tx, r.y + 40.0, max_w, 6.0), 3.0, th.track);
        let fw = (max_w * frac.clamp(0.0, 1.0)).max(if frac > 0.0 { 6.0 } else { 0.0 });
        if fw > 0.0 {
            c.rrect_grad(
                Rect::new(tx, r.y + 40.0, fw, 6.0),
                3.0,
                lerp_color(color, rgb(0xffffff), 0.25),
                color,
            );
        }
        c.text_right(
            r.x + r.w - 8.0,
            r.y + 16.0,
            right,
            13.0,
            true,
            right_col.unwrap_or(th.txt),
        );
    }

    fn draw_pickups(&mut self, c: &mut Canvas, data: &[DayView], cx: f32, y: f32, cw: f32) -> f32 {
        let th = self.th;
        let y = self.header(c, "Pickups", cx, y, cw);
        let total: f32 = data
            .iter()
            .map(|d| d.pickups.iter().sum::<u32>() as f32)
            .sum();
        let ndays = data.len().max(1) as f32;
        let orange = rgb(0xff9f0a);
        let npts = if self.mode == Mode::Day {
            24
        } else {
            data.len()
        };
        let vals: Vec<f32> = match self.mode {
            Mode::Day => data[0].pickups.iter().map(|v| *v as f32).collect(),
            Mode::Week => data
                .iter()
                .map(|d| d.pickups.iter().sum::<u32>() as f32)
                .collect(),
        };
        let (labels, names, gap, every) = self.x_labels(data);
        let tips: Vec<String> = names
            .iter()
            .zip(&vals)
            .map(|(n, v)| format!("{}: {}", n, *v as u32))
            .collect();
        let mx = vals.iter().copied().fold(0.0, f32::max);
        let (ymax, avg) = match self.mode {
            Mode::Day => (nice_max(mx, &[4.0, 8.0, 12.0, 20.0, 40.0, 80.0]), 0.0),
            Mode::Week => (
                nice_max(mx, &[10.0, 20.0, 40.0, 80.0, 160.0, 320.0]),
                total / ndays,
            ),
        };
        let cols: Vec<Vec<(Color, f32)>> = (0..npts).map(|i| vec![(orange, vals[i])]).collect();
        let note = "A pickup is counted each time you come back to your PC after being away: lock screen, sleep, or 10+ minutes without input.";
        let note_lines = wrap(c, note, cw - 40.0, 12.0);
        let card_h = 94.0 + CHART_H + 28.0 + 14.0 + note_lines.len() as f32 * 17.0 + 8.0;
        self.card(c, Rect::new(cx, y, cw, card_h));
        c.text(
            cx + 20.0,
            y + 18.0,
            if self.mode == Mode::Week {
                "DAILY AVERAGE"
            } else {
                "TOTAL PICKUPS"
            },
            11.0,
            true,
            th.sub,
        );
        let big = if self.mode == Mode::Week {
            total / ndays
        } else {
            total
        };
        c.text(
            cx + 20.0,
            y + 34.0,
            &format!("{}", big.round() as u32),
            34.0,
            true,
            th.txt,
        );
        let axis = |v: f32| format!("{}", v.round() as u32);
        let style = if self.settings.chart == 3 {
            0
        } else {
            self.settings.chart
        };
        let chart = Chart {
            cols,
            labels,
            tips,
            ymax,
            avg,
            axis: &axis,
            clickable: self.mode == Mode::Week,
            gap,
            show_labels_every: every,
            style,
            accent: orange,
            per_series_lines: false,
        };
        let after = self.chart(c, &chart, cx + 20.0, cx + cw - 20.0, y + 94.0, CHART_H);
        let mut ny = after + 14.0;
        for l in &note_lines {
            c.text(cx + 20.0, ny, l, 12.0, false, th.sub);
            ny += 17.0;
        }
        y + card_h
    }

    fn draw_internet(&mut self, c: &mut Canvas, data: &[DayView], cx: f32, y: f32, cw: f32) -> f32 {
        let th = self.th;
        let y = self.header(c, "Internet", cx, y, cw);
        let npts = if self.mode == Mode::Day {
            24
        } else {
            data.len()
        };
        let (dn, up): (Vec<f32>, Vec<f32>) = match self.mode {
            Mode::Day => (
                data[0].net_dn.iter().map(|v| *v as f32).collect(),
                data[0].net_up.iter().map(|v| *v as f32).collect(),
            ),
            Mode::Week => (
                data.iter()
                    .map(|d| d.net_dn.iter().map(|v| *v as f32).sum())
                    .collect(),
                data.iter()
                    .map(|d| d.net_up.iter().map(|v| *v as f32).sum())
                    .collect(),
            ),
        };
        let (tdn, tup): (f32, f32) = (dn.iter().sum(), up.iter().sum());
        let ndays = data.len().max(1) as f32;
        let series = vec![
            Series {
                label: "Downloaded".into(),
                color: DOWN_BLUE,
                vals: dn.clone(),
            },
            Series {
                label: "Uploaded".into(),
                color: UP_ORANGE,
                vals: up.clone(),
            },
        ];
        let cols = Self::cols_of(&series, npts);
        let mx = cols
            .iter()
            .map(|s| s.iter().map(|x| x.1).sum::<f32>())
            .fold(0.0, f32::max);
        let ymax = nice_ceil(mx.max(256.0));
        let (labels, names, gap, every) = self.x_labels(data);
        let tips: Vec<String> = (0..npts)
            .map(|i| format!("{}: down {}, up {}", names[i], fmt_kb(dn[i]), fmt_kb(up[i])))
            .collect();
        let avg = if self.mode == Mode::Week {
            (tdn + tup) / ndays
        } else {
            0.0
        };
        let items = vec![
            (DOWN_BLUE, "Downloaded".to_string(), fmt_kb(tdn)),
            (UP_ORANGE, "Uploaded".to_string(), fmt_kb(tup)),
        ];
        let (lpos, legend_h) = Self::legend_layout(c, &items, cw - 40.0);

        let stats_h = 64.0;
        let card_h = 20.0 + stats_h + 10.0 + CHART_H + 28.0 + legend_h + 8.0;
        self.card(c, Rect::new(cx, y, cw, card_h));
        let col_w = (cw - 40.0) / 3.0;
        let blocks = [
            ("DOWNLOADED", fmt_kb(tdn), DOWN_BLUE),
            ("UPLOADED", fmt_kb(tup), UP_ORANGE),
            (
                if self.mode == Mode::Week {
                    "DAILY AVERAGE"
                } else {
                    "TOTAL"
                },
                fmt_kb(if self.mode == Mode::Week {
                    (tdn + tup) / ndays
                } else {
                    tdn + tup
                }),
                th.txt,
            ),
        ];
        for (i, (cap, val, col)) in blocks.iter().enumerate() {
            let bx = cx + 20.0 + i as f32 * col_w;
            c.text(bx, y + 18.0, cap, 11.0, true, th.sub);
            if i < 2 {
                self.arrow(c, bx + 6.0, y + 49.0, i == 0, *col);
                c.text(bx + 18.0, y + 36.0, val, 20.0, true, th.txt);
            } else {
                c.text(bx, y + 36.0, val, 20.0, true, th.txt);
            }
        }
        let style = if self.settings.chart == 3 {
            0
        } else {
            self.settings.chart
        };
        let axis = fmt_kb;
        let chart = Chart {
            cols,
            labels,
            tips,
            ymax,
            avg,
            axis: &axis,
            clickable: self.mode == Mode::Week,
            gap,
            show_labels_every: every,
            style,
            accent: DOWN_BLUE,
            per_series_lines: true,
        };
        let after = self.chart(
            c,
            &chart,
            cx + 20.0,
            cx + cw - 20.0,
            y + 20.0 + stats_h + 10.0,
            CHART_H,
        );
        let sy = after + 8.0;
        c.fill_rect(Rect::new(cx + 20.0, sy, cw - 40.0, 1.0), th.line);
        self.legend_draw(c, &items, &lpos, cx + 20.0, sy);
        let mut y = y + card_h + 16.0;

        if !self.settings.track_net {
            let r = Rect::new(cx, y, cw, 64.0);
            self.card(c, r);
            c.text(
                cx + 20.0,
                y + 14.0,
                "Internet tracking is off",
                13.0,
                true,
                th.txt,
            );
            c.text(
                cx + 20.0,
                y + 34.0,
                "Turn it on in Settings to see how much you download and upload.",
                12.0,
                false,
                th.sub,
            );
            y += 80.0;
        }

        // breakdown list
        let rows: Vec<(String, f32, f32)> = match self.mode {
            Mode::Week => data
                .iter()
                .rev()
                .map(|d| {
                    (
                        format!("{}, {}", WEEKDAYS[weekday(d.days)], day_label(d.days)),
                        d.net_dn.iter().sum::<u32>() as f32,
                        d.net_up.iter().sum::<u32>() as f32,
                    )
                })
                .collect(),
            Mode::Day => {
                let mut hrs: Vec<(usize, f32, f32)> = (0..24)
                    .map(|h| (h, dn[h], up[h]))
                    .filter(|x| x.1 + x.2 > 0.0)
                    .collect();
                hrs.sort_by(|a, b| {
                    (b.1 + b.2)
                        .partial_cmp(&(a.1 + a.2))
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                hrs.into_iter()
                    .take(5)
                    .map(|(h, d, u)| (hour_label(h).to_string(), d, u))
                    .collect()
            }
        };
        let title = if self.mode == Mode::Week {
            "EACH DAY"
        } else {
            "BUSIEST HOURS"
        };
        let top_total = rows.iter().map(|r| r.1 + r.2).fold(1.0, f32::max);
        let body = if rows.is_empty() {
            60.0
        } else {
            rows.len() as f32 * 40.0 + 6.0
        };
        self.card(c, Rect::new(cx, y, cw, 46.0 + body));
        c.text(cx + 20.0, y + 18.0, title, 11.0, true, th.sub);
        if rows.is_empty() {
            c.text_center(
                cx + cw / 2.0,
                y + 56.0,
                "No internet usage recorded yet.",
                13.0,
                false,
                th.sub,
            );
        }
        let mut ry = y + 42.0;
        for (label, d, u) in &rows {
            c.text(cx + 20.0, ry + 2.0, label, 13.0, true, th.txt);
            let right = format!("{}   {}", fmt_kb(*d), fmt_kb(*u));
            let rw = c.text_width(&right, 12.0, false);
            c.text_right(cx + cw - 20.0, ry + 3.0, &right, 12.0, false, th.sub);
            let _ = rw;
            let bar_w = cw - 40.0;
            c.rrect(Rect::new(cx + 20.0, ry + 24.0, bar_w, 6.0), 3.0, th.track);
            let (wd, wu) = (bar_w * d / top_total, bar_w * u / top_total);
            if wd > 0.0 {
                c.rrect(
                    Rect::new(cx + 20.0, ry + 24.0, wd.max(6.0), 6.0),
                    3.0,
                    DOWN_BLUE,
                );
            }
            if wu > 0.0 {
                c.rrect(
                    Rect::new(cx + 20.0 + wd, ry + 24.0, wu.max(6.0), 6.0),
                    3.0,
                    UP_ORANGE,
                );
            }
            ry += 40.0;
        }
        y += 46.0 + body + 16.0;

        let note = "Shows the traffic of your Wi-Fi, Ethernet and mobile adapters while Screen Time is running. A per-app breakdown needs administrator access, which this app never asks for.";
        let lines = wrap(c, note, cw - 8.0, 12.0);
        for l in &lines {
            c.text(cx + 4.0, y, l, 12.0, false, th.sub);
            y += 17.0;
        }
        y
    }

    /// Tiny down/up arrow.
    fn arrow(&self, c: &mut Canvas, x: f32, y: f32, down: bool, col: Color) {
        let d = if down { 1.0 } else { -1.0 };
        c.line(x, y - 5.0 * d, x, y + 5.0 * d, 2.0, col);
        c.line(x - 3.6, y + 1.6 * d, x, y + 5.2 * d, 2.0, col);
        c.line(x + 3.6, y + 1.6 * d, x, y + 5.2 * d, 2.0, col);
    }

    fn draw_limits(
        &mut self,
        c: &mut Canvas,
        limits: &[(String, String, u32)],
        cx: f32,
        y: f32,
        cw: f32,
    ) -> f32 {
        let th = self.th;
        c.text(cx, y, "App Limits", 22.0, true, th.txt);
        let b = Rect::new(cx + cw - 110.0, y, 110.0, 30.0);
        let hot = self.hit(b, Act::AddLimit);
        c.rrect_grad(
            b,
            9.0,
            if hot { rgb(0x4aa3ff) } else { rgb(0x2b93ff) },
            th.sel,
        );
        c.rrect_stroke(b, 9.0, 1.0, [255, 255, 255, 60]);
        c.text_center(
            b.x + 55.0,
            b.y + 6.0,
            "Add Limit...",
            13.0,
            true,
            rgb(0xffffff),
        );
        let y = y + 46.0;
        let body = if limits.is_empty() {
            130.0
        } else {
            limits.len() as f32 * 56.0 + 10.0
        };
        self.card(c, Rect::new(cx, y, cw, body + 12.0));
        if limits.is_empty() {
            c.text_center(cx + cw / 2.0, y + 40.0, "No limits set", 15.0, true, th.txt);
            c.text_center(
                cx + cw / 2.0,
                y + 66.0,
                "Choose an app and a daily time limit.",
                12.0,
                false,
                th.sub,
            );
            c.text_center(
                cx + cw / 2.0,
                y + 84.0,
                "You'll get a reminder when you reach it.",
                12.0,
                false,
                th.sub,
            );
        } else {
            let mut ry = y + 10.0;
            for (exe, name, mins) in limits {
                let used = self.used_today.get(exe).copied().unwrap_or(0) as f32;
                let lim = *mins as f32 * 60.0;
                let over = used >= lim;
                let frac = (used / lim).min(1.0);
                let right = if over {
                    "Limit reached".to_string()
                } else {
                    format!("{} left", fmt(lim - used))
                };
                let color = rgb(store::color_for(&mut store::lock(&self.shared), exe));
                let r = Rect::new(cx + 8.0, ry, cw - 16.0, 52.0);
                if self.hit(r, Act::OpenApp(exe.clone())) {
                    c.rrect(r, 8.0, [127, 127, 127, 26]);
                }
                self.app_icon(c, r.x + 8.0, r.y + 9.0, 34.0, exe, name, color);
                let tx = r.x + 54.0;
                let rw = c.text_width(&right, 13.0, true).max(80.0);
                let tw = r.w - 54.0 - rw - 24.0;
                let nm = c.fit(name, tw, 13.0, true);
                c.text(tx, r.y + 4.0, &nm, 13.0, true, th.txt);
                c.text(
                    tx,
                    r.y + 21.0,
                    &format!("{} of {} today", fmt(used), fmt(lim)),
                    11.5,
                    false,
                    th.sub,
                );
                let col = if over { rgb(0xff453a) } else { color };
                c.rrect(Rect::new(tx, r.y + 40.0, tw, 6.0), 3.0, th.track);
                if frac > 0.0 {
                    c.rrect_grad(
                        Rect::new(tx, r.y + 40.0, (tw * frac).max(6.0), 6.0),
                        3.0,
                        lerp_color(col, rgb(0xffffff), 0.25),
                        col,
                    );
                }
                c.text_right(
                    r.x + r.w - 8.0,
                    r.y + 16.0,
                    &right,
                    13.0,
                    true,
                    if over { rgb(0xff453a) } else { th.txt },
                );
                ry += 56.0;
            }
        }
        y + body + 12.0
    }

    fn draw_settings(&mut self, c: &mut Canvas, cx: f32, y: f32, cw: f32) -> f32 {
        let th = self.th;
        c.text(cx, y, "Settings", 22.0, true, th.txt);
        let y = y + 46.0;
        const ROW: f32 = 74.0;
        let rows = 9.0;
        let card_h = rows * ROW + 6.0;
        self.card(c, Rect::new(cx, y, cw, card_h));
        let x0 = cx + 20.0;
        let right = cx + cw - 20.0;
        let mut ry = y + 3.0;

        let row_head = |c: &mut Canvas, ry: f32, title: &str, sub: &str| {
            c.text(x0, ry + 15.0, title, 13.0, true, th.txt);
            c.text(x0, ry + 35.0, sub, 12.0, false, th.sub);
        };
        let divider =
            |c: &mut Canvas, ry: f32| c.fill_rect(Rect::new(x0, ry, cw - 40.0, 1.0), th.line);

        // 1 appearance
        row_head(c, ry, "Appearance", "System follows your Windows mode.");
        let sw = 228.0f32.min(cw * 0.5);
        self.glass_seg(
            c,
            Rect::new(right - sw, ry + 19.0, sw, 32.0),
            &["System", "Light", "Dark"],
            self.settings.appearance as usize,
            "seg_appearance",
            vec![
                Act::SetAppearance(0),
                Act::SetAppearance(1),
                Act::SetAppearance(2),
            ],
        );
        ry += ROW;
        divider(c, ry);

        // 2 chart style
        row_head(
            c,
            ry,
            "Chart style",
            "How App Usage and other charts are drawn.",
        );
        let sw = 288.0f32.min(cw * 0.55);
        self.glass_seg(
            c,
            Rect::new(right - sw, ry + 19.0, sw, 32.0),
            &["Bar", "Line", "Area", "Donut"],
            self.settings.chart as usize,
            "seg_chart",
            vec![
                Act::SetChart(0),
                Act::SetChart(1),
                Act::SetChart(2),
                Act::SetChart(3),
            ],
        );
        ry += ROW;
        divider(c, ry);

        // 3 colour grouping
        row_head(
            c,
            ry,
            "Color charts by",
            "Each app gets its own color, or group by category.",
        );
        let sw = 200.0f32.min(cw * 0.45);
        self.glass_seg(
            c,
            Rect::new(right - sw, ry + 19.0, sw, 32.0),
            &["Apps", "Categories"],
            self.settings.group as usize,
            "seg_group",
            vec![Act::SetGroup(0), Act::SetGroup(1)],
        );
        ry += ROW;
        divider(c, ry);

        // 4 start at sign-in
        row_head(
            c,
            ry,
            "Start tracking when I sign in",
            "Runs silently in the background.",
        );
        let on = self.autostart;
        self.glass_toggle(
            c,
            "tg_auto",
            Rect::new(right - 50.0, ry + 22.0, 50.0, 30.0),
            on,
            Act::Autostart,
        );
        ry += ROW;
        divider(c, ry);

        // 5 internet tracking
        row_head(
            c,
            ry,
            "Track internet usage",
            "Counts data downloaded and uploaded on this PC.",
        );
        let on = self.settings.track_net;
        self.glass_toggle(
            c,
            "tg_net",
            Rect::new(right - 50.0, ry + 22.0, 50.0, 30.0),
            on,
            Act::ToggleNet,
        );
        ry += ROW;
        divider(c, ry);

        // 6 export
        row_head(
            c,
            ry,
            "Export your data",
            "Saves files to Documents > ScreenTime Exports.",
        );
        for (i, (label, act)) in [("JSON", Act::ExportJson), ("CSV", Act::ExportCsv)]
            .into_iter()
            .enumerate()
        {
            let b = Rect::new(right - 76.0 - i as f32 * 86.0, ry + 20.0, 76.0, 32.0);
            let hot = self.hit(b, act);
            c.rrect_grad(
                b,
                9.0,
                if hot { rgb(0x4aa3ff) } else { rgb(0x2b93ff) },
                th.sel,
            );
            c.rrect_grad(
                Rect::new(b.x + 1.0, b.y + 1.0, b.w - 2.0, b.h * 0.5),
                8.0,
                [255, 255, 255, 60],
                [255, 255, 255, 0],
            );
            c.rrect_stroke(b, 9.0, 1.0, [255, 255, 255, 60]);
            c.text_center(b.x + 38.0, b.y + 8.0, label, 13.0, true, rgb(0xffffff));
        }
        ry += ROW;
        divider(c, ry);

        // 7 away detection
        row_head(
            c,
            ry,
            "Away detection",
            "No input for 10 minutes, a locked screen or sleep",
        );
        c.text(
            x0,
            ry + 51.0,
            "is not counted as screen time.",
            12.0,
            false,
            th.sub,
        );
        ry += ROW;
        divider(c, ry);

        // 8 privacy
        c.text(
            x0,
            ry + 15.0,
            "Your data stays on this PC",
            13.0,
            true,
            th.txt,
        );
        let dir = c.fit(&self.data_dir, cw - 40.0, 12.0, false);
        c.text(x0, ry + 35.0, &dir, 12.0, false, th.sub);
        c.text(
            x0,
            ry + 51.0,
            "Nothing is uploaded. No internet connection is used.",
            12.0,
            false,
            th.sub,
        );
        ry += ROW;
        divider(c, ry);

        // 9 quit
        row_head(
            c,
            ry,
            "Stop tracking",
            "Quits the tracker until you open Screen Time again.",
        );
        let q = Rect::new(right - 70.0, ry + 20.0, 70.0, 32.0);
        let hot = self.hit(q, Act::Quit);
        c.rrect_grad(
            q,
            9.0,
            if hot { rgb(0xff6f66) } else { rgb(0xff5a50) },
            rgb(0xff453a),
        );
        c.rrect_stroke(q, 9.0, 1.0, [255, 255, 255, 60]);
        c.text_center(q.x + 35.0, q.y + 8.0, "Quit", 13.0, true, rgb(0xffffff));
        y + card_h
    }

    fn draw_modal(&mut self, c: &mut Canvas, m: &Modal, w: f32, h: f32) {
        let th = self.th;
        self.hits.clear();
        c.fill_rect(Rect::new(0.0, 0.0, w, h), [0, 0, 0, 105]);
        self.hit(Rect::new(0.0, 0.0, w, h), Act::MCancel);
        let mw = 360.0;
        let mh = match m {
            Modal::Limit { .. } => 270.0,
            Modal::Picker { apps } => 112.0 + apps.len() as f32 * 42.0,
        };
        let mx = (w - mw) / 2.0;
        let my = ((h - mh) / 2.0).max(10.0);
        let box_ = Rect::new(mx, my, mw, mh);
        c.rrect(
            Rect::new(mx - 1.0, my - 1.0, mw + 2.0, mh + 2.0),
            15.0,
            th.line,
        );
        c.rrect(box_, 14.0, th.card);
        self.hit(box_, Act::Nothing);
        let x0 = mx + 22.0;
        let iw = mw - 44.0;
        match m {
            Modal::Limit {
                exe,
                name,
                minutes,
                cat,
                had_limit,
            } => {
                let color = rgb(store::color_for(&mut store::lock(&self.shared), exe));
                self.app_icon(c, x0, my + 18.0, 38.0, exe, name, color);
                let nm = c.fit(name, iw - 50.0, 17.0, true);
                c.text(x0 + 50.0, my + 20.0, &nm, 17.0, true, th.txt);
                c.text(x0 + 50.0, my + 44.0, exe, 11.5, false, th.sub);
                c.text(x0, my + 74.0, "DAILY LIMIT", 11.0, true, th.sub);
                let row_y = my + 94.0;
                for (i, (act, right)) in [(Act::MMinus, false), (Act::MPlus, true)]
                    .iter()
                    .enumerate()
                {
                    let b = Rect::new(if i == 0 { x0 } else { x0 + iw - 40.0 }, row_y, 40.0, 34.0);
                    let hot = self.hit(b, act.clone());
                    c.rrect(b, 8.0, if hot { th.line } else { th.seg });
                    let (bx, by) = (b.x + 20.0, b.y + 17.0);
                    c.line(bx - 6.0, by, bx + 6.0, by, 2.0, th.txt);
                    if *right {
                        c.line(bx, by - 6.0, bx, by + 6.0, 2.0, th.txt);
                    }
                }
                let val = if *minutes == 0 {
                    "No limit".to_string()
                } else {
                    fmt(*minutes as f32 * 60.0)
                };
                c.text_center(x0 + iw / 2.0, row_y + 7.0, &val, 16.0, true, th.txt);
                c.text(x0, my + 146.0, "CATEGORY", 11.0, true, th.sub);
                let cy = my + 166.0;
                for (i, act) in [Act::MCatPrev, Act::MCatNext].iter().enumerate() {
                    let b = Rect::new(if i == 0 { x0 } else { x0 + iw - 40.0 }, cy, 40.0, 34.0);
                    let hot = self.hit(b, act.clone());
                    c.rrect(b, 8.0, if hot { th.line } else { th.seg });
                    self.chevron(c, b.x + 20.0, b.y + 17.0, i == 1, th.txt);
                }
                let (cname, ccol) = if *cat == 0 {
                    ("Automatic", th.sub)
                } else {
                    (
                        apps::CATEGORIES[*cat - 1],
                        cat_color(apps::CATEGORIES[*cat - 1]),
                    )
                };
                let tw = c.text_width(cname, 14.0, true);
                let sx = x0 + iw / 2.0 - (tw + 16.0) / 2.0;
                c.circle(sx + 5.0, cy + 17.0, 5.0, ccol);
                c.text(sx + 16.0, cy + 8.0, cname, 14.0, true, th.txt);
                let by = my + mh - 52.0;
                if *had_limit {
                    let r = Rect::new(x0, by + 4.0, 110.0, 28.0);
                    self.hit(r, Act::MRemove);
                    c.text(r.x, r.y + 5.0, "Remove limit", 13.0, false, rgb(0xff453a));
                }
                let save = Rect::new(x0 + iw - 76.0, by, 76.0, 34.0);
                let cancel = Rect::new(save.x - 84.0, by, 76.0, 34.0);
                let hc = self.hit(cancel, Act::MCancel);
                let hs = self.hit(save, Act::MSave);
                c.rrect(cancel, 9.0, if hc { th.line } else { th.seg });
                c.text_center(
                    cancel.x + 38.0,
                    cancel.y + 8.0,
                    "Cancel",
                    13.0,
                    false,
                    th.txt,
                );
                c.rrect_grad(
                    save,
                    9.0,
                    if hs { rgb(0x4aa3ff) } else { rgb(0x2b93ff) },
                    th.sel,
                );
                c.rrect_stroke(save, 9.0, 1.0, [255, 255, 255, 60]);
                c.text_center(
                    save.x + 38.0,
                    save.y + 8.0,
                    "Save",
                    13.0,
                    true,
                    rgb(0xffffff),
                );
            }
            Modal::Picker { apps } => {
                c.text(x0, my + 20.0, "Choose an App", 17.0, true, th.txt);
                c.text(
                    x0,
                    my + 44.0,
                    "Pick the app you want to limit.",
                    12.0,
                    false,
                    th.sub,
                );
                let mut ry = my + 72.0;
                for (exe, name) in apps {
                    let r = Rect::new(mx + 10.0, ry, mw - 20.0, 38.0);
                    if self.hit(r, Act::Pick(exe.clone())) {
                        c.rrect(r, 8.0, [127, 127, 127, 30]);
                    }
                    let color = rgb(store::color_for(&mut store::lock(&self.shared), exe));
                    self.app_icon(c, r.x + 8.0, r.y + 5.0, 28.0, exe, name, color);
                    let nm = c.fit(name, r.w - 60.0, 13.0, true);
                    c.text(r.x + 46.0, r.y + 10.0, &nm, 13.0, true, th.txt);
                    ry += 42.0;
                }
                let cancel = Rect::new(x0 + iw - 76.0, my + mh - 50.0, 76.0, 34.0);
                let hc = self.hit(cancel, Act::MCancel);
                c.rrect(cancel, 9.0, if hc { th.line } else { th.seg });
                c.text_center(
                    cancel.x + 38.0,
                    cancel.y + 8.0,
                    "Cancel",
                    13.0,
                    false,
                    th.txt,
                );
            }
        }
    }
}

/// Simple word wrap by measured width.
fn wrap(c: &mut Canvas, text: &str, max_w: f32, size: f32) -> Vec<String> {
    let mut lines = vec![];
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let t = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if !cur.is_empty() && c.text_width(&t, size, false) > max_w {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        } else {
            cur = t;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

// Used by the headless snapshot helper in win.rs.
impl App {
    #[allow(dead_code)]
    pub fn debug_set(&mut self, view: View, mode: Mode, off: i64) {
        self.view = view;
        self.mode = mode;
        self.off = off;
        self.scroll = 0.0;
        self.refresh();
    }
    #[allow(dead_code)]
    pub fn debug_open_limit(&mut self, exe: &str) {
        self.open_limit(exe);
    }
    #[allow(dead_code)]
    pub fn debug_mouse(&mut self, x: f32, y: f32) {
        self.mx = x;
        self.my = y;
    }
    #[allow(dead_code)]
    pub fn debug_style(&mut self, appearance: u8, chart: u8, group: u8) {
        self.settings.appearance = appearance;
        self.settings.chart = chart;
        self.settings.group = group;
        self.apply_theme();
    }
    #[allow(dead_code)]
    pub fn debug_close_modal(&mut self) {
        self.modal = None;
    }
    #[allow(dead_code)]
    pub fn debug_scroll(&mut self, s: f32) {
        self.scroll = s;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_overshoots_then_settles() {
        assert!(ease(0.0).abs() < 1e-5);
        assert!((ease(1.0) - 1.0).abs() < 1e-5);
        assert!(
            (0..100).any(|i| ease(i as f32 / 100.0) > 1.01),
            "springy overshoot expected"
        );
    }

    #[test]
    fn nice_numbers() {
        assert_eq!(nice_ceil(0.0), 1.0);
        assert_eq!(nice_ceil(130.0), 200.0);
        assert_eq!(nice_ceil(4100.0), 5000.0);
        assert_eq!(nice_ceil(9000.0), 10000.0);
    }

    #[test]
    fn byte_formatting() {
        assert_eq!(fmt_kb(0.0), "0 KB");
        assert_eq!(fmt_kb(512.0), "512 KB");
        assert_eq!(fmt_kb(2048.0), "2.0 MB");
        assert_eq!(fmt_kb(3.0 * 1024.0 * 1024.0), "3.00 GB");
    }

    #[test]
    fn time_formatting() {
        assert_eq!(fmt(45.0), "45s");
        assert_eq!(fmt(3600.0 + 120.0), "1h 2m");
    }
}
