use crate::config::VeloConfig;
use serde::Deserialize;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};

const DEFAULT_PRAYERS: [(&str, &str); 5] = [
    ("Fajr", "05:54"),
    ("Dhuhr", "13:12"),
    ("Asr", "16:31"),
    ("Maghrib", "19:14"),
    ("Isha", "20:26"),
];

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct LocalClockTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLocalTime(lp_system_time: *mut LocalClockTime);
}

/// Returns the current local wall-clock time formatted as 24-hour HH:MM:SS.
pub fn current_clock_hhmmss() -> String {
    let mut st = LocalClockTime::default();
    unsafe {
        GetLocalTime(&mut st);
    }
    format!("{:02}:{:02}:{:02}", st.hour, st.minute, st.second)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PomodoroMode {
    Work = 0,
    ShortBreak = 1,
    LongBreak = 2,
}

#[derive(Debug, Clone)]
pub struct PrayerRow {
    pub name: &'static str,
    pub time: String,
    pub is_next: bool,
    pub mins_until: Option<u32>,
}

/// Standalone countdown timer for the Top Notch Timer tab.
pub struct CountdownTimer {
    configured_secs: u64,
    remaining: Duration,
    running: bool,
    finished: bool,
    last_tick: Instant,
    label_cache: String,
}

impl CountdownTimer {
    pub fn new() -> Self {
        let configured_secs = 300;
        Self {
            configured_secs,
            remaining: Duration::from_secs(configured_secs),
            running: false,
            finished: false,
            last_tick: Instant::now(),
            label_cache: format_timer_hms(configured_secs),
        }
    }

    pub fn set_preset_secs(&mut self, secs: u64) {
        self.configured_secs = secs.clamp(10, 35999);
        self.reset();
    }

    pub fn adjust_secs(&mut self, delta: i64) {
        let next = (self.configured_secs as i64 + delta).clamp(10, 35999) as u64;
        self.configured_secs = next;
        if self.running {
            let cur_rem = self.remaining.as_secs() as i64;
            let next_rem = (cur_rem + delta).clamp(1, 35999) as u64;
            self.remaining = Duration::from_secs(next_rem);
            self.finished = false;
            self.refresh_label();
        } else {
            self.reset();
        }
    }

    pub fn toggle_running(&mut self) {
        if self.remaining.is_zero() || self.finished {
            self.reset();
        }
        self.running = !self.running;
        self.finished = false;
        self.last_tick = Instant::now();
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.finished = false;
        self.remaining = Duration::from_secs(self.configured_secs);
        self.last_tick = Instant::now();
        self.refresh_label();
    }

    /// Advances the timer and returns `true` once when the countdown hits 00:00.
    pub fn tick(&mut self) -> bool {
        if !self.running {
            self.last_tick = Instant::now();
            return false;
        }
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.last_tick);
        self.last_tick = now;
        self.remaining = self.remaining.saturating_sub(elapsed);
        self.refresh_label();
        if self.remaining.is_zero() {
            self.running = false;
            self.finished = true;
            return true;
        }
        false
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    pub fn configured_secs(&self) -> u64 {
        self.configured_secs
    }

    pub fn progress_fraction(&self) -> f32 {
        if self.configured_secs == 0 {
            return 0.0;
        }
        let rem = self.remaining.as_secs_f32();
        (1.0 - rem / (self.configured_secs as f32)).clamp(0.0, 1.0)
    }

    pub fn label(&self) -> &str {
        &self.label_cache
    }

    fn refresh_label(&mut self) {
        let secs = self.remaining.as_secs();
        self.label_cache = format_timer_hms(secs);
    }
}

fn format_timer_hms(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{}:{:02}:{:02}", h, m, s)
    } else {
        format!("{:02}:{:02}", m, s)
    }
}

#[derive(Debug, Clone)]
struct LivePrayerData {
    city: String,
    country: String,
    latitude: f64,
    longitude: f64,
    timings: [(&'static str, String); 5],
    status_hint: String,
    fetched_ymd: (u16, u16, u16),
}

#[derive(Deserialize)]
struct PrayerGeocodeResponse {
    results: Option<Vec<PrayerGeocodeCity>>,
}

#[derive(Deserialize)]
struct PrayerGeocodeCity {
    name: String,
    country: Option<String>,
    latitude: f64,
    longitude: f64,
}

#[derive(Deserialize)]
struct AladhanResponse {
    data: Option<AladhanData>,
}

#[derive(Deserialize)]
struct AladhanData {
    timings: Option<AladhanTimings>,
}

#[derive(Deserialize)]
struct AladhanTimings {
    #[serde(rename = "Fajr")]
    fajr: Option<String>,
    #[serde(rename = "Dhuhr")]
    dhuhr: Option<String>,
    #[serde(rename = "Asr")]
    asr: Option<String>,
    #[serde(rename = "Maghrib")]
    maghrib: Option<String>,
    #[serde(rename = "Isha")]
    isha: Option<String>,
}

pub struct DailyScheduler {
    work_secs: u64,
    short_secs: u64,
    long_secs: u64,
    mode: PomodoroMode,
    total_secs: u64,
    remaining: Duration,
    running: bool,
    last_tick: Instant,
    label_cache: String,
    prayer_state: Arc<Mutex<LivePrayerData>>,
    adhan_alerts: bool,
    notified_keys: HashSet<(u16, u16, u16, usize, u8)>,
}

impl DailyScheduler {
    pub fn from_config(cfg: &VeloConfig) -> Self {
        let work_secs = (cfg.pomodoro.work_minutes.max(1) as u64) * 60;
        let short_secs = (cfg.pomodoro.short_break_minutes.max(1) as u64) * 60;
        let long_secs = (cfg.pomodoro.long_break_minutes.max(1) as u64) * 60;
        let timings = [
            ("Fajr", DEFAULT_PRAYERS[0].1.to_string()),
            ("Dhuhr", DEFAULT_PRAYERS[1].1.to_string()),
            ("Asr", DEFAULT_PRAYERS[2].1.to_string()),
            ("Maghrib", DEFAULT_PRAYERS[3].1.to_string()),
            ("Isha", DEFAULT_PRAYERS[4].1.to_string()),
        ];
        let prayer_state = Arc::new(Mutex::new(LivePrayerData {
            city: cfg.daily.city.clone(),
            country: cfg.daily.country.clone(),
            latitude: cfg.daily.latitude,
            longitude: cfg.daily.longitude,
            timings,
            status_hint: "Syncing...".to_string(),
            fetched_ymd: (0, 0, 0),
        }));
        spawn_prayer_fetch(prayer_state.clone());

        Self {
            work_secs,
            short_secs,
            long_secs,
            mode: PomodoroMode::Work,
            total_secs: work_secs,
            remaining: Duration::from_secs(work_secs),
            running: false,
            last_tick: Instant::now(),
            label_cache: format!("{:02}:00", work_secs / 60),
            prayer_state,
            adhan_alerts: cfg.daily.adhan_alerts,
            notified_keys: HashSet::new(),
        }
    }

    pub fn tick(&mut self) {
        if !self.running {
            self.last_tick = Instant::now();
            return;
        }
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.last_tick);
        self.last_tick = now;
        self.remaining = self.remaining.saturating_sub(elapsed);
        if self.remaining.is_zero() {
            self.running = false;
        }
        self.refresh_label();
    }

    pub fn toggle_running(&mut self) {
        if self.remaining.is_zero() {
            self.reset();
        }
        self.running = !self.running;
        self.last_tick = Instant::now();
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.remaining = Duration::from_secs(self.total_secs);
        self.last_tick = Instant::now();
        self.refresh_label();
    }

    pub fn set_mode(&mut self, mode_id: u8) {
        self.mode = match mode_id {
            1 => PomodoroMode::ShortBreak,
            2 => PomodoroMode::LongBreak,
            _ => PomodoroMode::Work,
        };
        self.total_secs = match self.mode {
            PomodoroMode::Work => self.work_secs,
            PomodoroMode::ShortBreak => self.short_secs,
            PomodoroMode::LongBreak => self.long_secs,
        };
        self.reset();
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn mode_id(&self) -> u8 {
        self.mode as u8
    }

    pub fn mode_label(&self) -> &'static str {
        match self.mode {
            PomodoroMode::Work => "Deep Focus",
            PomodoroMode::ShortBreak => "Short Break",
            PomodoroMode::LongBreak => "Long Break",
        }
    }

    pub fn progress_fraction(&self) -> f32 {
        if self.total_secs == 0 {
            return 0.0;
        }
        let rem = self.remaining.as_secs_f32();
        (1.0 - rem / (self.total_secs as f32)).clamp(0.0, 1.0)
    }

    pub fn pomodoro_label(&self) -> &str {
        &self.label_cache
    }

    pub fn city_label(&self) -> String {
        if let Ok(g) = self.prayer_state.lock() {
            if g.country.is_empty() {
                g.city.clone()
            } else {
                format!("{}, {}", g.city, g.country)
            }
        } else {
            "Kuala Lumpur, Malaysia".to_string()
        }
    }

    pub fn status_hint(&self) -> String {
        self.prayer_state
            .lock()
            .map(|g| g.status_hint.clone())
            .unwrap_or_default()
    }

    pub fn adhan_alerts_enabled(&self) -> bool {
        self.adhan_alerts
    }

    pub fn toggle_adhan_alerts(&mut self) -> bool {
        self.adhan_alerts = !self.adhan_alerts;
        VeloConfig::save_daily_alerts(self.adhan_alerts);
        self.adhan_alerts
    }

    pub fn search_location(&mut self, query_city: String) {
        let state = self.prayer_state.clone();
        if let Ok(mut g) = state.lock() {
            g.status_hint = format!("Searching {}...", query_city);
        }
        std::thread::spawn(move || {
            let encoded = url_encode_query(&query_city);
            let path = format!(
                "/v1/search?name={}&count=1&language=en&format=json",
                encoded
            );
            if let Some(body) =
                crate::lyrics::winhttp_https_get("geocoding-api.open-meteo.com", &path)
            {
                if let Ok(geo) = serde_json::from_str::<PrayerGeocodeResponse>(&body) {
                    if let Some(first) = geo.results.and_then(|mut v| v.drain(..).next()) {
                        let country = first.country.unwrap_or_default();
                        if let Ok(mut g) = state.lock() {
                            g.city = first.name.clone();
                            g.country = country.clone();
                            g.latitude = first.latitude;
                            g.longitude = first.longitude;
                            g.status_hint = "Syncing prayers...".to_string();
                        }
                        VeloConfig::save_daily_location(
                            &first.name,
                            &country,
                            first.latitude,
                            first.longitude,
                        );
                        fetch_prayers_once(&state);
                        return;
                    }
                }
            }
            if let Ok(mut g) = state.lock() {
                g.status_hint = "City not found".to_string();
            }
        });
    }

    pub fn refresh_prayers(&self) {
        if let Ok(mut g) = self.prayer_state.lock() {
            g.status_hint = "Refreshing...".to_string();
        }
        spawn_prayer_fetch(self.prayer_state.clone());
    }

    pub fn upcoming_prayer_alert(&self) -> Option<(String, u32)> {
        if !self.adhan_alerts {
            return None;
        }
        for row in self.prayer_rows() {
            if row.is_next {
                if let Some(mins) = row.mins_until {
                    if mins <= 10 {
                        return Some((row.name.to_string(), mins));
                    }
                }
            }
        }
        None
    }

    /// Checks whether a prayer time is <= 10 minutes away or happening right now,
    /// firing at most once per prayer per day. Also triggers a fresh fetch at midnight rollover.
    pub fn poll_prayer_notification(&mut self) -> Option<(String, String, bool)> {
        let mut st = LocalClockTime::default();
        unsafe {
            GetLocalTime(&mut st);
        }
        let today = (st.year, st.month, st.day);

        let should_refetch = self
            .prayer_state
            .lock()
            .map(|g| g.fetched_ymd != (0, 0, 0) && g.fetched_ymd != today)
            .unwrap_or(false);
        if should_refetch {
            if let Ok(mut g) = self.prayer_state.lock() {
                g.fetched_ymd = today;
            }
            spawn_prayer_fetch(self.prayer_state.clone());
        }

        if !self.adhan_alerts {
            return None;
        }

        let now_mins = (st.hour as u32) * 60 + (st.minute as u32);
        let rows = self.prayer_rows();
        let city = self.city_label();

        for (idx, row) in rows.iter().enumerate() {
            if !row.is_next {
                continue;
            }
            if let Some(p_mins) = parse_hhmm(&row.time) {
                if p_mins >= now_mins {
                    let diff = p_mins - now_mins;
                    if diff == 0 {
                        let key = (st.year, st.month, st.day, idx, 2);
                        if self.notified_keys.insert(key) {
                            return Some((
                                "Prayer Time".to_string(),
                                format!("It's time for {} ({}) · {}", row.name, row.time, city),
                                true,
                            ));
                        }
                    } else if diff <= 10 {
                        let key = (st.year, st.month, st.day, idx, 1);
                        if self.notified_keys.insert(key) {
                            return Some((
                                "Prayer Time Soon".to_string(),
                                format!("{} in {} min ({}) · {}", row.name, diff, row.time, city),
                                false,
                            ));
                        }
                    }
                }
            }
        }
        None
    }

    pub fn prayer_rows(&self) -> Vec<PrayerRow> {
        let mut st = LocalClockTime::default();
        unsafe {
            GetLocalTime(&mut st);
        }
        let now_mins = (st.hour as u32) * 60 + (st.minute as u32);

        let timings = self
            .prayer_state
            .lock()
            .map(|g| g.timings.clone())
            .unwrap_or_else(|_| {
                [
                    ("Fajr", DEFAULT_PRAYERS[0].1.to_string()),
                    ("Dhuhr", DEFAULT_PRAYERS[1].1.to_string()),
                    ("Asr", DEFAULT_PRAYERS[2].1.to_string()),
                    ("Maghrib", DEFAULT_PRAYERS[3].1.to_string()),
                    ("Isha", DEFAULT_PRAYERS[4].1.to_string()),
                ]
            });

        let mut next_idx: Option<usize> = None;
        for (i, (_, hhmm)) in timings.iter().enumerate() {
            if let Some(m) = parse_hhmm(hhmm) {
                if m >= now_mins {
                    next_idx = Some(i);
                    break;
                }
            }
        }
        let active = next_idx.unwrap_or(0);
        let wraps_tomorrow = next_idx.is_none();

        timings
            .into_iter()
            .enumerate()
            .map(|(i, (name, time))| {
                let is_next = i == active;
                let mins_until = if is_next {
                    parse_hhmm(&time).map(|pm| {
                        if wraps_tomorrow {
                            (24 * 60 - now_mins) + pm
                        } else {
                            pm.saturating_sub(now_mins)
                        }
                    })
                } else {
                    None
                };
                PrayerRow {
                    name,
                    time,
                    is_next,
                    mins_until,
                }
            })
            .collect()
    }

    fn refresh_label(&mut self) {
        let secs = self.remaining.as_secs();
        self.label_cache = format!("{:02}:{:02}", secs / 60, secs % 60);
    }
}

fn spawn_prayer_fetch(state: Arc<Mutex<LivePrayerData>>) {
    std::thread::spawn(move || {
        fetch_prayers_once(&state);
    });
}

fn fetch_prayers_once(state: &Arc<Mutex<LivePrayerData>>) {
    let (lat, lon, country) = match state.lock() {
        Ok(g) => (g.latitude, g.longitude, g.country.clone()),
        Err(_) => return,
    };

    let mut st = LocalClockTime::default();
    unsafe {
        GetLocalTime(&mut st);
    }

    let method_param = match country.trim().to_ascii_lowercase().as_str() {
        "malaysia" => "&method=17",
        "singapore" => "&method=11",
        "indonesia" => "&method=20",
        _ => "",
    };

    let path = format!(
        "/v1/timings/{:02}-{:02}-{:04}?latitude={:.4}&longitude={:.4}{}",
        st.day, st.month, st.year, lat, lon, method_param
    );

    if let Some(body) = crate::lyrics::winhttp_https_get("api.aladhan.com", &path) {
        if let Ok(parsed) = serde_json::from_str::<AladhanResponse>(&body) {
            if let Some(t) = parsed.data.and_then(|d| d.timings) {
                let clean = |opt: Option<String>, fallback: &str| -> String {
                    opt.and_then(|s| s.split_whitespace().next().map(|v| v.to_string()))
                        .filter(|s| parse_hhmm(s).is_some())
                        .unwrap_or_else(|| fallback.to_string())
                };
                let next_timings = [
                    ("Fajr", clean(t.fajr, DEFAULT_PRAYERS[0].1)),
                    ("Dhuhr", clean(t.dhuhr, DEFAULT_PRAYERS[1].1)),
                    ("Asr", clean(t.asr, DEFAULT_PRAYERS[2].1)),
                    ("Maghrib", clean(t.maghrib, DEFAULT_PRAYERS[3].1)),
                    ("Isha", clean(t.isha, DEFAULT_PRAYERS[4].1)),
                ];
                if let Ok(mut g) = state.lock() {
                    g.timings = next_timings;
                    g.status_hint.clear();
                    g.fetched_ymd = (st.year, st.month, st.day);
                }
                return;
            }
        }
    }

    if let Ok(mut g) = state.lock() {
        if g.fetched_ymd == (0, 0, 0) {
            g.status_hint = "Offline (default)".to_string();
        } else {
            g.status_hint = "Sync failed".to_string();
        }
    }
}

fn url_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn parse_hhmm(s: &str) -> Option<u32> {
    let mut parts = s.split(':');
    let h: u32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    Some(h * 60 + m)
}

/// Real Windows 11 Core Audio master volume & mute controller via IAudioEndpointVolume.
pub struct SystemAudio {
    endpoint: Option<IAudioEndpointVolume>,
}

impl SystemAudio {
    pub fn connect() -> Self {
        let endpoint = unsafe {
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .ok()
                .and_then(|en| en.GetDefaultAudioEndpoint(eRender, eConsole).ok())
                .and_then(|dev| dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok())
        };
        Self { endpoint }
    }

    pub fn volume_percent(&self) -> u32 {
        self.endpoint
            .as_ref()
            .and_then(|ep| unsafe { ep.GetMasterVolumeLevelScalar().ok() })
            .map(|v| (v * 100.0).round().clamp(0.0, 100.0) as u32)
            .unwrap_or(65)
    }

    pub fn is_muted(&self) -> bool {
        self.endpoint
            .as_ref()
            .and_then(|ep| unsafe { ep.GetMute().ok() })
            .map(|b| b.as_bool())
            .unwrap_or(false)
    }

    pub fn set_volume(&self, scalar: f32) {
        if let Some(ep) = &self.endpoint {
            unsafe {
                let next = scalar.clamp(0.0, 1.0);
                let _ = ep.SetMasterVolumeLevelScalar(next, std::ptr::null());
                if next > 0.01 {
                    let _ = ep.SetMute(false, std::ptr::null());
                }
            }
        }
    }

    pub fn toggle_mute(&self) {
        if let Some(ep) = &self.endpoint {
            unsafe {
                let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                let _ = ep.SetMute(!muted, std::ptr::null());
            }
        }
    }
}
