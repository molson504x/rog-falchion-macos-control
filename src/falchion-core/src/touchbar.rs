//! Touch bar LED display mode (`51 0A`). The keyboard cannot report it, so
//! callers can only remember what they last sent.

use std::fmt;
use std::str::FromStr;

use crate::error::{Error, Result};

/// What the touch bar's LED strip shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TouchBarDisplay {
    /// Battery gauge: blue on battery, green while charging (factory default).
    #[default]
    BatteryGauge,
    /// The strip mimics the keyboard's current lighting effect.
    FollowLighting,
}

impl TouchBarDisplay {
    /// Every mode.
    pub const ALL: [TouchBarDisplay; 2] = [
        TouchBarDisplay::BatteryGauge,
        TouchBarDisplay::FollowLighting,
    ];

    /// Wire value: 1 = battery gauge, 0 = follow the lighting effect.
    pub const fn value(self) -> u8 {
        match self {
            TouchBarDisplay::BatteryGauge => 1,
            TouchBarDisplay::FollowLighting => 0,
        }
    }

    /// Looks up a mode by wire value; anything but 0 or 1 is an error.
    pub fn from_value(value: u8) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|m| m.value() == value)
            .ok_or_else(|| Error::UnknownValue {
                kind: "touch bar display",
                value: value.to_string(),
            })
    }

    /// Short name used on the command line.
    pub const fn name(self) -> &'static str {
        match self {
            TouchBarDisplay::BatteryGauge => "battery",
            TouchBarDisplay::FollowLighting => "lighting",
        }
    }

    /// Human-readable label.
    pub const fn label(self) -> &'static str {
        match self {
            TouchBarDisplay::BatteryGauge => "battery gauge",
            TouchBarDisplay::FollowLighting => "follows lighting",
        }
    }
}

impl fmt::Display for TouchBarDisplay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

impl FromStr for TouchBarDisplay {
    type Err = Error;

    /// Accepts `battery` or `lighting` (`full` is kept as an alias for the
    /// name used before the mode was understood), case-insensitively.
    fn from_str(s: &str) -> Result<Self> {
        let wanted = s.trim().to_ascii_lowercase();
        let wanted = if wanted == "full" {
            "lighting".to_string()
        } else {
            wanted
        };
        Self::ALL
            .into_iter()
            .find(|m| m.name() == wanted)
            .ok_or_else(|| Error::UnknownValue {
                kind: "touch bar display",
                value: s.to_string(),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_trip() {
        for mode in TouchBarDisplay::ALL {
            assert_eq!(TouchBarDisplay::from_value(mode.value()), Ok(mode));
        }
        assert_eq!(TouchBarDisplay::BatteryGauge.value(), 1);
        assert_eq!(TouchBarDisplay::FollowLighting.value(), 0);
        assert_eq!(TouchBarDisplay::default(), TouchBarDisplay::BatteryGauge);
    }

    #[test]
    fn from_value_rejects_others() {
        for v in [2, 3, 255] {
            assert!(TouchBarDisplay::from_value(v).is_err());
        }
    }

    #[test]
    fn parses_case_insensitively() {
        assert_eq!("battery".parse(), Ok(TouchBarDisplay::BatteryGauge));
        assert_eq!(" LIGHTING ".parse(), Ok(TouchBarDisplay::FollowLighting));
        assert_eq!(
            "full".parse(),
            Ok(TouchBarDisplay::FollowLighting),
            "old name"
        );
        assert_eq!("Battery".parse(), Ok(TouchBarDisplay::BatteryGauge));
    }

    #[test]
    fn parse_rejects_unknown() {
        for s in ["blue", "", "gauge"] {
            let err = s.parse::<TouchBarDisplay>().unwrap_err();
            assert!(err.to_string().contains("touch bar display"));
        }
    }

    #[test]
    fn display_uses_labels() {
        assert_eq!(TouchBarDisplay::BatteryGauge.to_string(), "battery gauge");
        assert_eq!(
            TouchBarDisplay::FollowLighting.to_string(),
            "follows lighting"
        );
        assert_eq!(TouchBarDisplay::FollowLighting.name(), "lighting");
    }
}
