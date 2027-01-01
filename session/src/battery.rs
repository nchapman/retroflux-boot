//! Read-only battery status. Missing, inconsistent or unknown is not 0%.
use serde::Serialize;
use std::{fs::read_to_string, time::Instant};

const GAUGE: &str = "/sys/class/power_supply/axp2202-battery/uevent";
const USB: &str = "/sys/class/power_supply/axp2202-usb/online";
pub const SLEEP_RESERVE: u8 = 25;
pub const LOW_SLEEP: u8 = 10;
const CRITICAL: u8 = 5;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

pub fn baseos() -> Option<Battery> {
    parse(&read_to_string(GAUGE).ok()?)
}

fn parse(sample: &str) -> Option<Battery> {
    let (percent, status) = reading(sample)?;
    Some(Battery {
        percent,
        charging: status == "Charging",
    })
}

fn reading(sample: &str) -> Option<(u8, &str)> {
    let field = |key: &str| {
        let mut values = sample.lines().filter_map(|line| line.strip_prefix(key));
        let value = values.next()?;
        values.next().is_none().then_some(value)
    };
    if field("POWER_SUPPLY_PRESENT=")? != "1" {
        return None;
    }
    let capacity = field("POWER_SUPPLY_CAPACITY=")?;
    let percent = capacity.parse::<u8>().ok()?;
    if percent > 100 || capacity != percent.to_string() {
        return None;
    }
    let status = field("POWER_SUPPLY_STATUS=")?;
    match status {
        "Charging" | "Discharging" | "Not charging" | "Full" => Some((percent, status)),
        _ => None,
    }
}

pub fn shutdown_in_standby() -> bool {
    let Ok(sample) = read_to_string(GAUGE) else {
        return false;
    };
    reading(&sample).is_some_and(|(percent, status)| {
        low_for_sleep(percent, status, read_to_string(USB).ok().as_deref())
    })
}

fn low_for_sleep(percent: u8, status: &str, usb: Option<&str>) -> bool {
    percent <= LOW_SLEEP && status == "Discharging" && usb.map(str::trim) == Some("0")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Low {
    pub percent: u8,
    pub shutdown_pending: bool,
}

// Read independently of the status stream: a game need not be polling it.
// "Not charging" alone does not establish that we are on battery power.
pub fn warning() -> Option<Low> {
    let sample = read_to_string(GAUGE).ok()?;
    let (percent, status) = reading(&sample)?;
    let usb = if percent <= CRITICAL {
        read_to_string(USB).ok()
    } else {
        None
    };
    low(percent, status, usb.as_deref())
}

fn low(percent: u8, status: &str, usb: Option<&str>) -> Option<Low> {
    if percent >= SLEEP_RESERVE || !matches!(status, "Discharging" | "Not charging") {
        return None;
    }
    Some(Low {
        percent,
        shutdown_pending: percent <= CRITICAL
            && status == "Discharging"
            && usb.map(str::trim) == Some("0"),
    })
}

#[derive(Debug, PartialEq)]
pub enum Decision {
    Quiet,
    Warn(Low),
    Close,
}

// One monitor per uninterrupted awake interval. Only advance after the
// previous warning has been acknowledged and another timer has elapsed.
#[derive(Default)]
pub struct Monitor {
    critical: u8,
    last: Option<(u8, Instant)>,
}

impl Monitor {
    pub fn observe(&mut self, sample: Option<Low>, now: Instant) -> Decision {
        let Some(low) = sample else {
            *self = Self::default();
            return Decision::Quiet;
        };
        if low.shutdown_pending {
            self.last = None;
            self.critical += 1;
            return if self.critical >= 3 {
                Decision::Close
            } else {
                Decision::Warn(low)
            };
        }
        self.critical = 0;
        // Repeat sparingly, but don't suppress crossing a lower threshold.
        let band = match low.percent {
            0..=CRITICAL => CRITICAL,
            6..=10 => 10,
            11..=15 => 15,
            _ => SLEEP_RESERVE,
        };
        if let Some((previous, when)) = self.last
            && band >= previous
            && now.duration_since(when).as_secs() < 120
        {
            return Decision::Quiet;
        }
        self.last = Some((band, now));
        Decision::Warn(low)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(present: &str, level: &str, status: &str) -> Option<Battery> {
        parse(&format!(
            "POWER_SUPPLY_PRESENT={present}\nPOWER_SUPPLY_STATUS={status}\n\
             POWER_SUPPLY_CAPACITY_ALERT_MIN=15\nPOWER_SUPPLY_CAPACITY={level}\n"
        ))
    }

    #[test]
    fn charging_comes_from_the_battery_not_usb_presence() {
        for (level, status, charging) in [
            (0, "Discharging", false),
            (73, "Charging", true),
            (90, "Not charging", false),
            (100, "Full", false),
        ] {
            assert_eq!(
                sample("1", &level.to_string(), status),
                Some(Battery {
                    percent: level,
                    charging
                })
            );
        }
    }

    #[test]
    fn warnings_escalate_immediately_but_do_not_cover_play_continuously() {
        use std::time::Duration;
        let mut monitor = Monitor::default();
        let start = Instant::now();
        for (percent, seconds, warn) in [
            (24, 0, true),
            (18, 25, false),
            (15, 50, true),
            (16, 75, false),
            (15, 100, false),
            (10, 125, true),
            (9, 244, false),
            (8, 245, true),
        ] {
            let sample = low(percent, "Discharging", Some("0")).unwrap();
            let decision = monitor.observe(Some(sample), start + Duration::from_secs(seconds));
            assert_eq!(
                decision,
                if warn {
                    Decision::Warn(sample)
                } else {
                    Decision::Quiet
                }
            );
        }
    }

    #[test]
    fn plugging_in_or_recovering_resets_both_critical_confirmations() {
        let critical = low(5, "Discharging", Some("0")).unwrap();
        for interrupted in [
            None,
            low(3, "Charging", Some("0")),
            low(4, "Not charging", Some("0")),
            low(5, "Discharging", Some("1")),
            low(6, "Discharging", Some("0")),
            low(5, "Discharging", None),
        ] {
            let mut monitor = Monitor::default();
            let mut next = |value| monitor.observe(value, Instant::now());
            assert_eq!(next(Some(critical)), Decision::Warn(critical));
            assert_eq!(next(Some(critical)), Decision::Warn(critical));
            assert_ne!(next(interrupted), Decision::Close);
            assert_eq!(next(Some(critical)), Decision::Warn(critical));
            assert_eq!(next(Some(critical)), Decision::Warn(critical));
            assert_eq!(next(Some(critical)), Decision::Close);
        }
    }

    #[test]
    fn only_a_confirmed_low_discharge_can_start_or_finish_dark_shutdown() {
        for (percent, status, usb, expected) in [
            (11, "Discharging", Some("0"), false),
            (10, "Discharging", Some("0\n"), true),
            (0, "Discharging", Some("0"), true),
            (9, "Charging", Some("0"), false),
            (8, "Not charging", Some("0"), false),
            (6, "Discharging", Some("1"), false),
            (5, "Discharging", None, false),
        ] {
            assert_eq!(low_for_sleep(percent, status, usb), expected);
        }
    }

    #[test]
    fn ambiguous_samples_never_count_as_empty() {
        let data =
            "POWER_SUPPLY_PRESENT=1\nPOWER_SUPPLY_STATUS=Discharging\nPOWER_SUPPLY_CAPACITY=0\n";
        for extra in [
            "POWER_SUPPLY_PRESENT=0",
            "POWER_SUPPLY_STATUS=Charging",
            "POWER_SUPPLY_CAPACITY=90",
        ] {
            assert_eq!(parse(&format!("{data}{extra}")), None);
        }
    }

    #[test]
    fn shutdown_requires_positive_evidence_of_discharge_and_offline_usb() {
        for (status, usb, pending) in [
            ("Discharging", Some("0\n"), true),
            ("Discharging", Some("1\n"), false),
            ("Discharging", None, false),
            ("Discharging", Some("0\n1"), false),
            ("Not charging", Some("0"), false),
        ] {
            assert_eq!(
                low(5, status, usb),
                Some(Low {
                    percent: 5,
                    shutdown_pending: pending
                })
            );
        }
        for status in ["Charging", "Full", "Unknown"] {
            assert_eq!(low(0, status, Some("0")), None);
        }
        assert_eq!(low(25, "Discharging", Some("0")), None);
        assert!(!low(6, "Discharging", Some("0")).unwrap().shutdown_pending);
    }

    #[test]
    fn missing_or_invalid_readings_are_unavailable() {
        assert_eq!(parse(""), None);
        assert_eq!(sample("0", "50", "Discharging"), None);
        assert_eq!(sample("1", "50", "Unknown"), None);
        for level in ["", "-1", "+0", "00", "101", "256", "75%"] {
            assert_eq!(sample("1", level, "Charging"), None);
        }
    }
}
