//! The OS supplies wake-ups. Only the engine interprets a schedule. All
//! instants crossing the database boundary are UTC seconds, independent of
//! the machine's current zone or its offset when a task was created.
use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, TimeZone, Timelike};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

const BAD_DATE: &str = "Choose a valid local date in the selected time zone.";
const BAD_RULE: &str = "Choose one date or at least one day of the week.";
const BAD_ZONE: &str = "Select a valid IANA time zone, for example Europe/Budapest.";

// Allow normal minute timer jitter, including a late first installation.
const GRACE: i64 = 120;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Timing {
    pub zone: String,
    pub time: String,
    pub date: Option<String>,
    pub weekdays: Vec<u32>,
    pub skip_missed: bool,
}

#[derive(Debug, PartialEq)]
pub struct Due {
    pub next: Option<i64>,
    pub missed: u32,
    pub skip: bool,
}

pub(super) fn clock(value: &str) -> Result<NaiveTime, String> {
    NaiveTime::parse_from_str(value, "%H:%M")
        .ok()
        .filter(|time| time.format("%H:%M").to_string() == value)
        .ok_or_else(|| "Enter a valid time as HH:MM.".into())
}

// A repeated local minute has one identity, the earlier instant. A gap
// moves forward to the first real minute *of that date*. Don't silently
// shift an entirely missing day into the next scheduled occurrence.
fn instant(zone: Tz, date: NaiveDate, time: NaiveTime) -> Option<i64> {
    let minute = time.hour() * 60 + time.minute();
    (minute..1440).find_map(|m| {
        zone.from_local_datetime(&date.and_hms_opt(m / 60, m % 60, 0)?)
            .earliest()
            .map(|instant| instant.timestamp())
    })
}

fn local_date(zone: Tz, epoch: i64) -> Result<NaiveDate, String> {
    DateTime::from_timestamp(epoch, 0)
        .filter(|dt| (1..=9999).contains(&dt.year()))
        .map(|dt| dt.with_timezone(&zone).date_naive())
        .ok_or_else(|| BAD_DATE.into())
}

impl Timing {
    fn parse(&self) -> Result<(Tz, NaiveTime, Option<NaiveDate>), String> {
        let zone = self.zone.parse().map_err(|_| BAD_ZONE)?;
        let time = clock(&self.time)?;
        let date = match &self.date {
            Some(date) if self.weekdays.is_empty() => Some(
                NaiveDate::parse_from_str(date, "%Y-%m-%d")
                    .ok()
                    .filter(|d| d.year() > 0 && d.to_string() == *date)
                    .ok_or(BAD_DATE)?,
            ),
            None if !self.weekdays.is_empty()
                && self.weekdays.len() <= 7
                && self.weekdays.iter().all(|d| (1..=7).contains(d)) =>
            {
                None
            }
            _ => return Err(BAD_RULE.into()),
        };
        Ok((zone, time, date))
    }

    pub fn first(&self, now: i64) -> Result<i64, String> {
        let (zone, time, once) = self.parse()?;
        if let Some(day) = once {
            return instant(zone, day, time).ok_or_else(|| BAD_DATE.into());
        }
        let start = local_date(zone, now)?;
        // A whole missing date (e.g. Pacific/Apia) can omit a week.
        start
            .iter_days()
            .take(15)
            .filter(|d| self.weekdays.contains(&d.weekday().number_from_monday()))
            .filter_map(|d| instant(zone, d, time))
            .find(|&t| t >= now)
            .ok_or_else(|| BAD_DATE.into())
    }

    pub fn due(&self, due: i64, now: i64) -> Result<Due, String> {
        if due > now {
            return Err("This schedule is not due yet.".into());
        }
        let (zone, time, once) = self.parse()?;
        let cutoff = now.saturating_sub(GRACE);
        let mut missed = u32::from(due < cutoff);
        let mut latest = due;
        let mut next = None;
        if once.is_none() {
            let start = local_date(zone, due)?;
            let today = local_date(zone, now)?;
            // Walk local days, never add 24 hours to a UTC deadline.
            // Bound corrupt inputs so one claim cannot monopolize SQLite.
            if (today - start).num_days() > 36_600 {
                return Err(
                    "Schedule is over a century overdue. Review its time and save again.".into(),
                );
            }
            for date in start.iter_days().skip(1).take_while(|d| *d <= today) {
                if !self.weekdays.contains(&date.weekday().number_from_monday()) {
                    continue;
                }
                if let Some(at) = instant(zone, date, time).filter(|&t| t > due && t <= now) {
                    missed += u32::from(at < cutoff);
                    latest = at;
                }
            }
            next = Some(self.first(now.checked_add(1).ok_or(BAD_DATE)?)?);
        }
        Ok(Due {
            next,
            missed,
            skip: self.skip_missed && latest < cutoff,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(value: &str) -> i64 {
        DateTime::parse_from_rfc3339(&format!("{value}:00Z"))
            .unwrap()
            .timestamp()
    }

    fn schedule() -> Timing {
        Timing {
            zone: "America/New_York".into(),
            weekdays: (1..=7).collect(),
            time: "02:30".into(),
            date: None,
            skip_missed: false,
        }
    }

    #[test]
    fn spring_gap_uses_first_available_minute_and_recovers_wall_time() {
        let rule = schedule();
        let due = rule.first(utc("2026-03-08T00:00")).unwrap();
        assert_eq!(due, utc("2026-03-08T07:00"));
        assert_eq!(
            rule.due(due, due).unwrap().next,
            Some(utc("2026-03-09T06:30"))
        );
    }

    #[test]
    fn repeated_minutes_claim_once_even_when_waking_during_second_hour() {
        let rule = Timing {
            time: "01:30".into(),
            ..schedule()
        };
        let due = rule.first(utc("2026-11-01T00:00")).unwrap();
        assert_eq!(due, utc("2026-11-01T05:30"));
        let next = utc("2026-11-02T06:30");
        assert_eq!(rule.first(due + 1).unwrap(), next);
        assert_eq!(
            rule.due(due, due + 3600).unwrap(),
            Due {
                next: Some(next),
                missed: 1,
                skip: false
            }
        );
    }

    #[test]
    fn long_sleep_coalesces_or_skips_but_never_suppresses_a_fresh_deadline() {
        let mut rule = Timing {
            zone: "UTC".into(),
            weekdays: (1..=5).collect(),
            ..schedule()
        };
        let friday = utc("2026-12-18T02:30");
        let tuesday = utc("2026-12-22T02:30");
        let mut result = Due {
            next: Some(utc("2026-12-23T02:30")),
            missed: 3,
            skip: false,
        };
        assert_eq!(rule.due(friday, tuesday + 121).unwrap(), result);
        rule.skip_missed = true;
        result.skip = true;
        assert_eq!(rule.due(friday, tuesday + 121).unwrap(), result);
        result.missed = 2;
        result.skip = false;
        assert_eq!(rule.due(friday, tuesday + 120).unwrap(), result);
        assert!(rule.due(tuesday, friday).is_err());
    }

    #[test]
    fn old_one_shot_keeps_original_identity_and_has_no_successor() {
        let mut once = Timing {
            date: Some("2026-03-08".into()),
            weekdays: Vec::new(),
            ..schedule()
        };
        let later = utc("2026-04-01T00:00");
        let due = once.first(later).unwrap();
        assert_eq!(due, utc("2026-03-08T07:00"));
        assert_eq!(
            once.due(due, later).unwrap(),
            Due {
                next: None,
                missed: 1,
                skip: false
            }
        );
        once.skip_missed = true;
        assert!(once.due(due, later).unwrap().skip);
        once.zone = "Pacific/Apia".into();
        once.date = Some("2011-12-30".into());
        assert!(once.first(later).is_err());
    }

    #[test]
    fn validates_before_persisting() {
        for bad in [
            Timing {
                zone: "Europe/Unknown".into(),
                ..schedule()
            },
            Timing {
                weekdays: vec![],
                ..schedule()
            },
            Timing {
                weekdays: vec![0],
                ..schedule()
            },
            Timing {
                time: "24:00".into(),
                ..schedule()
            },
            Timing {
                time: "1:2".into(),
                ..schedule()
            },
            Timing {
                date: Some("2026-03-08".into()),
                ..schedule()
            },
            Timing {
                weekdays: vec![],
                date: Some("2026-02-29".into()),
                ..schedule()
            },
        ] {
            assert!(bad.first(0).is_err());
        }
    }
}
