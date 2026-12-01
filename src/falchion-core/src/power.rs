//! Wireless power settings and battery state (`12 01`, `51 38`, `51 39`,
//! `51 3A`). They apply to the whole keyboard, not to a profile.

use std::fmt;
use std::str::FromStr;

use crate::error::{Error, Result};
use crate::protocol::{Command, Report};

/// How long the keyboard idles before its lights go off (`51 38`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SleepTimeout {
    /// 1 minute.
    Minutes1,
    /// 2 minutes.
    Minutes2,
    /// 3 minutes (factory default).
    #[default]
    Minutes3,
    /// 5 minutes.
    Minutes5,
    /// 10 minutes.
    Minutes10,
    /// Never sleep.
    Never,
}

impl SleepTimeout {
    /// Every option, shortest first.
    pub const ALL: [SleepTimeout; 6] = [
        SleepTimeout::Minutes1,
        SleepTimeout::Minutes2,
        SleepTimeout::Minutes3,
        SleepTimeout::Minutes5,
        SleepTimeout::Minutes10,
        SleepTimeout::Never,
    ];

    /// Wire value: 0-4 for the timed options, 255 for never.
    pub const fn code(self) -> u8 {
        match self {
            SleepTimeout::Minutes1 => 0,
            SleepTimeout::Minutes2 => 1,
            SleepTimeout::Minutes3 => 2,
            SleepTimeout::Minutes5 => 3,
            SleepTimeout::Minutes10 => 4,
            SleepTimeout::Never => 255,
        }
    }

    /// Looks up an option by wire value.
    pub fn from_code(code: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.code() == code)
    }

    /// Minutes before sleeping; `None` for never.
    pub const fn minutes(self) -> Option<u8> {
        match self {
            SleepTimeout::Minutes1 => Some(1),
            SleepTimeout::Minutes2 => Some(2),
            SleepTimeout::Minutes3 => Some(3),
            SleepTimeout::Minutes5 => Some(5),
            SleepTimeout::Minutes10 => Some(10),
            SleepTimeout::Never => None,
        }
    }
}

impl fmt::Display for SleepTimeout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.minutes() {
            Some(m) => write!(f, "{m} min"),
            None => f.write_str("never"),
        }
    }
}

impl FromStr for SleepTimeout {
    type Err = Error;

    /// Accepts `1`, `2`, `3`, `5`, `10` (minutes, optional `min` suffix) or `never`.
    fn from_str(s: &str) -> Result<Self> {
        let wanted = s.trim().to_ascii_lowercase();
        let wanted = wanted.strip_suffix("min").unwrap_or(&wanted).trim();
        Self::ALL
            .into_iter()
            .find(|t| match t.minutes() {
                Some(m) => m.to_string() == wanted,
                None => wanted == "never",
            })
            .ok_or_else(|| Error::UnknownValue {
                kind: "sleep timeout",
                value: s.to_string(),
            })
    }
}

/// Battery percentage below which the keyboard shows its low-battery alert
/// (`51 3A`): 0 (never) or 10-50% in steps of 10.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LowBatteryThreshold(u8);

impl LowBatteryThreshold {
    /// Never alert.
    pub const NEVER: Self = Self(0);
    /// Highest wire value (50%).
    const MAX_CODE: u8 = 5;

    /// Creates a threshold from a percentage: 0, 10, 20, 30, 40 or 50.
    /// The keyboard itself accepts any byte, so this is where we check.
    pub fn new(percent: u8) -> Result<Self> {
        if percent.is_multiple_of(10) && percent / 10 <= Self::MAX_CODE {
            Ok(Self(percent / 10))
        } else {
            Err(Error::UnknownValue {
                kind: "low-battery threshold",
                value: percent.to_string(),
            })
        }
    }

    /// Every option: never, then 10-50%.
    pub fn all() -> [Self; 6] {
        [0, 1, 2, 3, 4, 5].map(Self)
    }

    /// Percentage, 0 meaning never.
    pub const fn percent(self) -> u8 {
        self.0 * 10
    }

    /// Wire value, 0-5.
    pub const fn code(self) -> u8 {
        self.0
    }

    /// Looks up a threshold by wire value (0-5).
    pub fn from_code(code: u8) -> Option<Self> {
        (code <= Self::MAX_CODE).then_some(Self(code))
    }
}

impl fmt::Display for LowBatteryThreshold {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            0 => f.write_str("never"),
            _ => write!(f, "{}%", self.percent()),
        }
    }
}

impl FromStr for LowBatteryThreshold {
    type Err = Error;

    /// Accepts `never` or 10, 20, 30, 40, 50 (optional `%`).
    fn from_str(s: &str) -> Result<Self> {
        let text = s.trim().to_ascii_lowercase();
        if text == "never" {
            return Ok(Self::NEVER);
        }
        let digits = text.strip_suffix('%').unwrap_or(&text);
        match digits.parse::<u8>() {
            Ok(percent) if percent > 0 => Self::new(percent),
            _ => Err(Error::UnknownValue {
                kind: "low-battery threshold",
                value: s.to_string(),
            }),
        }
    }
}

/// What the lights do when the battery is below the threshold (`51 39`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PowerSaving {
    /// Lights keep their normal brightness.
    #[default]
    Off,
    /// Main lighting turns off.
    LightsOff,
    /// Main lighting dims.
    Dim,
}

impl PowerSaving {
    /// Every mode.
    pub const ALL: [PowerSaving; 3] = [PowerSaving::Off, PowerSaving::LightsOff, PowerSaving::Dim];

    /// Wire value: 0 off, 1 lights off, 2 dim.
    pub const fn code(self) -> u8 {
        match self {
            PowerSaving::Off => 0,
            PowerSaving::LightsOff => 1,
            PowerSaving::Dim => 2,
        }
    }

    /// Looks up a mode by wire value.
    pub fn from_code(code: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.code() == code)
    }

    /// Command-line name: `off`, `lights-off` or `dim`.
    pub const fn name(self) -> &'static str {
        match self {
            PowerSaving::Off => "off",
            PowerSaving::LightsOff => "lights-off",
            PowerSaving::Dim => "dim",
        }
    }

    /// Short label for menus.
    pub const fn label(self) -> &'static str {
        match self {
            PowerSaving::Off => "Off",
            PowerSaving::LightsOff => "Lights off",
            PowerSaving::Dim => "Dim lights",
        }
    }
}

impl fmt::Display for PowerSaving {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for PowerSaving {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        let wanted = s.trim().to_ascii_lowercase().replace(['_', ' '], "-");
        Self::ALL
            .into_iter()
            .find(|m| m.name() == wanted)
            .ok_or_else(|| Error::UnknownValue {
                kind: "power saving mode",
                value: s.to_string(),
            })
    }
}

/// The three configurable power settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PowerSettings {
    /// Idle time before sleeping.
    pub sleep: SleepTimeout,
    /// Battery level that triggers the low-battery alert.
    pub low_battery: LowBatteryThreshold,
    /// What the lights do below the threshold.
    pub saving: PowerSaving,
}

/// Everything `12 01` reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerStatus {
    /// Current settings.
    pub settings: PowerSettings,
    /// Battery charge, 0-100.
    pub battery_percent: u8,
    /// Battery level in tens of percent (`4` at 40%).
    pub battery_level: u8,
    /// Whether the battery is charging.
    pub charging: bool,
    /// Battery voltage in millivolts.
    pub voltage_mv: u16,
}

/// Parses a power-info reply (`12 01`). Unknown setting codes are errors.
pub fn parse_power_info(report: &Report) -> Result<PowerStatus> {
    if report.command() != Some(Command::PowerInfo) {
        let [a, b] = report.command_bytes();
        let msg = format!("expected power info reply, got {a:02X} {b:02X}");
        return Err(Error::MalformedReport(msg));
    }
    let data = report.bytes();
    let bad = |what: &str, code: u8| {
        Error::MalformedReport(format!("unknown {what} code {code:#04x} in power info"))
    };
    let sleep = SleepTimeout::from_code(data[6]).ok_or_else(|| bad("sleep timer", data[6]))?;
    let saving = PowerSaving::from_code(data[7]).ok_or_else(|| bad("power saving", data[7]))?;
    let low_battery =
        LowBatteryThreshold::from_code(data[9]).ok_or_else(|| bad("low-battery", data[9]))?;
    Ok(PowerStatus {
        settings: PowerSettings {
            sleep,
            low_battery,
            saving,
        },
        battery_percent: data[10],
        battery_level: data[5],
        charging: data[8] != 0,
        voltage_mv: u16::from_le_bytes([data[11], data[12]]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::REPORT_LEN;

    #[test]
    fn sleep_codes_round_trip() {
        for t in SleepTimeout::ALL {
            assert_eq!(SleepTimeout::from_code(t.code()), Some(t));
        }
        assert_eq!(SleepTimeout::Minutes10.code(), 4);
        assert_eq!(SleepTimeout::Never.code(), 255);
        for bad in [5, 6, 100, 254] {
            assert_eq!(SleepTimeout::from_code(bad), None);
        }
        assert_eq!(SleepTimeout::default(), SleepTimeout::Minutes3);
    }

    #[test]
    fn sleep_display_and_minutes() {
        assert_eq!(SleepTimeout::Minutes3.to_string(), "3 min");
        assert_eq!(SleepTimeout::Never.to_string(), "never");
        assert_eq!(SleepTimeout::Minutes5.minutes(), Some(5));
        assert_eq!(SleepTimeout::Never.minutes(), None);
    }

    #[test]
    fn sleep_parses_and_rejects() {
        for (text, want) in [
            ("1", SleepTimeout::Minutes1),
            ("5", SleepTimeout::Minutes5),
            ("10", SleepTimeout::Minutes10),
            (" 3 min ", SleepTimeout::Minutes3),
            ("Never", SleepTimeout::Never),
        ] {
            assert_eq!(text.parse::<SleepTimeout>(), Ok(want), "{text}");
        }
        for bad in ["7", "", "soon", "0", "-1", "255"] {
            assert!(bad.parse::<SleepTimeout>().is_err(), "{bad}");
        }
    }

    #[test]
    fn threshold_accepts_documented_steps_only() {
        for percent in [0, 10, 20, 30, 40, 50] {
            let t = LowBatteryThreshold::new(percent).unwrap();
            assert_eq!(t.percent(), percent);
            assert_eq!(t.code(), percent / 10);
        }
        for bad in [5, 15, 51, 60, 100, 255] {
            assert!(LowBatteryThreshold::new(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn threshold_codes_and_display() {
        for code in 0..=5 {
            let t = LowBatteryThreshold::from_code(code).unwrap();
            assert_eq!(t.code(), code);
        }
        assert_eq!(LowBatteryThreshold::from_code(6), None);
        assert_eq!(LowBatteryThreshold::from_code(255), None);
        assert_eq!(LowBatteryThreshold::all().len(), 6);
        assert_eq!(LowBatteryThreshold::NEVER.to_string(), "never");
        assert_eq!(LowBatteryThreshold::new(30).unwrap().to_string(), "30%");
        assert_eq!(LowBatteryThreshold::default(), LowBatteryThreshold::NEVER);
    }

    #[test]
    fn threshold_parses_and_rejects() {
        let want = LowBatteryThreshold::new(20).unwrap();
        for text in ["20", "20%", " 20 "] {
            assert_eq!(text.parse::<LowBatteryThreshold>(), Ok(want), "{text}");
        }
        assert_eq!("never".parse(), Ok(LowBatteryThreshold::NEVER));
        for bad in ["0", "15", "60", "", "low", "-10", "300"] {
            assert!(bad.parse::<LowBatteryThreshold>().is_err(), "{bad}");
        }
    }

    #[test]
    fn saving_codes_names_and_parsing() {
        for m in PowerSaving::ALL {
            assert_eq!(PowerSaving::from_code(m.code()), Some(m));
            assert_eq!(m.name().parse::<PowerSaving>(), Ok(m));
            assert_eq!(m.to_string(), m.name());
            assert!(!m.label().is_empty());
        }
        assert_eq!(PowerSaving::from_code(3), None);
        assert_eq!("Lights_Off".parse(), Ok(PowerSaving::LightsOff));
        for bad in ["7", "", "soon", "on"] {
            assert!(bad.parse::<PowerSaving>().is_err(), "{bad}");
        }
    }

    fn power_reply(fill: &[(usize, u8)]) -> Report {
        let mut raw = [0u8; REPORT_LEN];
        raw[..2].copy_from_slice(&[0x12, 0x01]);
        for &(at, value) in fill {
            raw[at] = value;
        }
        Report::from_raw(raw)
    }

    // Charging at 40%, 3902 mV (PROTOCOL.md sample): sleep 2, saving 2, threshold 5.
    const SAMPLE: [(usize, u8); 8] = [
        (5, 4),
        (6, 2),
        (7, 2),
        (8, 1),
        (9, 5),
        (10, 40),
        (11, 0x3E),
        (12, 0x0F),
    ];

    #[test]
    fn parses_sample_reply() {
        let status = parse_power_info(&power_reply(&SAMPLE)).unwrap();
        assert_eq!(status.settings.sleep, SleepTimeout::Minutes3);
        assert_eq!(status.settings.saving, PowerSaving::Dim);
        assert_eq!(status.settings.low_battery.percent(), 50);
        assert_eq!(status.battery_percent, 40);
        assert_eq!(status.battery_level, 4);
        assert!(status.charging);
        assert_eq!(status.voltage_mv, 3902);
    }

    #[test]
    fn parses_never_sleep_and_not_charging() {
        let status = parse_power_info(&power_reply(&[(6, 255), (11, 0xC4), (12, 0x0E)])).unwrap();
        assert_eq!(status.settings.sleep, SleepTimeout::Never);
        assert!(!status.charging);
        assert_eq!(status.voltage_mv, 3780);
    }

    #[test]
    fn rejects_wrong_command_and_unknown_codes() {
        let err = parse_power_info(&Report::device_info()).unwrap_err();
        assert!(matches!(err, Error::MalformedReport(m) if m.contains("12 00")));
        for (at, value) in [(6, 7), (7, 3), (9, 6)] {
            let reply = power_reply(&[(at, value)]);
            let err = parse_power_info(&reply).unwrap_err();
            assert!(matches!(err, Error::MalformedReport(_)), "byte {at}");
        }
    }
}
