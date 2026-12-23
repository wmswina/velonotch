use serde::Deserialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Debug, Clone, Deserialize)]
pub struct Holiday {
    pub name: String,
    pub date: String,
    #[serde(default)]
    pub state_codes: Vec<String>,
}

impl Holiday {
    pub fn state_label(&self) -> String {
        const ALL_REGIONS: usize = 16;
        if self.state_codes.len() >= ALL_REGIONS {
            return "All states".to_string();
        }

        self.state_codes
            .iter()
            .map(|code| match code.as_str() {
                "JHR" => "Johor",
                "KDH" => "Kedah",
                "KTN" => "Kelantan",
                "MLK" => "Melaka",
                "NSN" => "Negeri Sembilan",
                "PHG" => "Pahang",
                "PRK" => "Perak",
                "PLS" => "Perlis",
                "PNG" => "Pulau Pinang",
                "SBH" => "Sabah",
                "SWK" => "Sarawak",
                "SGR" => "Selangor",
                "TRG" => "Terengganu",
                "KUL" => "Kuala Lumpur",
                "LBN" => "Labuan",
                "PJY" => "Putrajaya",
                other => other,
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn days_from(&self, today: (i32, u32, u32)) -> Option<i64> {
        let (year, month, day) = parse_date(&self.date)?;
        Some(days_from_civil(year, month, day) - days_from_civil(today.0, today.1, today.2))
    }
}

#[derive(Clone, Default)]
pub struct HolidayCalendar {
    records: Arc<Mutex<Vec<Holiday>>>,
    available: Arc<AtomicBool>,
}

impl HolidayCalendar {
    pub fn start() -> Self {
        let calendar = Self::default();
        let records = calendar.records.clone();
        let available = calendar.available.clone();
        std::thread::spawn(move || {
            loop {
                let year = today_local().0;
                let mut updated = Vec::new();
                let mut received_response = false;
                for requested_year in [year, year + 1] {
                    let path = format!("/api/v1/holidays?year={requested_year}");
                    if let Some(body) =
                        crate::lyrics::winhttp_https_get("malaysia-holiday.dydxsoft.my", &path)
                    {
                        if let Ok(response) = serde_json::from_str::<HolidayResponse>(&body) {
                            received_response = true;
                            updated.extend(response.data);
                        }
                    }
                }
                if received_response {
                    updated.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.name.cmp(&b.name)));
                    if let Ok(mut current) = records.lock() {
                        *current = updated;
                        available.store(true, Ordering::SeqCst);
                    }
                }
                std::thread::sleep(Duration::from_secs(if received_response {
                    6 * 60 * 60
                } else {
                    5 * 60
                }));
            }
        });
        calendar
    }

    pub fn snapshot(&self) -> Vec<Holiday> {
        self.records
            .lock()
            .map(|records| records.clone())
            .unwrap_or_default()
    }

    pub fn is_available(&self) -> bool {
        self.available.load(Ordering::SeqCst)
    }
}

#[derive(Deserialize)]
struct HolidayResponse {
    #[serde(default)]
    data: Vec<Holiday>,
}

pub fn today_local() -> (i32, u32, u32) {
    let local = unsafe { GetLocalTime() };
    (local.wYear as i32, local.wMonth as u32, local.wDay as u32)
}

pub fn parse_date(value: &str) -> Option<(i32, u32, u32)> {
    let mut parts = value.split('-');
    let year = parts.next()?.parse().ok()?;
    let month = parts.next()?.parse().ok()?;
    let day = parts.next()?.parse().ok()?;
    if parts.next().is_some()
        || !(1..=12).contains(&month)
        || day == 0
        || day > days_in_month(year, month)
    {
        return None;
    }
    Some((year, month, day))
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 0,
    }
}

fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let year = year - i32::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = month as i32;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day as i32 - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    (era * 146097 + day_of_era - 719468) as i64
}

#[cfg(test)]
mod tests {
    use super::{Holiday, days_in_month, parse_date};

    #[test]
    fn parses_dates_and_handles_leap_years() {
        assert_eq!(parse_date("2024-02-29"), Some((2024, 2, 29)));
        assert_eq!(parse_date("2025-02-29"), None);
        assert_eq!(days_in_month(2000, 2), 29);
        assert_eq!(days_in_month(1900, 2), 28);
    }

    #[test]
    fn counts_days_and_formats_region_coverage() {
        let holiday = Holiday {
            name: "Holiday".to_string(),
            date: "2026-01-08".to_string(),
            state_codes: vec!["JHR".to_string(), "KUL".to_string()],
        };
        assert_eq!(holiday.days_from((2026, 1, 1)), Some(7));
        assert_eq!(holiday.days_from((2026, 1, 9)), Some(-1));
        assert_eq!(holiday.state_label(), "Johor, Kuala Lumpur");

        let nationwide = Holiday {
            state_codes: (0..16).map(|n| n.to_string()).collect(),
            ..holiday
        };
        assert_eq!(nationwide.state_label(), "All states");
    }
}
