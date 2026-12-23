use serde::Deserialize;
use std::ffi::c_void;
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest,
};
use windows::core::{HSTRING, PCWSTR, w};

#[derive(Debug, Clone)]
pub struct LyricLine {
    pub time_secs: f64,
    pub text: String,
}

#[derive(Debug, Deserialize)]
struct LrcLibResponse {
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    duration: Option<f64>,
}

/// Fetches synchronized .lrc lyrics from lrclib.net using Windows' native WinHTTP TLS stack
/// (zero reqwest/tokio/rustls bloat — adds ~0 KB binary overhead and <100 KB RAM).
/// Tries exact `/api/get` first, then falls back to `/api/search` with cleaned track/artist names
/// (e.g. stripping "(feat. ...)", "[Remastered]", "- Single") and selects the closest duration match.
pub fn fetch_synced_lyrics_winhttp(
    artist: &str,
    track: &str,
    album: &str,
    duration_secs: u32,
) -> Option<Vec<LyricLine>> {
    // 1. Exact match via /api/get
    let mut query = format!(
        "/api/get?artist_name={}&track_name={}",
        percent_encode(artist),
        percent_encode(track)
    );
    if !album.is_empty() {
        query.push_str(&format!("&album_name={}", percent_encode(album)));
    }
    if duration_secs > 0 {
        query.push_str(&format!("&duration={}", duration_secs));
    }

    if let Some(body) = winhttp_https_get("lrclib.net", &query) {
        if let Ok(parsed) = serde_json::from_str::<LrcLibResponse>(&body) {
            if let Some(raw_lrc) = parsed.synced_lyrics {
                let lines = parse_lrc(&raw_lrc);
                if !lines.is_empty() {
                    return Some(lines);
                }
            }
        }
    }

    // 2. Fallback via /api/search using cleaned title & primary artist
    let clean_title = clean_track_title(track);
    let primary_artist = artist
        .split(&[',', '&', ';'][..])
        .next()
        .unwrap_or(artist)
        .trim();

    let search_queries = [
        format!(
            "/api/search?track_name={}&artist_name={}",
            percent_encode(&clean_title),
            percent_encode(primary_artist)
        ),
        format!(
            "/api/search?q={}",
            percent_encode(&format!("{} {}", primary_artist, clean_title))
        ),
    ];

    for sq in &search_queries {
        if let Some(body) = winhttp_https_get("lrclib.net", sq) {
            if let Ok(results) = serde_json::from_str::<Vec<LrcLibResponse>>(&body) {
                if let Some(best_lrc) = pick_best_synced_result(results, duration_secs) {
                    let lines = parse_lrc(&best_lrc);
                    if !lines.is_empty() {
                        return Some(lines);
                    }
                }
            }
        }
    }

    None
}

fn pick_best_synced_result(results: Vec<LrcLibResponse>, target_duration: u32) -> Option<String> {
    let mut best: Option<(f64, String)> = None;
    for item in results {
        let Some(lrc) = item.synced_lyrics else {
            continue;
        };
        if lrc.trim().is_empty() {
            continue;
        }
        let diff = match (target_duration > 0, item.duration) {
            (true, Some(d)) => (d - target_duration as f64).abs(),
            _ => 999.0,
        };
        match &best {
            None => best = Some((diff, lrc)),
            Some((best_diff, _)) if diff < *best_diff => best = Some((diff, lrc)),
            _ => {}
        }
    }
    best.map(|(_, lrc)| lrc)
}

/// Strips noisy Spotify suffixes like "(Remastered 2011)", "[feat. X]", or "- Acoustic"
/// so LRCLIB search reliably finds the synced lyrics.
fn clean_track_title(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    for (open, close) in [('(', ')'), ('[', ']')] {
        while let Some(start) = s.find(open) {
            if let Some(end_rel) = s[start..].find(close) {
                s.replace_range(start..=start + end_rel, " ");
            } else {
                break;
            }
        }
    }
    if let Some(dash_idx) = s.find(" - ") {
        s.truncate(dash_idx);
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Parses standard & multi-timestamp LRC format ("[00:12.34][01:45.67] Line text")
/// plus optional "[offset:+/-ms]" global LRC header tags into sorted timestamped lines.
pub fn parse_lrc(raw: &str) -> Vec<LyricLine> {
    let mut out = Vec::new();
    let mut header_offset_secs = 0.0f64;

    for line in raw.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('[') {
            continue;
        }

        // Check for LRC global [offset:ms] metadata tag
        if let Some(rest) = trimmed.strip_prefix("[offset:") {
            if let Some(end) = rest.find(']') {
                if let Ok(ms) = rest[..end].trim().parse::<f64>() {
                    header_offset_secs = ms / 1000.0;
                }
            }
            continue;
        }

        let mut timestamps = Vec::new();
        let mut rest = trimmed;
        while rest.starts_with('[') {
            let Some(end_bracket) = rest.find(']') else {
                break;
            };
            let stamp = &rest[1..end_bracket];
            let mut parts = stamp.split(':');
            if let (Some(m_str), Some(s_str)) = (parts.next(), parts.next()) {
                if let (Ok(mins), Ok(secs)) = (m_str.parse::<f64>(), s_str.parse::<f64>()) {
                    timestamps.push(mins * 60.0 + secs);
                }
            }
            rest = &rest[end_bracket + 1..];
        }

        let text = rest.trim();
        if text.is_empty() || timestamps.is_empty() {
            continue;
        }

        for t in timestamps {
            out.push(LyricLine {
                time_secs: (t - header_offset_secs).max(0.0),
                text: text.to_string(),
            });
        }
    }

    out.sort_by(|a, b| a.time_secs.total_cmp(&b.time_secs));
    out
}

/// O(log n) lookup returning (active_line, next_line, line_progress_0_to_1) at `position_secs`.
pub fn active_and_next_at(
    lines: &[LyricLine],
    position_secs: f64,
) -> (Option<&str>, Option<&str>, f32) {
    if lines.is_empty() {
        return (None, None, 0.0);
    }
    let idx = lines.partition_point(|l| l.time_secs <= position_secs + 0.08);
    if idx == 0 {
        return (None, Some(lines[0].text.as_str()), 0.0);
    }
    let cur = &lines[idx - 1];
    let next = lines.get(idx);
    let progress = match next {
        Some(n) if n.time_secs > cur.time_secs => {
            ((position_secs - cur.time_secs) / (n.time_secs - cur.time_secs)).clamp(0.0, 1.0) as f32
        }
        _ => 1.0,
    };
    (
        Some(cur.text.as_str()),
        next.map(|n| n.text.as_str()),
        progress,
    )
}

pub fn winhttp_https_get(host: &str, path_and_query: &str) -> Option<String> {
    unsafe {
        let h_session = WinHttpOpen(
            w!("VeloNotch/0.1 (Windows 11; DirectComposition)"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_session.is_null() {
            return None;
        }

        let host_h = HSTRING::from(host);
        let h_connect = WinHttpConnect(h_session, PCWSTR(host_h.as_ptr()), 443, 0);
        if h_connect.is_null() {
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }

        let path_h = HSTRING::from(path_and_query);
        let h_request = WinHttpOpenRequest(
            h_connect,
            w!("GET"),
            PCWSTR(path_h.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if h_request.is_null() {
            let _ = WinHttpCloseHandle(h_connect);
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }

        let mut response_bytes = Vec::with_capacity(4096);
        let ok = WinHttpSendRequest(h_request, None, None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(h_request, std::ptr::null_mut()).is_ok();

        if ok {
            loop {
                let mut avail: u32 = 0;
                if WinHttpQueryDataAvailable(h_request, &mut avail).is_err() || avail == 0 {
                    break;
                }
                let mut chunk = vec![0u8; avail as usize];
                let mut read: u32 = 0;
                if WinHttpReadData(
                    h_request,
                    chunk.as_mut_ptr() as *mut c_void,
                    avail,
                    &mut read,
                )
                .is_err()
                    || read == 0
                {
                    break;
                }
                response_bytes.extend_from_slice(&chunk[..read as usize]);
                if response_bytes.len() > 256 * 1024 {
                    break;
                }
            }
        }

        let _ = WinHttpCloseHandle(h_request);
        let _ = WinHttpCloseHandle(h_connect);
        let _ = WinHttpCloseHandle(h_session);

        if response_bytes.is_empty() {
            None
        } else {
            String::from_utf8(response_bytes).ok()
        }
    }
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{:02X}", byte)),
        }
    }
    out
}
