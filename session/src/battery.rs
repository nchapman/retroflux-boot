//! Read-only battery status. Missing, inconsistent or unknown is not 0%.
use serde::Serialize;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

pub fn baseos() -> Option<Battery> {
    let sample = std::fs::read_to_string("/sys/class/power_supply/axp2202-battery/uevent").ok()?;
    parse(&sample)
}

fn parse(sample: &str) -> Option<Battery> {
    let field = |key| sample.lines().find_map(|line| line.strip_prefix(key));
    if field("POWER_SUPPLY_PRESENT=")? != "1" {
        return None;
    }
    let percent = field("POWER_SUPPLY_CAPACITY=")?.parse::<u8>().ok()?;
    let charging = match field("POWER_SUPPLY_STATUS=")? {
        "Charging" => true,
        "Discharging" | "Not charging" | "Full" => false,
        _ => return None,
    };
    (percent <= 100).then_some(Battery { percent, charging })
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
    fn missing_or_invalid_readings_are_unavailable() {
        assert_eq!(parse(""), None);
        assert_eq!(sample("0", "50", "Discharging"), None);
        assert_eq!(sample("1", "50", "Unknown"), None);
        for level in ["", "-1", "101", "256", "75%"] {
            assert_eq!(sample("1", level, "Charging"), None);
        }
    }
}
