//! Optional, best-effort notification after a durable state transition.
//! No action, account, prompt, title, error or result crosses this boundary.
use super::calendar::clock;
use crate::engine::Profile;
use chrono::{DateTime, NaiveTime, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Preference {
    pub enabled: bool,
    pub quiet_start: Option<String>,
    pub quiet_end: Option<String>,
}

impl Preference {
    fn hours(&self) -> Result<Option<(NaiveTime, NaiveTime)>, String> {
        match (&self.quiet_start, &self.quiet_end) {
            (None, None) => Ok(None),
            (Some(from), Some(to)) if from != to => Ok(Some((clock(from)?, clock(to)?))),
            _ => Err("Choose different start and end times for quiet hours.".into()),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        self.hours().map(|_| ())
    }

    fn allowed(&self, zone: &str, at: DateTime<Utc>) -> bool {
        if !self.enabled {
            return false;
        }
        let (Ok(zone), Ok(hours)) = (zone.parse::<Tz>(), self.hours()) else {
            return false;
        };
        let local = at.with_timezone(&zone).time();
        match hours {
            None => true,
            Some((from, to)) if from < to => !(from..to).contains(&local),
            Some((from, to)) => (to..from).contains(&local),
        }
    }

    pub fn send(&self, profile: &Profile, zone: &str) {
        if profile.is_isolated() || !self.allowed(zone, Utc::now()) {
            return;
        }
        // Keep a stalled notification service from delaying the next job.
        let (tx, rx) = std::sync::mpsc::channel();
        if std::thread::Builder::new()
            .spawn(move || {
                show();
                let _ = tx.send(());
            })
            .is_ok()
        {
            let _ = rx.recv_timeout(std::time::Duration::from_secs(3));
        }
    }
}

fn show() {
    #[cfg(target_os = "macos")]
    {
        static READY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if !READY.get_or_init(|| notify_rust::set_application("io.n8n.uaw").is_ok()) {
            return;
        }
    }
    let mut message = notify_rust::Notification::new();
    #[cfg(windows)]
    message.app_id("io.n8n.uaw");
    let _ = message
        .appname("UAW")
        .summary("UAW")
        .body("An automation has an update. Open UAW to review.")
        .show();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hour: u32) -> DateTime<Utc> {
        use chrono::TimeZone;
        Utc.with_ymd_and_hms(2026, 12, 1, hour, 0, 0).unwrap()
    }

    #[test]
    fn checks_quiet_hours_in_schedule_zone_including_midnight() {
        let mut preference = Preference {
            enabled: true,
            quiet_start: Some("22:00".into()),
            quiet_end: Some("07:00".into()),
        };
        assert!(!preference.allowed("Europe/Budapest", at(21)));
        assert!(!preference.allowed("Europe/Budapest", at(0)));
        assert!(preference.allowed("Europe/Budapest", at(6)));
        assert!(preference.allowed("UTC", at(21)));
        std::mem::swap(&mut preference.quiet_start, &mut preference.quiet_end);
        assert!(!preference.allowed("UTC", at(7)));
        assert!(preference.allowed("UTC", at(22)));
        assert!(preference.allowed("UTC", at(0)));
    }

    #[test]
    fn silent_by_default_and_on_bad_configuration() {
        let mut preference = Preference::default();
        assert!(!preference.allowed("UTC", at(12)));
        preference.enabled = true;
        assert!(!preference.allowed("Invalid", at(12)));
        assert!(preference.allowed("UTC", at(12)));
        preference.quiet_start = Some("00:00".into());
        assert!(preference.validate().is_err());
        assert!(!preference.allowed("UTC", at(12)));
        preference.quiet_end = Some("00:00".into());
        assert!(preference.validate().is_err());
    }
}
