//! High-level keyboard operations built on a [`Transport`].

use std::collections::BTreeMap;

use crate::color::Rgb;
use crate::colormap::ColorMap;
use crate::error::{Error, Result};
use crate::keymap::{LedId, KEYS};
use crate::lighting::LightingSettings;
use crate::power::{
    parse_power_info, LowBatteryThreshold, PowerSaving, PowerSettings, PowerStatus, SleepTimeout,
};
use crate::protocol::{parse_device_info, DeviceStatus, Report, MAX_DIRECT_KEYS};
use crate::touchbar::TouchBarDisplay;
use crate::transport::Transport;

/// Default time to wait for each reply, in milliseconds. Armoury Crate waits
/// up to 1500 ms.
pub const DEFAULT_TIMEOUT_MS: i32 = 1500;

/// Unrelated reports (e.g. stale replies) skipped while waiting for an ack.
const MAX_SKIPPED_REPLIES: usize = 8;

/// A connected keyboard.
#[derive(Debug)]
pub struct Keyboard<T> {
    transport: T,
    timeout_ms: i32,
}

impl<T: Transport> Keyboard<T> {
    /// Wraps an open transport.
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            timeout_ms: DEFAULT_TIMEOUT_MS,
        }
    }

    /// Sets how long to wait for each reply.
    pub fn with_timeout(mut self, timeout_ms: i32) -> Self {
        self.timeout_ms = timeout_ms;
        self
    }

    /// Returns the underlying transport.
    pub fn into_inner(self) -> T {
        self.transport
    }

    /// Reads firmware versions, the active profile and the active effect.
    pub fn status(&mut self) -> Result<DeviceStatus> {
        let reply = self.transact(&Report::device_info())?;
        parse_device_info(&reply)
    }

    /// Reads the active onboard profile (1-6) without changing anything.
    /// Meaningless when a dongle reports no keyboard connected.
    pub fn active_profile(&mut self) -> Result<u8> {
        self.status().map(|status| status.profile)
    }

    /// Selects onboard profile `n` (1-6) and returns the keyboard's status
    /// afterwards, which carries the new profile and its lighting effect.
    /// Unsaved live changes are lost. Invalid numbers are rejected before
    /// anything is sent.
    pub fn select_profile(&mut self, n: u8) -> Result<DeviceStatus> {
        let report = Report::select_profile(n)?;
        self.transact(&report)?;
        self.status()
    }

    /// Reads the keyboard firmware version, e.g. `13.61.31`.
    pub fn firmware_version(&mut self) -> Result<String> {
        let status = self.status()?;
        status.firmware.ok_or(Error::DeviceNotFound)
    }

    /// Applies lighting settings. They may be lost on power-off unless saved.
    /// Invalid settings are rejected before anything is sent.
    pub fn apply_lighting(&mut self, settings: &LightingSettings) -> Result<()> {
        let report = Report::set_effect(settings)?;
        self.transact(&report).map(drop)
    }

    /// Reads battery state and the power settings (`12 01`).
    pub fn power_status(&mut self) -> Result<PowerStatus> {
        let reply = self.transact(&Report::power_info())?;
        parse_power_info(&reply)
    }

    /// Sets how long the keyboard idles before sleeping.
    pub fn set_sleep_timeout(&mut self, timeout: SleepTimeout) -> Result<()> {
        self.transact(&Report::set_sleep_timeout(timeout)).map(drop)
    }

    /// Sets what the lights do below the low-battery threshold.
    pub fn set_power_saving(&mut self, mode: PowerSaving) -> Result<()> {
        self.transact(&Report::set_power_saving(mode)).map(drop)
    }

    /// Sets the low-battery threshold.
    pub fn set_low_battery(&mut self, threshold: LowBatteryThreshold) -> Result<()> {
        self.transact(&Report::set_low_battery(threshold)).map(drop)
    }

    /// Applies all three power settings in order (sleep, saving, threshold),
    /// stopping at the first failure.
    pub fn apply_power(&mut self, settings: &PowerSettings) -> Result<()> {
        self.set_sleep_timeout(settings.sleep)?;
        self.set_power_saving(settings.saving)?;
        self.set_low_battery(settings.low_battery)
    }

    /// Sets what the touch bar LED strip shows. The keyboard cannot report the
    /// current mode, so there is no matching getter.
    pub fn set_touch_bar_display(&mut self, mode: TouchBarDisplay) -> Result<()> {
        self.transact(&Report::set_touch_bar_display(mode))
            .map(drop)
    }

    /// Colours individual keys directly. Enters direct mode first (`51 2C 0F`,
    /// cheap and idempotent). That does **not** blank other keys: the keyboard
    /// keeps whatever it showed before (the previous per-key frame, or the
    /// frozen last frame of an animated effect), so keys not listed keep their
    /// old colour. Use [`apply_colors`](Self::apply_colors) for a complete
    /// frame. Colours are not stored on the keyboard: send them again after a
    /// power cycle. Sends 15 keys per report, each waiting for the keyboard's
    /// `C0 82` answer.
    pub fn set_key_colors(&mut self, keys: &[(LedId, Rgb)]) -> Result<()> {
        self.transact(&Report::direct_effect())?;
        for chunk in keys.chunks(MAX_DIRECT_KEYS) {
            self.transact(&Report::direct_colors(chunk)?)?;
        }
        Ok(())
    }

    /// Applies a whole [`ColorMap`] as a complete frame: every key of the
    /// layout is sent, black unless the map names it, so keys left out of the
    /// map really are dark whatever the keyboard showed before.
    /// See [`set_key_colors`](Self::set_key_colors).
    pub fn apply_colors(&mut self, map: &ColorMap) -> Result<()> {
        let mut frame: BTreeMap<LedId, Rgb> = KEYS.iter().map(|k| (k.id, Rgb::BLACK)).collect();
        frame.extend(map.iter());
        let keys: Vec<(LedId, Rgb)> = frame.into_iter().collect();
        self.set_key_colors(&keys)
    }

    /// Saves current settings to the active onboard profile.
    pub fn save(&mut self) -> Result<()> {
        self.transact(&Report::save()).map(drop)
    }

    /// Sends `request` and waits for its echo, skipping unrelated reports.
    fn transact(&mut self, request: &Report) -> Result<Report> {
        self.transport.write(&request.encode())?;
        for _ in 0..=MAX_SKIPPED_REPLIES {
            let reply = Report::from_raw(self.transport.read(self.timeout_ms)?);
            if reply.is_rejection() {
                let [a, b] = request.command_bytes();
                return Err(Error::Rejected(format!("{a:02X} {b:02X}")));
            }
            if reply.acknowledges(request) {
                return Ok(reply);
            }
        }
        let msg = "no acknowledgement among the keyboard's replies".to_string();
        Err(Error::MalformedReport(msg))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lighting::Effect;
    use crate::mock::MockTransport;
    use crate::protocol::{Command, REJECTED, REPORT_LEN};

    fn keyboard(mock: &MockTransport) -> Keyboard<MockTransport> {
        Keyboard::new(mock.clone()).with_timeout(10)
    }

    fn written_commands(mock: &MockTransport) -> Vec<Option<Command>> {
        let written = mock.written().into_iter();
        written.map(|raw| Report::from_raw(raw).command()).collect()
    }

    fn reply(bytes: &[u8]) -> [u8; REPORT_LEN] {
        let mut raw = [0u8; REPORT_LEN];
        raw[..bytes.len()].copy_from_slice(bytes);
        raw
    }

    #[test]
    fn status_and_firmware_success() {
        let mock = MockTransport::new();
        let info = reply(&[0x12, 0x00, 0, 0, 0x13, 0x61, 0x31, 0, 6, 4, 1]);
        mock.queue_raw(info);
        mock.queue_raw(info);
        let mut kb = keyboard(&mock);
        let status = kb.status().unwrap();
        assert_eq!(status.effect(), Some(Effect::Wave));
        assert_eq!(status.profile, 1);
        assert_eq!(kb.firmware_version(), Ok("13.61.31".to_string()));
        let fw = Some(Command::DeviceInfo);
        assert_eq!(written_commands(&mock), [fw, fw]);
    }

    #[test]
    fn firmware_fails_when_dongle_has_no_keyboard() {
        let mock = MockTransport::new();
        let mut raw = reply(&[0x12, 0x00, 0, 0, 7, 0, 2]);
        raw[11] = 0xFF;
        mock.queue_raw(raw);
        assert_eq!(
            keyboard(&mock).firmware_version(),
            Err(Error::DeviceNotFound)
        );
    }

    #[test]
    fn skips_unrelated_replies_before_the_echo() {
        let mock = MockTransport::new();
        mock.queue_raw(reply(&[0x43, 0x02]));
        mock.queue_raw(reply(&[0x50, 0x55]));
        mock.queue_raw(reply(&[0x12, 0x00, 0, 0, 1, 2, 3]));
        let status = keyboard(&mock).status().unwrap();
        assert_eq!(status.firmware.as_deref(), Some("1.2.3"));
    }

    #[test]
    fn gives_up_after_too_many_unrelated_replies() {
        let mock = MockTransport::new();
        for _ in 0..=MAX_SKIPPED_REPLIES {
            mock.queue_raw(reply(&[0x43, 0x02]));
        }
        let result = keyboard(&mock).save();
        assert!(matches!(result, Err(Error::MalformedReport(_))));
    }

    #[test]
    fn rejection_is_reported() {
        let mock = MockTransport::new();
        mock.queue_raw(reply(&REJECTED));
        let result = keyboard(&mock).apply_lighting(&LightingSettings::default());
        assert_eq!(result, Err(Error::Rejected("51 2C".into())));
    }

    #[test]
    fn times_out_without_reply() {
        let mock = MockTransport::new();
        assert_eq!(keyboard(&mock).status(), Err(Error::Timeout));
        assert_eq!(keyboard(&mock).save(), Err(Error::Timeout));
    }

    #[test]
    fn apply_and_save_wait_for_echoes() {
        let mock = MockTransport::echoing();
        let mut kb = keyboard(&mock);
        kb.apply_lighting(&LightingSettings::default()).unwrap();
        kb.save().unwrap();
        let expected = [Some(Command::SetEffect), Some(Command::Save)];
        assert_eq!(written_commands(&mock), expected);
    }

    #[test]
    fn invalid_settings_are_not_sent() {
        let mock = MockTransport::echoing();
        let mut settings = LightingSettings::for_effect(Effect::Wave);
        settings.colors.clear();
        let result = keyboard(&mock).apply_lighting(&settings);
        assert!(matches!(result, Err(Error::InvalidSettings(_))));
        assert!(mock.written().is_empty());
    }

    fn full_map() -> ColorMap {
        let mut map = ColorMap::new();
        map.fill(Rgb::WHITE);
        map
    }

    #[test]
    fn apply_colors_sends_effect_then_chunks_of_fifteen() {
        let mock = MockTransport::echoing();
        keyboard(&mock).apply_colors(&full_map()).unwrap();
        let written = mock.written();
        let counts: Vec<u8> = written[1..].iter().map(|w| w[2]).collect();
        assert_eq!(counts, [15, 15, 15, 15, 8]);
        assert_eq!(written[0][..3], [0x51, 0x2C, 0x0F]);
        let direct = Some(Command::DirectColor);
        let mut expected = vec![Some(Command::SetEffect)];
        expected.extend([direct; 5]);
        assert_eq!(written_commands(&mock), expected);
    }

    #[test]
    fn apply_colors_sends_every_key_once() {
        let mock = MockTransport::echoing();
        keyboard(&mock).apply_colors(&full_map()).unwrap();
        let mut ids: Vec<u8> = Vec::new();
        for raw in &mock.written()[1..] {
            for i in 0..raw[2] as usize {
                ids.push(raw[4 + i * 4]);
            }
        }
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 68);
    }

    #[test]
    fn empty_map_sends_an_all_black_frame() {
        let mock = MockTransport::echoing();
        keyboard(&mock).apply_colors(&ColorMap::new()).unwrap();
        let written = mock.written();
        assert_eq!(
            written_commands(&mock).len(),
            1 + 5,
            "effect + 68 keys in 5 packets"
        );
        let mut seen = 0;
        for raw in &written[1..] {
            for i in 0..raw[2] as usize {
                assert_eq!(raw[5 + i * 4..8 + i * 4], [0, 0, 0]);
                seen += 1;
            }
        }
        assert_eq!(seen, 68);
    }

    #[test]
    fn partial_map_blanks_every_other_key() {
        let mock = MockTransport::echoing();
        let mut map = ColorMap::new();
        let w = crate::keymap::KEYS[17].id;
        map.set(w, Rgb::RED);
        keyboard(&mock).apply_colors(&map).unwrap();
        let mut lit = Vec::new();
        let mut total = 0;
        for raw in &mock.written()[1..] {
            for i in 0..raw[2] as usize {
                total += 1;
                if raw[5 + i * 4..8 + i * 4] != [0, 0, 0] {
                    lit.push((raw[4 + i * 4], raw[5 + i * 4..8 + i * 4].to_vec()));
                }
            }
        }
        assert_eq!(total, 68);
        assert_eq!(lit, [(w.value(), vec![255, 0, 0])]);
    }

    #[test]
    fn set_key_colors_waits_for_c0_82_and_skips_unrelated() {
        let mock = MockTransport::new();
        mock.queue_raw(reply(&[0x51, 0x2C]));
        mock.queue_raw(reply(&[0x43, 0x02]));
        mock.queue_raw(reply(&[0xC0, 0x82, 1]));
        let key = crate::keymap::KEYS[17].id;
        keyboard(&mock).set_key_colors(&[(key, Rgb::RED)]).unwrap();
        assert_eq!(mock.written().len(), 2);
    }

    #[test]
    fn an_echo_does_not_acknowledge_direct_colors() {
        let mock = MockTransport::new();
        mock.queue_raw(reply(&[0x51, 0x2C]));
        mock.queue_raw(reply(&[0xC0, 0x81, 1]));
        let key = crate::keymap::KEYS[0].id;
        let result = keyboard(&mock).set_key_colors(&[(key, Rgb::RED)]);
        assert_eq!(result, Err(Error::Timeout));
    }

    #[test]
    fn apply_colors_failures_propagate() {
        let key = crate::keymap::KEYS[0].id;
        let mock = MockTransport::new();
        mock.queue_raw(reply(&REJECTED));
        let result = keyboard(&mock).set_key_colors(&[(key, Rgb::RED)]);
        assert_eq!(result, Err(Error::Rejected("51 2C".into())));
        let mock = MockTransport::new();
        mock.queue_raw(reply(&[0x51, 0x2C]));
        mock.queue_raw(reply(&REJECTED));
        let result = keyboard(&mock).set_key_colors(&[(key, Rgb::RED)]);
        assert_eq!(result, Err(Error::Rejected("C0 81".into())));
        let result = keyboard(&MockTransport::new()).apply_colors(&full_map());
        assert_eq!(result, Err(Error::Timeout));
    }

    #[test]
    fn write_errors_propagate() {
        let mock = MockTransport::echoing();
        mock.fail_writes_with(Error::Transport("unplugged".into()));
        let mut kb = keyboard(&mock);
        assert!(kb.apply_lighting(&LightingSettings::default()).is_err());
        assert!(kb.save().is_err());
        assert!(kb.status().is_err());
    }

    fn info_with_profile(profile: u8) -> [u8; REPORT_LEN] {
        reply(&[0x12, 0x00, 0, 0, 1, 2, 3, 0, 6, 4, profile])
    }

    #[test]
    fn select_profile_sends_then_reads_status() {
        let mock = MockTransport::new();
        mock.queue_raw(reply(&[0x51, 0x00, 0, 0, 3]));
        mock.queue_raw(info_with_profile(3));
        let status = keyboard(&mock).select_profile(3).unwrap();
        assert_eq!(status.profile, 3);
        assert_eq!(status.effect(), Some(Effect::Wave));
        let select = Some(Command::SelectProfile);
        assert_eq!(written_commands(&mock), [select, Some(Command::DeviceInfo)]);
        assert_eq!(mock.written()[0][..5], [0x51, 0x00, 0, 0, 3]);
    }

    #[test]
    fn select_profile_rejects_invalid_numbers_without_writing() {
        let mock = MockTransport::echoing();
        for n in [0, 7] {
            let result = keyboard(&mock).select_profile(n);
            assert_eq!(result, Err(Error::InvalidProfile(n)));
        }
        assert!(mock.written().is_empty());
    }

    #[test]
    fn select_profile_failures_propagate() {
        let mock = MockTransport::new();
        mock.queue_raw(reply(&REJECTED));
        let result = keyboard(&mock).select_profile(2);
        assert_eq!(result, Err(Error::Rejected("51 00".into())));
        // Nothing queued: timeout waiting for the echo.
        assert_eq!(
            keyboard(&MockTransport::new()).select_profile(2),
            Err(Error::Timeout)
        );
        // Echo arrives but the status read times out.
        let mock = MockTransport::new();
        mock.queue_raw(reply(&[0x51, 0x00]));
        assert_eq!(keyboard(&mock).select_profile(2), Err(Error::Timeout));
        let mock = MockTransport::echoing();
        mock.fail_writes_with(Error::Transport("unplugged".into()));
        assert!(keyboard(&mock).select_profile(2).is_err());
    }

    #[test]
    fn active_profile_reads_status_byte() {
        let mock = MockTransport::new();
        mock.queue_raw(info_with_profile(5));
        assert_eq!(keyboard(&mock).active_profile(), Ok(5));
        assert_eq!(written_commands(&mock), [Some(Command::DeviceInfo)]);
    }

    #[test]
    fn active_profile_errors_on_garbage_or_silence() {
        let mock = MockTransport::new();
        assert_eq!(keyboard(&mock).active_profile(), Err(Error::Timeout));
        mock.queue_raw(reply(&REJECTED));
        assert!(keyboard(&mock).active_profile().is_err());
        let mock = MockTransport::new();
        mock.queue_raw(reply(&REJECTED));
        assert_eq!(
            keyboard(&mock).active_profile(),
            Err(Error::Rejected("12 00".into()))
        );
    }

    fn power_raw(fill: &[(usize, u8)]) -> [u8; REPORT_LEN] {
        let mut raw = [0u8; REPORT_LEN];
        raw[..2].copy_from_slice(&[0x12, 0x01]);
        for &(at, value) in fill {
            raw[at] = value;
        }
        raw
    }

    #[test]
    fn power_status_reads_12_01() {
        let mock = MockTransport::new();
        mock.queue_raw(power_raw(&[(6, 1), (7, 1), (9, 3), (10, 77), (8, 1)]));
        let status = keyboard(&mock).power_status().unwrap();
        assert_eq!(status.settings.sleep, SleepTimeout::Minutes2);
        assert_eq!(status.settings.saving, PowerSaving::LightsOff);
        assert_eq!(status.settings.low_battery.percent(), 30);
        assert_eq!((status.battery_percent, status.charging), (77, true));
        assert_eq!(written_commands(&mock), [Some(Command::PowerInfo)]);
    }

    #[test]
    fn power_status_failures() {
        assert_eq!(
            keyboard(&MockTransport::new()).power_status(),
            Err(Error::Timeout)
        );
        let mock = MockTransport::new();
        mock.queue_raw(reply(&REJECTED));
        assert_eq!(
            keyboard(&mock).power_status(),
            Err(Error::Rejected("12 01".into()))
        );
        let mock = MockTransport::new();
        mock.queue_raw(power_raw(&[(6, 9)]));
        assert!(matches!(
            keyboard(&mock).power_status(),
            Err(Error::MalformedReport(_))
        ));
    }

    #[test]
    fn power_setters_write_the_right_reports() {
        let mock = MockTransport::echoing();
        let mut kb = keyboard(&mock);
        kb.set_sleep_timeout(SleepTimeout::Never).unwrap();
        kb.set_power_saving(PowerSaving::Dim).unwrap();
        kb.set_low_battery(LowBatteryThreshold::new(20).unwrap())
            .unwrap();
        let written = mock.written();
        assert_eq!(written[0][..5], [0x51, 0x38, 0, 0, 0xFF]);
        assert_eq!(written[1][..5], [0x51, 0x39, 0, 0, 2]);
        assert_eq!(written[2][..5], [0x51, 0x3A, 0, 0, 2]);
    }

    #[test]
    fn touch_bar_display_writes_report_and_accepts_echo() {
        let mock = MockTransport::echoing();
        let mut kb = keyboard(&mock);
        kb.set_touch_bar_display(TouchBarDisplay::FollowLighting)
            .unwrap();
        kb.set_touch_bar_display(TouchBarDisplay::BatteryGauge)
            .unwrap();
        let written = mock.written();
        assert_eq!(written[0][..5], [0x51, 0x0A, 0, 0, 0]);
        assert_eq!(written[1][..5], [0x51, 0x0A, 0, 0, 1]);
    }

    #[test]
    fn touch_bar_display_failures() {
        let mock = MockTransport::new();
        mock.queue_raw(reply(&REJECTED));
        let result = keyboard(&mock).set_touch_bar_display(TouchBarDisplay::FollowLighting);
        assert_eq!(result, Err(Error::Rejected("51 0A".into())));
        assert_eq!(
            keyboard(&MockTransport::new()).set_touch_bar_display(TouchBarDisplay::FollowLighting),
            Err(Error::Timeout)
        );
        // An echo for a different command is not an acknowledgement.
        let mock = MockTransport::new();
        mock.queue_raw(reply(&[0x51, 0x3A]));
        assert!(keyboard(&mock)
            .set_touch_bar_display(TouchBarDisplay::FollowLighting)
            .is_err());
    }

    #[test]
    fn power_setters_report_rejection_and_transport_errors() {
        let mock = MockTransport::new();
        mock.queue_raw(reply(&REJECTED));
        let result = keyboard(&mock).set_sleep_timeout(SleepTimeout::Minutes1);
        assert_eq!(result, Err(Error::Rejected("51 38".into())));
        let mock = MockTransport::new();
        mock.queue_raw(reply(&REJECTED));
        let result = keyboard(&mock).set_power_saving(PowerSaving::Off);
        assert_eq!(result, Err(Error::Rejected("51 39".into())));
        let mock = MockTransport::new();
        mock.queue_raw(reply(&REJECTED));
        let result = keyboard(&mock).set_low_battery(LowBatteryThreshold::NEVER);
        assert_eq!(result, Err(Error::Rejected("51 3A".into())));
        let mock = MockTransport::echoing();
        mock.fail_writes_with(Error::Transport("unplugged".into()));
        assert!(keyboard(&mock)
            .set_sleep_timeout(SleepTimeout::Never)
            .is_err());
        assert_eq!(
            keyboard(&MockTransport::new()).set_low_battery(LowBatteryThreshold::NEVER),
            Err(Error::Timeout)
        );
    }

    #[test]
    fn apply_power_sends_all_three_in_order() {
        let mock = MockTransport::echoing();
        let settings = PowerSettings {
            sleep: SleepTimeout::Minutes5,
            low_battery: LowBatteryThreshold::new(40).unwrap(),
            saving: PowerSaving::LightsOff,
        };
        keyboard(&mock).apply_power(&settings).unwrap();
        let expected = [
            Some(Command::SetSleepTimeout),
            Some(Command::SetPowerSaving),
            Some(Command::SetLowBattery),
        ];
        assert_eq!(written_commands(&mock), expected);
        let written = mock.written();
        assert_eq!(written[0][4], 3);
        assert_eq!(written[1][4], 1);
        assert_eq!(written[2][4], 4);
    }

    #[test]
    fn apply_power_stops_at_first_failure() {
        let mock = MockTransport::new();
        mock.queue_raw(reply(&[0x51, 0x38]));
        mock.queue_raw(reply(&REJECTED));
        let result = keyboard(&mock).apply_power(&PowerSettings::default());
        assert_eq!(result, Err(Error::Rejected("51 39".into())));
        assert_eq!(written_commands(&mock).len(), 2, "threshold never sent");
    }

    #[test]
    fn into_inner_returns_transport() {
        let mock = MockTransport::new();
        let mut inner = keyboard(&mock).into_inner();
        inner.write(&Report::save().encode()).unwrap();
        assert_eq!(mock.written().len(), 1);
    }
}
