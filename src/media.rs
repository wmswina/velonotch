use crate::lyrics::{LyricLine, active_and_next_at, fetch_synced_lyrics_winhttp};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;

/// Live snapshot of the active Windows 11 media session (Spotify, Edge, Chrome, Apple Music, etc.)
/// plus drift-compensated playback timing and synchronized LRCLIB lyrics.
#[derive(Debug, Clone)]
pub struct MediaSnapshot {
    pub source_app: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub thumbnail_bytes: Option<Arc<Vec<u8>>>,
    pub thumbnail_gen: u64,
    pub lyrics: Vec<LyricLine>,
    pub active_lyric: String,
    pub next_lyric: String,
    pub line_progress: f32,
    pub has_lyrics: bool,
    pub updated_at: Instant,
}

impl Default for MediaSnapshot {
    fn default() -> Self {
        Self {
            source_app: "SMTC".to_string(),
            title: "No Active Media".to_string(),
            artist: "Play Spotify or any Windows media app".to_string(),
            album: String::new(),
            playing: false,
            position_secs: 0.0,
            duration_secs: 0.0,
            thumbnail_bytes: None,
            thumbnail_gen: 0,
            lyrics: Vec::new(),
            active_lyric: String::new(),
            next_lyric: String::new(),
            line_progress: 0.0,
            has_lyrics: false,
            updated_at: Instant::now(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum MediaCommand {
    TogglePlayPause,
    NextTrack,
    PreviousTrack,
    SeekSeconds(f64),
}

/// Full native Windows 11 SMTC session reader running on a low-priority worker thread
/// so the DirectComposition UI thread never stalls on WinRT IPC or HTTPS lyrics fetches.
pub struct SmtcController {
    state: Arc<Mutex<MediaSnapshot>>,
    cmd_tx: Sender<MediaCommand>,
    sync_offset_ms: Arc<AtomicI32>,
}

impl SmtcController {
    pub fn connect(initial_sync_offset_ms: i32) -> Self {
        let state = Arc::new(Mutex::new(MediaSnapshot::default()));
        let sync_offset_ms = Arc::new(AtomicI32::new(initial_sync_offset_ms.clamp(-5000, 5000)));
        let (cmd_tx, cmd_rx) = mpsc::channel::<MediaCommand>();

        let worker_state = Arc::clone(&state);
        thread::Builder::new()
            .name("velonotch-smtc".to_string())
            .spawn(move || run_smtc_worker(worker_state, cmd_rx))
            .ok();

        Self {
            state,
            cmd_tx,
            sync_offset_ms,
        }
    }

    pub fn send(&self, cmd: MediaCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn adjust_sync_offset_ms(&self, delta_ms: i32) -> i32 {
        let cur = self.sync_offset_ms.load(Ordering::SeqCst);
        let next = (cur + delta_ms).clamp(-5000, 5000);
        self.sync_offset_ms.store(next, Ordering::SeqCst);
        next
    }

    pub fn sync_offset_ms(&self) -> i32 {
        self.sync_offset_ms.load(Ordering::SeqCst)
    }

    #[allow(dead_code)]
    pub fn is_playing(&self) -> bool {
        self.state.lock().map(|s| s.playing).unwrap_or(false)
    }

    /// Returns a millisecond-accurate interpolated snapshot using monotonic clock interpolation
    /// + user sync offset so the Top Notch and Always-On-Top Lyrics Bar stay frame-locked to the song.
    pub fn snapshot(&self) -> MediaSnapshot {
        let mut snap = self.state.lock().map(|s| s.clone()).unwrap_or_default();

        let offset_secs = self.sync_offset_ms.load(Ordering::SeqCst) as f64 / 1000.0;
        let live_pos = if snap.playing {
            let elapsed = snap.updated_at.elapsed().as_secs_f64();
            let raw = snap.position_secs + elapsed;
            if snap.duration_secs > 0.5 {
                raw.min(snap.duration_secs)
            } else {
                raw
            }
        } else {
            snap.position_secs
        };

        snap.position_secs = live_pos.max(0.0);
        let lyric_clock = (snap.position_secs + offset_secs).max(0.0);
        let (cur, next, prog) = active_and_next_at(&snap.lyrics, lyric_clock);
        snap.active_lyric = cur.unwrap_or("").to_string();
        snap.next_lyric = next.unwrap_or("").to_string();
        snap.line_progress = prog;
        snap.has_lyrics = !snap.lyrics.is_empty();
        snap
    }
}

/// Returns current UTC time in Windows 100-nanosecond FILETIME ticks (Jan 1, 1601 epoch),
/// matching WinRT `GlobalSystemMediaTransportControlsSessionTimelineProperties::LastUpdatedTime()`.
fn now_filetime_100ns() -> i64 {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    (((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)) as i64
}

fn run_smtc_worker(state: Arc<Mutex<MediaSnapshot>>, cmd_rx: Receiver<MediaCommand>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let Ok(manager_op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() else {
        return;
    };
    let Ok(manager) = manager_op.join() else {
        return;
    };

    let mut last_track_key = String::new();
    let mut cached_lyrics: Vec<LyricLine> = Vec::new();
    let mut cached_thumb: Option<Arc<Vec<u8>>> = None;
    let mut thumbnail_gen: u64 = 0;
    let mut thumb_retries: u8 = 0;

    // Fallback drift tracker for players that leave LastUpdatedTime == 0
    let mut last_raw_pos: f64 = -1.0;
    let mut last_raw_pos_at = Instant::now();

    loop {
        // 1. Pick active Spotify session first if running, otherwise Windows current session
        let session = pick_preferred_session(&manager);

        // 2. Drain any queued user transport commands (Play/Pause/Next/Prev/Seek)
        while let Ok(cmd) = cmd_rx.try_recv() {
            if let Some(ref s) = session {
                dispatch_command(s, cmd);
            }
        }

        // 3. Read live SMTC metadata, playback status, drift-compensated timeline, album art & lyrics
        if let Some(s) = session {
            let source_app = s
                .SourceAppUserModelId()
                .map(|id| clean_app_id(&id.to_string_lossy()))
                .unwrap_or_else(|_| "Media".to_string());

            let playing = s
                .GetPlaybackInfo()
                .and_then(|info| info.PlaybackStatus())
                .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                .unwrap_or(false);

            let (raw_pos, duration_secs, last_upd_100ns) = s
                .GetTimelineProperties()
                .map(|tl| {
                    let pos = tl
                        .Position()
                        .map(|t| t.Duration as f64 / 10_000_000.0)
                        .unwrap_or(0.0);
                    let end = tl
                        .EndTime()
                        .map(|t| t.Duration as f64 / 10_000_000.0)
                        .unwrap_or(0.0);
                    let upd = tl.LastUpdatedTime().map(|dt| dt.UniversalTime).unwrap_or(0);
                    (pos.max(0.0), end.max(0.0), upd)
                })
                .unwrap_or((0.0, 0.0, 0));

            if let Ok(props_op) = s.TryGetMediaPropertiesAsync() {
                if let Ok(props) = props_op.join() {
                    let title = props
                        .Title()
                        .map(|v| v.to_string_lossy())
                        .unwrap_or_default();
                    let artist = props
                        .Artist()
                        .map(|v| v.to_string_lossy())
                        .unwrap_or_default();
                    let album = props
                        .AlbumTitle()
                        .map(|v| v.to_string_lossy())
                        .unwrap_or_default();
                    let track_key = format!("{}::{}::{}", artist, title, album);

                    let track_changed = track_key != last_track_key && !title.is_empty();
                    if track_changed {
                        last_track_key = track_key;
                        last_raw_pos = -1.0;
                        last_raw_pos_at = Instant::now();
                        cached_thumb = read_thumbnail_bytes(&props).map(Arc::new);
                        thumb_retries = if cached_thumb.is_none() { 6 } else { 0 };
                        thumbnail_gen = thumbnail_gen.wrapping_add(1);
                        cached_lyrics = fetch_synced_lyrics_winhttp(
                            &artist,
                            &title,
                            &album,
                            duration_secs.round() as u32,
                        )
                        .unwrap_or_default();
                    } else if thumb_retries > 0 && cached_thumb.is_none() && !title.is_empty() {
                        thumb_retries -= 1;
                        if let Some(bytes) = read_thumbnail_bytes(&props) {
                            cached_thumb = Some(Arc::new(bytes));
                            thumbnail_gen = thumbnail_gen.wrapping_add(1);
                        }
                    }

                    // Exact Spotify/Windows SMTC timeline compensation:
                    // Spotify only updates Position() on play/pause/seek and sets LastUpdatedTime()
                    // to the UTC timestamp of that event. Adding (now_utc - LastUpdatedTime) yields
                    // exact real-time playback position without drifting behind the audio!
                    let synced_pos = if playing {
                        let now_100ns = now_filetime_100ns();
                        if last_upd_100ns > 0 && now_100ns >= last_upd_100ns {
                            let drift = (now_100ns - last_upd_100ns) as f64 / 10_000_000.0;
                            if drift < 21_600.0 {
                                raw_pos + drift
                            } else {
                                raw_pos
                            }
                        } else {
                            // Fallback for players that do not set LastUpdatedTime
                            if (raw_pos - last_raw_pos).abs() > 0.001 {
                                last_raw_pos = raw_pos;
                                last_raw_pos_at = Instant::now();
                                raw_pos
                            } else {
                                raw_pos + last_raw_pos_at.elapsed().as_secs_f64()
                            }
                        }
                    } else {
                        last_raw_pos = raw_pos;
                        last_raw_pos_at = Instant::now();
                        raw_pos
                    };

                    let position_secs = if duration_secs > 0.5 {
                        synced_pos.clamp(0.0, duration_secs)
                    } else {
                        synced_pos.max(0.0)
                    };

                    let (cur, next, prog) = active_and_next_at(&cached_lyrics, position_secs);

                    if let Ok(mut guard) = state.lock() {
                        *guard = MediaSnapshot {
                            source_app,
                            title,
                            artist,
                            album,
                            playing,
                            position_secs,
                            duration_secs,
                            thumbnail_bytes: cached_thumb.clone(),
                            thumbnail_gen,
                            lyrics: cached_lyrics.clone(),
                            active_lyric: cur.unwrap_or("").to_string(),
                            next_lyric: next.unwrap_or("").to_string(),
                            line_progress: prog,
                            has_lyrics: !cached_lyrics.is_empty(),
                            updated_at: Instant::now(),
                        };
                    }
                }
            }
        } else if let Ok(mut guard) = state.lock() {
            if guard.playing {
                guard.playing = false;
            }
        }

        // Fast 200ms timeline refresh catches Spotify seeks, pauses, and song changes instantly
        match cmd_rx.recv_timeout(Duration::from_millis(200)) {
            Ok(cmd) => {
                if let Some(s) = pick_preferred_session(&manager) {
                    dispatch_command(&s, cmd);
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

fn pick_preferred_session(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
) -> Option<GlobalSystemMediaTransportControlsSession> {
    if let Ok(sessions) = manager.GetSessions() {
        let mut spotify_candidate: Option<GlobalSystemMediaTransportControlsSession> = None;
        for session in sessions {
            let id = session
                .SourceAppUserModelId()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if id.contains("spotify") {
                let is_playing = session
                    .GetPlaybackInfo()
                    .and_then(|p| p.PlaybackStatus())
                    .map(|st| {
                        st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing
                    })
                    .unwrap_or(false);
                if is_playing {
                    return Some(session);
                }
                spotify_candidate = Some(session);
            }
        }
        if let Some(sp) = spotify_candidate {
            return Some(sp);
        }
    }
    manager.GetCurrentSession().ok()
}

fn dispatch_command(session: &GlobalSystemMediaTransportControlsSession, cmd: MediaCommand) {
    match cmd {
        MediaCommand::TogglePlayPause => {
            let _ = session.TryTogglePlayPauseAsync().and_then(|op| op.join());
        }
        MediaCommand::NextTrack => {
            let _ = session.TrySkipNextAsync().and_then(|op| op.join());
        }
        MediaCommand::PreviousTrack => {
            let _ = session.TrySkipPreviousAsync().and_then(|op| op.join());
        }
        MediaCommand::SeekSeconds(sec) => {
            let ticks = (sec.max(0.0) * 10_000_000.0) as i64;
            let _ = session
                .TryChangePlaybackPositionAsync(ticks)
                .and_then(|op| op.join());
        }
    }
}

fn read_thumbnail_bytes(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<Vec<u8>> {
    let thumb = props.Thumbnail().ok()?;
    let stream = thumb.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 4 * 1024 * 1024 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    reader.LoadAsync(size).ok()?.join().ok()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    Some(bytes)
}

fn clean_app_id(raw: &str) -> String {
    let lower = raw.to_lowercase();
    if lower.contains("spotify") {
        "Spotify".to_string()
    } else if lower.contains("msedge") {
        "Edge".to_string()
    } else if lower.contains("chrome") {
        "Chrome".to_string()
    } else if lower.contains("applemusic") {
        "Apple Music".to_string()
    } else {
        raw.split('!').next().unwrap_or("Media").to_string()
    }
}
