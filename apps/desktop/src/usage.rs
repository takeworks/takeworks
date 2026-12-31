//! Counts how many copies of the app are in use, when the user allows it.
//!
//! Once an hour, and only while somebody uses it or a video is being made, the app sends its version, the kind of computer,
//! and whether this is its first time today, this week, this month or ever. There is no id, so the site can only add up.
//! Nothing is sent before the welcome screen, where the choice is made.
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{commands, community::save_private, folders, gateway::Gateway};

const COUNTER: &str = "https://takeworks.app/api/opens";
const BETWEEN_LOOKS: Duration = Duration::from_secs(60);
/// The window reports a click or a key at most once a minute, so this covers a look that comes just before it.
const STILL_IN_USE: u64 = 150;
const WAIT: Duration = Duration::from_secs(30);

/// `TAKEWORKS_COUNTER` replaces the address, for tests and development.
fn counter() -> Option<String> {
    let address = std::env::var("TAKEWORKS_COUNTER").unwrap_or_else(|_| COUNTER.into());
    (address.starts_with("https://") || address.starts_with("http://127.0.0.1:")).then_some(address)
}

/// When somebody last clicked, typed or scrolled in the window, in seconds since 1970.
static TOUCHED: AtomicU64 = AtomicU64::new(0);

/// Somebody is using the window. This stays on the computer, it only decides whether the hour counts.
pub fn touched() {
    TOUCHED.store(seconds_now(), Ordering::Relaxed);
}

fn seconds_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Counts the hours the app is in use. Only the app with a window calls this, so test servers are never counted.
pub async fn keep_counting(c: Arc<Gateway>) {
    let Some(address) = counter() else { return };
    let file = folders::config_dir().join("counted.json");
    loop {
        let allowed = c.settings.read().is_ok_and(|s| s.counts_use());
        if allowed && !commands::is_fresh(&c.settings, &c.folders.videos) {
            let in_use = seconds_now().saturating_sub(TOUCHED.load(Ordering::Relaxed)) < STILL_IN_USE;
            if in_use || crate::is_working().await {
                count(&c.client, &address, &file, seconds_now()).await;
            }
        }
        tokio::time::sleep(BETWEEN_LOOKS).await;
    }
}

/// The hour, day, week and month the app was last counted, all in UTC. The site only ever hears which of them are new.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Counted {
    /// Missing in files from when the app was counted once a day.
    #[serde(default)]
    hour: i64,
    day: i64,
    week: i64,
    month: i64,
}

impl Counted {
    fn at(seconds: u64) -> Self {
        let hour = i64::try_from(seconds / 3600).unwrap_or_default();
        let day = hour.div_euclid(24);
        // 1 January 1970 was a Thursday, and weeks start on Monday
        Self { hour, day, week: (day + 3).div_euclid(7), month: month_of(day) }
    }

    /// What to report, or nothing when this hour was counted already.
    fn news(self, last: Option<Self>) -> Option<Vec<&'static str>> {
        let Some(last) = last else { return Some(vec!["hour", "day", "week", "month", "ever"]) };
        (self.hour != last.hour).then(|| {
            let new = [
                ("hour", true),
                ("day", self.day != last.day),
                ("week", self.week != last.week),
                ("month", self.month != last.month),
            ];
            new.into_iter().filter(|(_, is_new)| *is_new).map(|(name, _)| name).collect()
        })
    }
}

/// Months since the year 0 for a day since 1970, after Howard Hinnant's calendar formulas.
fn month_of(day: i64) -> i64 {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mp = (5 * (doe - (365 * yoe + yoe / 4 - yoe / 100)) + 2) / 153;
    // `mp` counts from March
    (yoe + era * 400) * 12 + mp + 2
}

async fn count(web: &Client, address: &str, file: &Path, seconds: u64) {
    let now = Counted::at(seconds);
    let last = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let Some(first) = now.news(last) else { return };
    let system = if cfg!(target_os = "macos") {
        "mac"
    } else if cfg!(windows) {
        "windows"
    } else {
        "linux"
    };
    let report: Value = json!({"version": env!("CARGO_PKG_VERSION"), "system": system, "first": first});
    let answer = web.post(address).timeout(WAIT).header("content-type", "application/json").body(report.to_string());
    if answer.send().await.is_ok_and(|a| a.status().is_success()) {
        let _ = save_private(file, &json!(now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first second of 2026-12-29.
    const HOUR: u64 = 20_816 * 86_400;

    #[test]
    fn counts_each_hour_day_week_and_month_once() {
        let day = |d: u64| Counted::at(d * 86_400);
        // 2026-12-29 is a Tuesday
        let tuesday = 20_816;
        assert_eq!(day(tuesday).news(None), Some(vec!["hour", "day", "week", "month", "ever"]));
        assert_eq!(day(tuesday).news(Some(day(tuesday))), None);
        assert_eq!(day(tuesday).news(Some(day(tuesday - 1))), Some(vec!["hour", "day"]));
        assert_eq!(Counted::at(tuesday * 86_400 + 3_599).news(Some(day(tuesday))), None, "still the same hour");
        assert_eq!(Counted::at(tuesday * 86_400 + 3_600).news(Some(day(tuesday))), Some(vec!["hour"]));
        assert_eq!(
            day(tuesday).news(Some(day(tuesday - 2))),
            Some(vec!["hour", "day", "week"]),
            "Sunday was another week"
        );
        assert_eq!(
            day(tuesday + 3).news(Some(day(tuesday))),
            Some(vec!["hour", "day", "month"]),
            "1 January, still the same week"
        );
        let old: Counted = serde_json::from_str(r#"{"day":20816,"week":2974,"month":24323}"#).unwrap();
        assert_eq!(day(tuesday).news(Some(old)), Some(vec!["hour"]), "a file from before hours counted");
        assert_eq!(month_of(20_816), 2026 * 12 + 11);
        assert_eq!(month_of(20_819), 2027 * 12);
    }

    #[tokio::test]
    async fn a_report_holds_no_id_and_is_sent_once_an_hour() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let site = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", site.local_addr().unwrap());
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("counted.json");
        let answer = async |status: &str| {
            let (mut s, _) = site.accept().await.unwrap();
            let mut got = String::new();
            while !got.ends_with('}') {
                let mut part = [0; 2048];
                let n = s.read(&mut part).await.unwrap();
                got.push_str(&String::from_utf8_lossy(&part[..n]));
            }
            let reply = format!("HTTP/1.1 {status}\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}");
            s.write_all(reply.as_bytes()).await.unwrap();
            got
        };
        let web = Client::builder().no_proxy().build().unwrap();
        tokio::join!(count(&web, &address, &file, HOUR), answer("404 Not Found"));
        assert!(!file.exists(), "a report nobody took is sent again later");
        let ((), got) = tokio::join!(count(&web, &address, &file, HOUR), answer("200 OK"));
        let sent: Value = serde_json::from_str(got.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        let mut keys: Vec<_> = sent.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["first", "system", "version"]);
        assert_eq!(sent["first"], json!(["hour", "day", "week", "month", "ever"]));
        // nobody answers a third report, so this only returns because none is sent
        tokio::time::timeout(Duration::from_secs(2), count(&web, &address, &file, HOUR + 3_599)).await.unwrap();
    }
}
