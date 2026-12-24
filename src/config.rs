use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

const DEFAULT_TOML: &str = r###"# VeloNotch — Live-Synced Windows 11 Configuration
# Exported directly from your interactive preview session.

[general]
run_at_startup = true

[notch]
resting_width_px = 224
resting_height_px = 36
expanded_width_px = 700
expanded_height_px = 340
expand_on_hover = false
hidden_tabs = []
backdrop_material = "obsidian_mica" # Windows 11 DWMSBT_MAINWINDOW / Acrylic fallback

[physics]
# Critically damped spring parameters driving 60/120Hz DirectComposition frames.
# Render loop sleeps automatically via MsgWaitForMultipleObjects when settled (0.0% idle CPU).
stiffness = 340.0
damping = 29.0
settle_epsilon_px = 0.08

[dock]
base_icon_size_px = 50
magnification_scale = 1.48
auto_hide = true
show_vitals = true
hide_windows_taskbar = true
taskbar_mode = "full_hide" # "full_hide" (zero hover pop-up), "auto_hide", or "normal"
pinned_apps = ["Launcher", "Files", "Terminal", "Rust Studio", "Edge", "Quick Suite", "Scratchpad", "Backdrop", "Customize"]

[pomodoro]
work_minutes = 25
short_break_minutes = 5
long_break_minutes = 15

[daily]
city = "Kuala Lumpur"
country = "Malaysia"
latitude = 3.1390
longitude = 101.6869
adhan_alerts = true

[widgets]
weather = true
system_vitals = true
calendar_agenda = true
resource_footprint = true
scratchpad_notes = true
scratchpad_always_on_top = false
scratchpad_width = 420

[widgets.positions]
weather = [35, 65]
system_vitals = [24, 248]
calendar_agenda = [1040, 68]
resource_footprint = [356, 68]
scratchpad_notes = [1052, 492]
lyrics = [403, 546]

[lyrics]
# Dedicated GPU synced lyrics display (DirectComposition + DirectWrite).
# Right-click the VeloNotch system tray icon to toggle visibility, Stay on Top, click-through lock, or sync ±0.25s.
enabled = true
always_on_top = true
click_through_locked = false
auto_hide_when_paused = true
sync_offset_ms = 0
width_px = 640
panel_opacity = 0.30

[launcher]
# Keep the native Windows key untouched so Start Menu & Win+* shortcuts always work normally.
intercept_win_key = false
fallback_hotkey = "Alt+Space"
index_start_menu = true

[wallpaper]
enabled = true
mode = "live_rain"
pause_on_fullscreen = true
video_path = "" # Point to any local .mp4 / .wmv / .mov loop or pick one from the System Tray menu

[weather]
# Malaysia Official Realtime Weather Open API (MET Malaysia via https://api.data.gov.my)
city = "Cyberjaya"
location_id = ""
provider = "data.gov.my" # Keyless HTTPS via native WinHTTP
"###;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PinnedAppEntry {
    /// Normalized lowercase exe path, "aumid:<AppUserModelID>", or "builtin:<name>".
    pub id: String,
    pub name: String,
    /// Full path to .exe / .lnk, "shell:AppsFolder\<AUMID>", or a built-in app URI.
    pub target: String,
}

#[derive(Debug, Deserialize)]
pub struct VeloConfig {
    #[serde(default)]
    pub general: GeneralConfig,
    pub notch: NotchConfig,
    pub physics: PhysicsConfig,
    pub dock: DockConfig,
    pub pomodoro: PomodoroConfig,
    #[serde(default)]
    pub lyrics: LyricsConfig,
    #[serde(default)]
    pub launcher: LauncherConfig,
    #[serde(default)]
    pub wallpaper: WallpaperConfig,
    #[serde(default)]
    pub widgets: WidgetsConfig,
    #[serde(default)]
    pub weather: WeatherConfig,
    #[serde(default)]
    pub daily: DailyConfig,
}

#[derive(Debug, Deserialize, Clone)]
pub struct GeneralConfig {
    #[serde(default = "default_true")]
    pub run_at_startup: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            run_at_startup: true,
        }
    }
}

#[derive(Debug, Deserialize, Clone)]
pub struct DailyConfig {
    #[serde(default = "default_daily_city")]
    pub city: String,
    #[serde(default = "default_daily_country")]
    pub country: String,
    #[serde(default = "default_daily_lat")]
    pub latitude: f64,
    #[serde(default = "default_daily_lon")]
    pub longitude: f64,
    #[serde(default = "default_true")]
    pub adhan_alerts: bool,
}

fn default_daily_city() -> String {
    "Kuala Lumpur".to_string()
}
fn default_daily_country() -> String {
    "Malaysia".to_string()
}
fn default_daily_lat() -> f64 {
    3.1390
}
fn default_daily_lon() -> f64 {
    101.6869
}

impl Default for DailyConfig {
    fn default() -> Self {
        Self {
            city: default_daily_city(),
            country: default_daily_country(),
            latitude: default_daily_lat(),
            longitude: default_daily_lon(),
            adhan_alerts: true,
        }
    }
}

#[derive(Debug, Deserialize, Clone)]
pub struct WidgetsConfig {
    #[serde(default = "default_true")]
    pub weather: bool,
    #[serde(default = "default_true")]
    pub system_vitals: bool,
    #[serde(default = "default_true")]
    pub calendar_agenda: bool,
    #[serde(default = "default_true")]
    pub resource_footprint: bool,
    #[serde(default = "default_true")]
    pub scratchpad_notes: bool,
    #[serde(default)]
    pub always_on_top: bool,
    #[serde(default)]
    pub scratchpad_always_on_top: bool,
    #[serde(default = "default_scratchpad_width")]
    pub scratchpad_width: i32,
    #[serde(default)]
    pub positions: WidgetPositionsConfig,
}

fn default_scratchpad_width() -> i32 {
    420
}

impl Default for WidgetsConfig {
    fn default() -> Self {
        Self {
            weather: true,
            system_vitals: true,
            calendar_agenda: true,
            resource_footprint: true,
            scratchpad_notes: true,
            always_on_top: false,
            scratchpad_always_on_top: false,
            scratchpad_width: 420,
            positions: WidgetPositionsConfig::default(),
        }
    }
}

#[derive(Debug, Deserialize, Clone)]
pub struct WidgetPositionsConfig {
    #[serde(default = "default_pos_weather")]
    pub weather: [i32; 2],
    #[serde(default = "default_pos_vitals")]
    pub system_vitals: [i32; 2],
    #[serde(default = "default_pos_calendar")]
    pub calendar_agenda: [i32; 2],
    #[serde(default = "default_pos_footprint")]
    pub resource_footprint: [i32; 2],
    #[serde(default = "default_pos_notes")]
    pub scratchpad_notes: [i32; 2],
    #[serde(default = "default_pos_lyrics")]
    pub lyrics: [i32; 2],
}

fn default_pos_weather() -> [i32; 2] {
    [35, 65]
}
fn default_pos_vitals() -> [i32; 2] {
    [24, 248]
}
fn default_pos_calendar() -> [i32; 2] {
    [1040, 68]
}
fn default_pos_footprint() -> [i32; 2] {
    [356, 68]
}
fn default_pos_notes() -> [i32; 2] {
    [1052, 492]
}
fn default_pos_lyrics() -> [i32; 2] {
    [0, 0]
}

impl Default for WidgetPositionsConfig {
    fn default() -> Self {
        Self {
            weather: default_pos_weather(),
            system_vitals: default_pos_vitals(),
            calendar_agenda: default_pos_calendar(),
            resource_footprint: default_pos_footprint(),
            scratchpad_notes: default_pos_notes(),
            lyrics: default_pos_lyrics(),
        }
    }
}

#[derive(Debug, Deserialize, Clone)]
pub struct WeatherConfig {
    #[serde(default = "default_weather_city")]
    pub city: String,
    #[serde(default)]
    pub location_id: String,
}

fn default_weather_city() -> String {
    "Cyberjaya".to_string()
}

impl Default for WeatherConfig {
    fn default() -> Self {
        Self {
            city: default_weather_city(),
            location_id: String::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct LyricsConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub always_on_top: bool,
    #[serde(default)]
    pub click_through_locked: bool,
    #[serde(default = "default_true")]
    pub auto_hide_when_paused: bool,
    #[serde(default)]
    pub sync_offset_ms: i32,
    #[serde(default = "default_lyrics_width")]
    pub width_px: i32,
    #[serde(default = "default_lyrics_panel_opacity")]
    pub panel_opacity: f32,
}

fn default_lyrics_width() -> i32 {
    640
}

fn default_lyrics_panel_opacity() -> f32 {
    0.30
}

impl Default for LyricsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            always_on_top: true,
            click_through_locked: false,
            auto_hide_when_paused: true,
            sync_offset_ms: 0,
            width_px: 640,
            panel_opacity: 0.30,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct WallpaperConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_wallpaper_mode")]
    pub mode: String,
    #[serde(default = "default_true")]
    pub pause_on_fullscreen: bool,
    #[serde(default)]
    pub video_path: String,
}

fn default_wallpaper_mode() -> String {
    "live_rain".to_string()
}

impl Default for WallpaperConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            mode: default_wallpaper_mode(),
            pause_on_fullscreen: true,
            video_path: String::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct LauncherConfig {
    pub intercept_win_key: bool,
    pub index_start_menu: bool,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            intercept_win_key: true,
            index_start_menu: true,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct NotchConfig {
    pub resting_width_px: i32,
    pub resting_height_px: i32,
    pub expanded_width_px: i32,
    pub expanded_height_px: i32,
    pub expand_on_hover: bool,
    #[serde(default)]
    pub hidden_tabs: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct PhysicsConfig {
    pub stiffness: f32,
    pub damping: f32,
    pub settle_epsilon_px: f32,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub struct DockConfig {
    pub base_icon_size_px: i32,
    pub magnification_scale: f32,
    pub auto_hide: bool,
    #[serde(default = "default_true")]
    pub show_vitals: bool,
    #[serde(default = "default_true")]
    pub hide_windows_taskbar: bool,
    #[serde(default)]
    pub taskbar_mode: Option<String>,
    pub pinned_apps: Vec<String>,
}

impl DockConfig {
    pub fn resolved_taskbar_mode(&self) -> &'static str {
        if let Some(ref m) = self.taskbar_mode {
            match m.trim().to_ascii_lowercase().as_str() {
                "full_hide" | "full" | "hidden" => return "full_hide",
                "auto_hide" | "autohide" | "auto" => return "auto_hide",
                "normal" | "visible" | "shown" => return "normal",
                _ => {}
            }
        }
        if self.hide_windows_taskbar {
            "full_hide"
        } else {
            "normal"
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct PomodoroConfig {
    pub work_minutes: u32,
    pub short_break_minutes: u32,
    pub long_break_minutes: u32,
}

#[derive(Debug, Deserialize, Default)]
struct UserLayoutState {
    #[serde(default)]
    positions: UserPositions,
    #[serde(default)]
    preferences: UserPreferences,
}

#[derive(Debug, Deserialize, Default)]
struct UserPreferences {
    lyrics_always_on_top: Option<bool>,
    lyrics_panel_opacity: Option<f32>,
    lyrics_width_px: Option<i32>,
    scratchpad_always_on_top: Option<bool>,
    scratchpad_width: Option<i32>,
    dock_show_vitals: Option<bool>,
    hidden_notch_tabs: Option<Vec<String>>,
    run_at_startup: Option<bool>,
    weather_city: Option<String>,
    weather_location_id: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct UserPositions {
    weather: Option<[i32; 2]>,
    system_vitals: Option<[i32; 2]>,
    calendar_agenda: Option<[i32; 2]>,
    resource_footprint: Option<[i32; 2]>,
    scratchpad_notes: Option<[i32; 2]>,
    lyrics: Option<[i32; 2]>,
}

impl VeloConfig {
    /// Resolves `velonotch.toml` in the same folder as `velonotch.exe`.
    pub fn config_path() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("velonotch.toml")))
            .unwrap_or_else(|| PathBuf::from("velonotch.toml"))
    }

    /// Resolves `%APPDATA%\VeloNotch\user_state.toml` so user-dragged widget positions
    /// survive replacing both `velonotch.exe` and `velonotch.toml`.
    pub fn user_state_path() -> Option<PathBuf> {
        std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("LOCALAPPDATA"))
            .map(|dir| PathBuf::from(dir).join("VeloNotch").join("user_state.toml"))
    }

    /// Resolves `%APPDATA%\VeloNotch\pinned_apps.json` for persistent dock pins.
    pub fn pinned_apps_path() -> Option<PathBuf> {
        std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("LOCALAPPDATA"))
            .map(|dir| {
                PathBuf::from(dir)
                    .join("VeloNotch")
                    .join("pinned_apps.json")
            })
    }

    pub fn load_pinned_apps() -> Vec<PinnedAppEntry> {
        let Some(path) = Self::pinned_apps_path() else {
            return vec![crate::rustyfiles::pinned_app_entry()];
        };
        let mut items = match fs::read_to_string(&path) {
            Ok(raw) => match serde_json::from_str::<Vec<PinnedAppEntry>>(&raw) {
                Ok(items) => items,
                Err(_) => return Vec::new(),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(_) => return Vec::new(),
        };

        let migration_marker = path.with_file_name("rustyfiles_pin_v1");
        let migration_complete = migration_marker.exists();
        let added_pin = seed_rustyfiles_pin(&mut items, migration_complete);
        if !migration_complete && (!added_pin || Self::save_pinned_apps(&items)) {
            if let Some(parent) = migration_marker.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(migration_marker, b"1");
        }
        items
    }

    pub fn save_pinned_apps(items: &[PinnedAppEntry]) -> bool {
        let Some(path) = Self::pinned_apps_path() else {
            return false;
        };
        if let Some(parent) = path.parent() {
            if fs::create_dir_all(parent).is_err() {
                return false;
            }
        }
        let Ok(json) = serde_json::to_string_pretty(items) else {
            return false;
        };
        fs::write(path, json).is_ok()
    }

    /// Creates a default `velonotch.toml` right next to `velonotch.exe` if missing.
    pub fn ensure_config_file() -> PathBuf {
        let path = Self::config_path();
        if !path.exists() {
            let _ = fs::write(&path, DEFAULT_TOML);
        }
        path
    }

    pub fn load_or_default(_fallback_name: &str) -> Self {
        let path = Self::ensure_config_file();
        let mut cfg: Self = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| toml::from_str(&raw).ok())
            .unwrap_or_else(Self::default);

        if let Some(state_path) = Self::user_state_path() {
            if state_path.exists() {
                if let Some(saved) = fs::read_to_string(&state_path)
                    .ok()
                    .and_then(|raw| toml::from_str::<UserLayoutState>(&raw).ok())
                {
                    let p = &mut cfg.widgets.positions;
                    if let Some(v) = saved.positions.weather {
                        p.weather = v;
                    }
                    if let Some(v) = saved.positions.system_vitals {
                        p.system_vitals = v;
                    }
                    if let Some(v) = saved.positions.calendar_agenda {
                        p.calendar_agenda = v;
                    }
                    if let Some(v) = saved.positions.resource_footprint {
                        p.resource_footprint = v;
                    }
                    if let Some(v) = saved.positions.scratchpad_notes {
                        p.scratchpad_notes = v;
                    }
                    if let Some(v) = saved.positions.lyrics {
                        p.lyrics = v;
                    }
                    if let Some(v) = saved.preferences.lyrics_always_on_top {
                        cfg.lyrics.always_on_top = v;
                    }
                    if let Some(v) = saved.preferences.lyrics_panel_opacity {
                        cfg.lyrics.panel_opacity = v.clamp(0.05, 0.90);
                    }
                    if let Some(v) = saved.preferences.lyrics_width_px {
                        cfg.lyrics.width_px = v.clamp(460, 1280);
                    }
                    if let Some(v) = saved.preferences.scratchpad_always_on_top {
                        cfg.widgets.scratchpad_always_on_top = v;
                    }
                    if let Some(v) = saved.preferences.scratchpad_width {
                        cfg.widgets.scratchpad_width = v.clamp(280, 780);
                    }
                    if let Some(v) = saved.preferences.dock_show_vitals {
                        cfg.dock.show_vitals = v;
                    }
                    if let Some(v) = saved.preferences.hidden_notch_tabs {
                        cfg.notch.hidden_tabs = v;
                    }
                    if let Some(v) = saved.preferences.run_at_startup {
                        cfg.general.run_at_startup = v;
                    }
                    if let Some(v) = saved.preferences.weather_city {
                        if !v.trim().is_empty() {
                            cfg.weather.city = v;
                        }
                    }
                    if let Some(v) = saved.preferences.weather_location_id {
                        cfg.weather.location_id = v;
                    }
                }
            } else {
                let p = &cfg.widgets.positions;
                let seed = format!(
                    "[positions]\r\nweather = [{}, {}]\r\nsystem_vitals = [{}, {}]\r\ncalendar_agenda = [{}, {}]\r\nresource_footprint = [{}, {}]\r\nscratchpad_notes = [{}, {}]\r\nlyrics = [{}, {}]\r\n\r\n[preferences]\r\nlyrics_always_on_top = {}\r\nlyrics_panel_opacity = {:.2}\r\nscratchpad_always_on_top = {}\r\nscratchpad_width = {}\r\ndock_show_vitals = {}\r\nrun_at_startup = {}\r\n",
                    p.weather[0],
                    p.weather[1],
                    p.system_vitals[0],
                    p.system_vitals[1],
                    p.calendar_agenda[0],
                    p.calendar_agenda[1],
                    p.resource_footprint[0],
                    p.resource_footprint[1],
                    p.scratchpad_notes[0],
                    p.scratchpad_notes[1],
                    p.lyrics[0],
                    p.lyrics[1],
                    cfg.lyrics.always_on_top,
                    cfg.lyrics.panel_opacity.clamp(0.05, 0.90),
                    cfg.widgets.scratchpad_always_on_top,
                    cfg.widgets.scratchpad_width.clamp(280, 780),
                    cfg.dock.show_vitals,
                    cfg.general.run_at_startup,
                );
                if let Some(parent) = state_path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = fs::write(&state_path, seed);
            }
        }

        cfg
    }

    /// Persists a dragged widget's (x, y) coordinates directly under [widgets.positions]
    /// inside velonotch.toml AND under [positions] in %APPDATA%\VeloNotch\user_state.toml.
    pub fn save_widget_position(key: &str, x: i32, y: i32) {
        let val = format!("[{}, {}]", x, y);
        let path = Self::ensure_config_file();
        Self::save_section_kv_to_path(&path, "widgets.positions", &[(key, val.clone())]);
        Self::save_user_state_kv("positions", &[(key, val)]);
    }

    /// Persists a user-searched MET Malaysia weather location under [weather]
    /// inside velonotch.toml AND under [preferences] in %APPDATA%\VeloNotch\user_state.toml.
    pub fn save_weather_location(city: &str, location_id: &str) {
        let safe_city = city.replace('"', "'");
        let safe_id = location_id.replace('"', "'");
        Self::save_section_kv(
            "weather",
            &[
                ("city", format!("\"{}\"", safe_city)),
                ("location_id", format!("\"{}\"", safe_id)),
                ("provider", "\"data.gov.my\"".to_string()),
            ],
        );
        Self::save_user_state_kv(
            "preferences",
            &[
                ("weather_city", format!("\"{}\"", safe_city)),
                ("weather_location_id", format!("\"{}\"", safe_id)),
            ],
        );
    }

    /// Persists the chosen Windows taskbar mode ("full_hide", "auto_hide", or "normal") under [dock].
    pub fn save_taskbar_mode(mode: &str) {
        let path = Self::ensure_config_file();
        let Ok(raw) = fs::read_to_string(&path) else {
            return;
        };
        let hide_flag = mode != "normal";
        let mut lines: Vec<String> = raw.lines().map(|l| l.to_string()).collect();
        let mut in_dock = false;
        let mut found_section = false;
        let mut set_mode = false;
        let mut set_hide = false;
        let mut insert_idx = lines.len();

        for i in 0..lines.len() {
            let trimmed = lines[i].trim();
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                if in_dock {
                    insert_idx = i;
                    in_dock = false;
                }
                if trimmed == "[dock]" {
                    in_dock = true;
                    found_section = true;
                    insert_idx = i + 1;
                }
                continue;
            }
            if in_dock {
                let non_empty = !trimmed.is_empty();
                let mut replacement: Option<String> = None;
                if let Some(eq) = trimmed.find('=') {
                    let k = trimmed[..eq].trim();
                    if k == "taskbar_mode" {
                        replacement = Some(format!("taskbar_mode = \"{}\"", mode));
                        set_mode = true;
                    } else if k == "hide_windows_taskbar" {
                        replacement = Some(format!("hide_windows_taskbar = {}", hide_flag));
                        set_hide = true;
                    }
                }
                if let Some(rep) = replacement {
                    lines[i] = rep;
                }
                if non_empty {
                    insert_idx = i + 1;
                }
            }
        }

        if found_section {
            let mut idx = insert_idx.min(lines.len());
            if !set_mode {
                lines.insert(idx, format!("taskbar_mode = \"{}\"", mode));
                idx += 1;
            }
            if !set_hide {
                lines.insert(idx, format!("hide_windows_taskbar = {}", hide_flag));
            }
        } else {
            lines.push(String::new());
            lines.push("[dock]".to_string());
            lines.push(format!("taskbar_mode = \"{}\"", mode));
            lines.push(format!("hide_windows_taskbar = {}", hide_flag));
        }

        let mut out = lines.join("\r\n");
        out.push_str("\r\n");
        let _ = fs::write(&path, out);
    }

    /// Persists [general] run_at_startup in velonotch.toml and [preferences] run_at_startup in user_state.toml.
    pub fn save_run_at_startup(enabled: bool) {
        let val = if enabled { "true" } else { "false" }.to_string();
        Self::save_section_kv("general", &[("run_at_startup", val.clone())]);
        Self::save_user_state_kv("preferences", &[("run_at_startup", val)]);
    }

    /// Persists [dock] show_vitals in velonotch.toml and [preferences] dock_show_vitals in user_state.toml.
    pub fn save_dock_show_vitals(enabled: bool) {
        let val = if enabled { "true" } else { "false" }.to_string();
        Self::save_section_kv("dock", &[("show_vitals", val.clone())]);
        Self::save_user_state_kv("preferences", &[("dock_show_vitals", val)]);
    }

    /// Persists [notch] hidden_tabs in velonotch.toml and [preferences] hidden_notch_tabs in user_state.toml.
    pub fn save_hidden_notch_tabs(hidden: &[String]) {
        let items: Vec<String> = hidden
            .iter()
            .map(|s| format!("\"{}\"", s.replace('"', "")))
            .collect();
        let val = format!("[{}]", items.join(", "));
        Self::save_section_kv("notch", &[("hidden_tabs", val.clone())]);
        Self::save_user_state_kv("preferences", &[("hidden_notch_tabs", val)]);
    }

    /// Persists [dock] auto_hide = true/false inside velonotch.toml.
    pub fn save_dock_auto_hide(auto_hide: bool) {
        Self::save_section_kv(
            "dock",
            &[(
                "auto_hide",
                if auto_hide { "true" } else { "false" }.to_string(),
            )],
        );
    }

    /// Persists [lyrics] always_on_top in velonotch.toml and [preferences] lyrics_always_on_top in user_state.toml.
    pub fn save_lyrics_on_top(always_on_top: bool) {
        let val = if always_on_top { "true" } else { "false" }.to_string();
        Self::save_section_kv("lyrics", &[("always_on_top", val.clone())]);
        Self::save_user_state_kv("preferences", &[("lyrics_always_on_top", val)]);
    }

    /// Persists [lyrics] panel_opacity in velonotch.toml and [preferences] lyrics_panel_opacity in user_state.toml.
    pub fn save_lyrics_opacity(opacity: f32) {
        let val = format!("{:.2}", opacity.clamp(0.05, 0.90));
        Self::save_section_kv("lyrics", &[("panel_opacity", val.clone())]);
        Self::save_user_state_kv("preferences", &[("lyrics_panel_opacity", val)]);
    }

    /// Persists [lyrics] width_px in velonotch.toml and [preferences] lyrics_width_px in user_state.toml.
    pub fn save_lyrics_width(width: i32) {
        let val = width.clamp(460, 1280).to_string();
        Self::save_section_kv("lyrics", &[("width_px", val.clone())]);
        Self::save_user_state_kv("preferences", &[("lyrics_width_px", val)]);
    }

    /// Persists [widgets] scratchpad_always_on_top in velonotch.toml and [preferences] scratchpad_always_on_top in user_state.toml.
    pub fn save_scratchpad_on_top(always_on_top: bool) {
        let val = if always_on_top { "true" } else { "false" }.to_string();
        Self::save_section_kv("widgets", &[("scratchpad_always_on_top", val.clone())]);
        Self::save_user_state_kv("preferences", &[("scratchpad_always_on_top", val)]);
    }

    /// Persists [widgets] scratchpad_width in velonotch.toml and [preferences] scratchpad_width in user_state.toml.
    pub fn save_scratchpad_width(width: i32) {
        let val = width.clamp(280, 780).to_string();
        Self::save_section_kv("widgets", &[("scratchpad_width", val.clone())]);
        Self::save_user_state_kv("preferences", &[("scratchpad_width", val)]);
    }

    /// Persists [daily] prayer location city, country, and coordinates inside velonotch.toml.
    pub fn save_daily_location(city: &str, country: &str, lat: f64, lon: f64) {
        let safe_city = city.replace('"', "'");
        let safe_country = country.replace('"', "'");
        Self::save_section_kv(
            "daily",
            &[
                ("city", format!("\"{}\"", safe_city)),
                ("country", format!("\"{}\"", safe_country)),
                ("latitude", format!("{:.4}", lat)),
                ("longitude", format!("{:.4}", lon)),
            ],
        );
    }

    /// Persists the selected live wallpaper mode (e.g. "weather_sync", "live_aurora") under [wallpaper].
    pub fn save_wallpaper_mode(mode: &str) {
        Self::save_section_kv("wallpaper", &[("mode", format!("\"{}\"", mode))]);
    }

    /// Persists [daily] adhan_alerts = true/false inside velonotch.toml.
    pub fn save_daily_alerts(enabled: bool) {
        Self::save_section_kv(
            "daily",
            &[(
                "adhan_alerts",
                if enabled { "true" } else { "false" }.to_string(),
            )],
        );
    }

    fn save_section_kv(section: &str, entries: &[(&str, String)]) {
        let path = Self::ensure_config_file();
        Self::save_section_kv_to_path(&path, section, entries);
    }

    fn save_user_state_kv(section: &str, entries: &[(&str, String)]) {
        if let Some(state_path) = Self::user_state_path() {
            if let Some(parent) = state_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if !state_path.exists() {
                let _ = fs::write(&state_path, format!("[{}]\r\n", section));
            }
            Self::save_section_kv_to_path(&state_path, section, entries);
        }
    }

    fn save_section_kv_to_path(path: &PathBuf, section: &str, entries: &[(&str, String)]) {
        let Ok(raw) = fs::read_to_string(path) else {
            return;
        };
        let header = format!("[{}]", section);
        let mut lines: Vec<String> = raw.lines().map(|l| l.to_string()).collect();
        let mut in_section = false;
        let mut found_section = false;
        let mut seen = vec![false; entries.len()];
        let mut insert_idx = lines.len();

        for i in 0..lines.len() {
            let trimmed = lines[i].trim();
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                if in_section {
                    insert_idx = i;
                    in_section = false;
                }
                if trimmed == header {
                    in_section = true;
                    found_section = true;
                    insert_idx = i + 1;
                }
                continue;
            }
            if in_section {
                let non_empty = !trimmed.is_empty();
                let mut replacement: Option<String> = None;
                if let Some(eq) = trimmed.find('=') {
                    let k = trimmed[..eq].trim();
                    for (idx, (ek, val)) in entries.iter().enumerate() {
                        if k == *ek {
                            replacement = Some(format!("{} = {}", ek, val));
                            seen[idx] = true;
                        }
                    }
                }
                if let Some(rep) = replacement {
                    lines[i] = rep;
                }
                if non_empty {
                    insert_idx = i + 1;
                }
            }
        }

        if found_section {
            let mut idx = insert_idx.min(lines.len());
            for (seen_flag, (ek, val)) in seen.iter().zip(entries.iter()) {
                if !*seen_flag {
                    lines.insert(idx, format!("{} = {}", ek, val));
                    idx += 1;
                }
            }
        } else {
            lines.push(String::new());
            lines.push(header);
            for (ek, val) in entries {
                lines.push(format!("{} = {}", ek, val));
            }
        }

        let mut out = lines.join("\r\n");
        out.push_str("\r\n");
        let _ = fs::write(path, out);
    }
}

fn seed_rustyfiles_pin(items: &mut Vec<PinnedAppEntry>, migration_complete: bool) -> bool {
    if migration_complete
        || items
            .iter()
            .any(|item| item.id == crate::rustyfiles::PIN_ID)
    {
        return false;
    }
    items.push(crate::rustyfiles::pinned_app_entry());
    true
}

impl Default for VeloConfig {
    fn default() -> Self {
        Self {
            general: GeneralConfig::default(),
            notch: NotchConfig {
                resting_width_px: 224,
                resting_height_px: 36,
                expanded_width_px: 700,
                expanded_height_px: 340,
                expand_on_hover: false,
                hidden_tabs: Vec::new(),
            },
            physics: PhysicsConfig {
                stiffness: 340.0,
                damping: 29.0,
                settle_epsilon_px: 0.08,
            },
            dock: DockConfig {
                base_icon_size_px: 50,
                magnification_scale: 1.48,
                auto_hide: true,
                show_vitals: true,
                hide_windows_taskbar: true,
                taskbar_mode: Some("full_hide".to_string()),
                pinned_apps: vec![
                    "Launcher".to_string(),
                    "Files".to_string(),
                    "Terminal".to_string(),
                    "Rust Studio".to_string(),
                    "Edge".to_string(),
                    "Quick Suite".to_string(),
                    "Scratchpad".to_string(),
                    "Backdrop".to_string(),
                    "Customize".to_string(),
                ],
            },
            pomodoro: PomodoroConfig {
                work_minutes: 25,
                short_break_minutes: 5,
                long_break_minutes: 15,
            },
            lyrics: LyricsConfig::default(),
            launcher: LauncherConfig::default(),
            wallpaper: WallpaperConfig::default(),
            widgets: WidgetsConfig::default(),
            weather: WeatherConfig::default(),
            daily: DailyConfig::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_adds_rustyfiles_without_replacing_existing_pins() {
        let existing = PinnedAppEntry {
            id: "c:\\tools\\editor.exe".to_string(),
            name: "Editor".to_string(),
            target: "C:\\tools\\editor.exe".to_string(),
        };
        let mut items = vec![existing.clone()];

        assert!(seed_rustyfiles_pin(&mut items, false));
        assert_eq!(items, vec![existing, crate::rustyfiles::pinned_app_entry()]);
        assert!(!seed_rustyfiles_pin(&mut items, true));
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn completed_migration_does_not_restore_an_unpinned_rustyfiles_entry() {
        let mut items = Vec::new();

        assert!(!seed_rustyfiles_pin(&mut items, true));
        assert!(items.is_empty());
    }
}
