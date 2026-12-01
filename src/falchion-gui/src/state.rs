//! UI-independent application state. Never touches devices directly; see
//! [`crate::worker`]. Every edit the lighting controls make goes through a
//! method here so it stays valid and testable.

use std::time::{Duration, Instant};

use falchion_core::{
    Brightness, ColorMap, ColorMode, DeviceInfo, DeviceStatus, Direction, Effect, LedId,
    LightingSettings, LowBatteryThreshold, PowerSaving, PowerSettings, PowerStatus, Result, Rgb,
    SleepTimeout, Speed, Thickness, TouchBarDisplay, PROFILE_COUNT,
};

use falchion_core::protocol::DIRECT_EFFECT_CODE;

use crate::worker::{Request, Response};

/// How often to check for hotkey profile switches while idle.
pub const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Message shown in the status area.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Status {
    /// Nothing to report.
    #[default]
    Idle,
    /// A successful or in-progress operation.
    Info(String),
    /// A failed operation.
    Error(String),
}

/// State backing the GUI.
#[derive(Debug, Clone, Default)]
pub struct AppState {
    /// Lighting settings being edited. Always valid.
    pub settings: LightingSettings,
    /// Keyboards found by the last refresh.
    pub devices: Vec<DeviceInfo>,
    /// What the first keyboard reported on the last refresh.
    pub keyboard: Option<DeviceStatus>,
    /// Latest status message.
    pub status: Status,
    /// True while a request is in flight; the UI disables actions.
    pub busy: bool,
    /// Send every edit to the keyboard straight away (not saved).
    pub live_preview: bool,
    /// Edits not yet sent to the keyboard.
    pub pending: bool,
    /// Battery state and settings from the last power read.
    pub power: Option<PowerStatus>,
    /// Power settings being edited.
    pub power_draft: PowerSettings,
    /// Why the last power read or apply failed.
    pub power_error: Option<String>,
    /// Touch bar mode last sent. The keyboard cannot report it, so this is
    /// only what this app sent (the default is the battery gauge).
    pub touch_bar: TouchBarDisplay,
    /// Per-key colours being painted. Not stored on the keyboard.
    pub key_map: ColorMap,
    /// Colour used by painting and Fill.
    pub paint_color: Rgb,
    /// Painted changes not yet sent to the keyboard.
    pub keys_dirty: bool,
    /// Send every painted change straight away.
    pub keys_auto_apply: bool,
    /// Path used by the Load and Save buttons.
    pub keys_path: String,
    /// The keyboard was found in per-key mode: re-send `key_map` once idle.
    keys_reapply: bool,
    /// A power read should be requested once the worker is idle.
    power_wanted: bool,
    /// Whether the effect selection was loaded from the keyboard.
    synced: bool,
    /// A background profile poll has not been answered yet.
    polling: bool,
    /// When the last poll was requested.
    last_poll: Option<Instant>,
}

impl AppState {
    /// A fresh state with the painter's defaults (red paint, default file name).
    pub fn new() -> Self {
        Self {
            paint_color: Rgb::RED,
            keys_path: "falchion-keys.txt".into(),
            ..Self::default()
        }
    }

    /// Records whether the worker accepted a request.
    pub fn on_sent(&mut self, accepted: bool) {
        if accepted {
            self.busy = true;
            self.status = Status::Info("Working…".into());
        } else {
            let msg = "Device worker stopped; restart the app.";
            self.status = Status::Error(msg.into());
        }
    }

    /// Applies a worker response.
    pub fn on_response(&mut self, response: Response) {
        if let Response::Polled(result) = response {
            // Background poll: it never touched `busy` and stays quiet on errors.
            self.polling = false;
            if let Ok(status) = result {
                self.profile_seen(status, false);
            }
            return;
        }
        self.busy = false;
        match response {
            Response::Polled(_) => unreachable!("handled above"),
            Response::KeysApplied { count, result } => match result {
                Ok(()) => {
                    let msg =
                        format!("{count} key colors applied (the keyboard does not store them).");
                    self.status = Status::Info(msg);
                }
                Err(err) => {
                    self.keys_dirty = true;
                    // Retrying every frame would hammer a keyboard that is asleep.
                    let note = if std::mem::take(&mut self.keys_auto_apply) {
                        " Auto-apply turned off."
                    } else {
                        ""
                    };
                    self.status = Status::Error(format!("Key colors failed: {err}.{note}"));
                }
            },
            Response::TouchBarSet { mode, result } => match result {
                Ok(()) => {
                    self.touch_bar = mode;
                    self.status = Status::Info(format!("Touch bar: {mode}."));
                }
                Err(err) => self.status = Status::Error(format!("Touch bar failed: {err}")),
            },
            Response::Power(result) => self.power_loaded(result, false),
            Response::PowerApplied(result) => self.power_loaded(result, true),
            Response::ProfileSelected { result } => match result {
                Ok(status) => self.profile_seen(status, true),
                Err(err) => self.status = Status::Error(err.to_string()),
            },
            Response::Devices { devices, status } => self.devices_loaded(devices, status),
            Response::Applied { result, save } => self.applied(result, save),
        }
    }

    fn devices_loaded(
        &mut self,
        devices: Result<Vec<DeviceInfo>>,
        status: Option<Result<DeviceStatus>>,
    ) {
        match devices {
            Ok(devices) => {
                self.status = match devices.len() {
                    0 => Status::Error("No ROG Falchion keyboards found.".into()),
                    n => Status::Info(format!("Found {n} keyboard(s).")),
                };
                self.devices = devices;
            }
            Err(err) => {
                self.devices.clear();
                self.status = Status::Error(err.to_string());
            }
        }
        self.keyboard = match status {
            Some(Ok(status)) => Some(status),
            Some(Err(err)) => {
                let msg = format!("Found a keyboard, but could not read it: {err}");
                self.status = Status::Error(msg);
                None
            }
            None => None,
        };
        // Show the keyboard's current effect once, unless the user started editing.
        let awake = self.keyboard.as_ref().filter(|k| k.firmware.is_some());
        self.power_wanted = awake.is_some();
        // Per-key colours vanish on a power cycle: put ours back once.
        let in_direct_mode = awake.is_some_and(|k| k.effect_code == DIRECT_EFFECT_CODE);
        self.keys_reapply = in_direct_mode && !self.key_map.is_empty();
        let effect = awake.and_then(DeviceStatus::effect);
        if let Some(effect) = effect.filter(|_| !self.synced && !self.pending) {
            self.settings = self.settings.with_effect(effect);
            self.synced = true;
        }
    }

    /// Takes a status read after selecting a profile or polling. When the
    /// profile changed (or `selected`), resyncs the effect, because the
    /// keyboard loaded that profile's lighting and dropped unsaved edits.
    fn profile_seen(&mut self, status: DeviceStatus, selected: bool) {
        if status.firmware.is_none() {
            return; // Asleep or no keyboard behind the dongle: profile is meaningless.
        }
        let previous = self.keyboard.as_ref().map(|k| k.profile);
        let changed = previous != Some(status.profile);
        let effect = status.effect();
        self.keyboard = Some(status.clone());
        if !(changed || selected) {
            return;
        }
        if let Some(effect) = effect {
            self.settings = self.settings.with_effect(effect);
            self.pending = false;
        }
        self.status = Status::Info(format!("Profile {} active", status.profile));
    }

    fn power_loaded(&mut self, result: Result<PowerStatus>, applied: bool) {
        match result {
            Ok(status) => {
                if applied || !self.power_dirty() {
                    self.power_draft = status.settings;
                }
                self.power = Some(status);
                self.power_error = None;
                if applied {
                    self.status = Status::Info("Power settings applied.".into());
                }
            }
            Err(err) => {
                self.power_error = Some(err.to_string());
                if applied {
                    self.status = Status::Error(format!("Power settings failed: {err}"));
                }
            }
        }
    }

    /// Whether the draft differs from what the keyboard last reported.
    pub fn power_dirty(&self) -> bool {
        self.power
            .as_ref()
            .is_some_and(|p| p.settings != self.power_draft)
    }

    /// A request to read power state: only once, after a refresh found an
    /// awake keyboard, and never while another request is in flight.
    pub fn take_power_request(&mut self) -> Option<Request> {
        if self.power_wanted && !self.busy && !self.devices.is_empty() {
            self.power_wanted = false;
            Some(Request::ReadPower)
        } else {
            None
        }
    }

    /// A request to apply the draft. `None` while busy, without a power
    /// reading, or when the draft already matches the keyboard.
    pub fn apply_power_request(&self) -> Option<Request> {
        (!self.busy && self.power_dirty()).then_some(Request::ApplyPower(self.power_draft))
    }

    /// Edits the sleep timeout draft.
    pub fn set_power_sleep(&mut self, sleep: SleepTimeout) {
        self.power_draft.sleep = sleep;
    }

    /// A request to set the touch bar mode. `None` while busy or without a
    /// keyboard. Re-sending the current mode is allowed, because the shown
    /// mode is only the last one sent and may be stale.
    pub fn set_touch_bar_request(&self, mode: TouchBarDisplay) -> Option<Request> {
        (!self.busy && !self.devices.is_empty()).then_some(Request::SetTouchBar(mode))
    }

    /// Colours a key with [`Self::paint_color`].
    pub fn paint_key(&mut self, id: LedId) {
        if self.key_map.get(id) != Some(self.paint_color) {
            self.key_map.set(id, self.paint_color);
            self.keys_dirty = true;
        }
    }

    /// Removes a key's colour (it goes dark when applied).
    pub fn erase_key(&mut self, id: LedId) {
        if self.key_map.clear(id) {
            self.keys_dirty = true;
        }
    }

    /// Colours every key with [`Self::paint_color`].
    pub fn fill_keys(&mut self) {
        self.key_map.fill(self.paint_color);
        self.keys_dirty = true;
    }

    /// Removes every key colour.
    pub fn clear_keys(&mut self) {
        if !self.key_map.is_empty() {
            self.key_map.clear_all();
            self.keys_dirty = true;
        }
    }

    /// The painted map as colour-map file text.
    pub fn export_keys(&self) -> String {
        self.key_map.to_text()
    }

    /// Replaces the map from colour-map file text. A malformed file is
    /// reported and leaves the current map untouched.
    pub fn import_keys(&mut self, text: &str) {
        match ColorMap::from_text(text) {
            Ok(map) => {
                self.status = Status::Info(format!("Loaded {} key colors.", map.len()));
                self.key_map = map;
                self.keys_dirty = true;
            }
            Err(err) => self.status = Status::Error(err.to_string()),
        }
    }

    /// Loads [`Self::keys_path`].
    pub fn load_keys_file(&mut self) {
        match std::fs::read_to_string(&self.keys_path) {
            Ok(text) => self.import_keys(&text),
            Err(err) => {
                let msg = format!("Could not read {}: {err}", self.keys_path);
                self.status = Status::Error(msg);
            }
        }
    }

    /// Saves the map to [`Self::keys_path`].
    pub fn save_keys_file(&mut self) {
        self.status = match std::fs::write(&self.keys_path, self.export_keys()) {
            Ok(()) => Status::Info(format!(
                "Saved {} key colors to {}.",
                self.key_map.len(),
                self.keys_path
            )),
            Err(err) => Status::Error(format!("Could not write {}: {err}", self.keys_path)),
        };
    }

    /// A request to send the painted map. `None` while busy or without a keyboard.
    pub fn apply_keys_request(&mut self) -> Option<Request> {
        if self.busy || self.devices.is_empty() {
            return None;
        }
        self.keys_dirty = false;
        Some(Request::ApplyKeys(self.key_map.clone()))
    }

    /// A request to re-send the map after a refresh found the keyboard in
    /// per-key mode, or with auto-apply on for unsent paint.
    pub fn take_keys_request(&mut self) -> Option<Request> {
        let wanted = self.keys_reapply || (self.keys_auto_apply && self.keys_dirty);
        if !wanted {
            return None;
        }
        let request = self.apply_keys_request()?;
        self.keys_reapply = false;
        Some(request)
    }

    /// Edits the power-saving draft.
    pub fn set_power_saving(&mut self, saving: PowerSaving) {
        self.power_draft.saving = saving;
    }

    /// Edits the low-battery threshold draft.
    pub fn set_power_low_battery(&mut self, threshold: LowBatteryThreshold) {
        self.power_draft.low_battery = threshold;
    }

    /// One-line battery summary, e.g. `Battery 40% (charging)`.
    pub fn battery_summary(&self) -> String {
        match &self.power {
            Some(p) if p.charging => format!("Battery {}% (charging)", p.battery_percent),
            Some(p) => format!("Battery {}%", p.battery_percent),
            None => "Battery unknown".into(),
        }
    }

    /// The profile the keyboard last reported, if it is awake.
    pub fn active_profile(&self) -> Option<u8> {
        let keyboard = self.keyboard.as_ref()?;
        keyboard.firmware.as_ref().map(|_| keyboard.profile)
    }

    /// A request to switch profile. `None` while busy, without an awake
    /// keyboard, for numbers outside 1-6, or when `n` is already active.
    pub fn select_profile_request(&self, n: u8) -> Option<Request> {
        let in_range = (1..=PROFILE_COUNT).contains(&n);
        let current = self.active_profile()?;
        (in_range && !self.busy && current != n).then_some(Request::SelectProfile(n))
    }

    /// Whether a profile poll is due at `now`: a keyboard is awake, nothing
    /// else is in flight and [`POLL_INTERVAL`] has passed since the last one.
    pub fn should_poll(&self, now: Instant) -> bool {
        let due = self
            .last_poll
            .is_none_or(|last| now.saturating_duration_since(last) >= POLL_INTERVAL);
        due && !self.busy && !self.polling && !self.devices.is_empty()
    }

    /// A poll request if one is due, recording that it was sent.
    pub fn poll_request(&mut self, now: Instant) -> Option<Request> {
        if !self.should_poll(now) {
            return None;
        }
        self.polling = true;
        self.last_poll = Some(now);
        Some(Request::PollProfile)
    }

    fn applied(&mut self, result: Result<()>, save: bool) {
        self.status = match result {
            Ok(()) if save => Status::Info("Lighting applied and saved to the keyboard.".into()),
            Ok(()) => Status::Info("Lighting applied (not saved yet).".into()),
            Err(err) => Status::Error(err.to_string()),
        };
    }

    /// One-line description of the connected keyboard.
    pub fn keyboard_summary(&self) -> String {
        let Some(device) = self.devices.first() else {
            return "No keyboard connected".into();
        };
        let mut text = format!("{} ({})", device.name, device.connection);
        if let Some(status) = &self.keyboard {
            match &status.firmware {
                Some(firmware) => {
                    text.push_str(&format!(" · firmware {firmware}"));
                    text.push_str(&format!(" · profile {}", status.profile));
                }
                None => text.push_str(" · keyboard asleep or off: press a key, then Refresh"),
            }
        }
        text
    }

    /// A request to apply the current settings, clearing [`Self::pending`].
    pub fn apply_request(&mut self, save: bool) -> Request {
        self.pending = false;
        Request::Apply {
            settings: self.settings.clone(),
            save,
        }
    }

    /// With live preview on, returns a request for unsent edits once the
    /// worker is idle.
    pub fn take_live_request(&mut self) -> Option<Request> {
        if self.live_preview && self.pending && !self.busy {
            Some(self.apply_request(false))
        } else {
            None
        }
    }

    fn edit(&mut self, change: impl FnOnce(&mut LightingSettings)) {
        let mut next = self.settings.clone();
        change(&mut next);
        match next.validate() {
            Ok(()) if next != self.settings => {
                self.settings = next;
                self.pending = true;
            }
            Ok(()) => {}
            Err(err) => self.status = Status::Error(err.to_string()),
        }
    }

    /// Switches effect, keeping the options it can use.
    pub fn select_effect(&mut self, effect: Effect) {
        let next = self.settings.with_effect(effect);
        self.edit(|s| *s = next);
    }

    /// Restores Armoury Crate's factory default (rainbow wave, 50%).
    pub fn reset_to_factory(&mut self) {
        self.edit(|s| *s = LightingSettings::factory_default());
    }

    /// Picks a color mode the effect supports.
    pub fn set_color_mode(&mut self, mode: ColorMode) {
        self.edit(|s| s.color_mode = mode);
    }

    /// Sets color `index` (as listed by [`Self::color_labels`]).
    pub fn set_color(&mut self, index: usize, color: Rgb) {
        self.edit(|s| {
            if let Some(slot) = s.colors.get_mut(index) {
                *slot = color;
            }
        });
    }

    /// Whether another gradient color can be added.
    pub fn can_add_color(&self) -> bool {
        self.gradient_bounds()
            .is_some_and(|(_, max)| self.settings.colors.len() < max)
    }

    /// Whether a gradient color can be removed.
    pub fn can_remove_color(&self) -> bool {
        self.gradient_bounds()
            .is_some_and(|(min, _)| self.settings.colors.len() > min)
    }

    fn gradient_bounds(&self) -> Option<(usize, usize)> {
        if self.settings.color_mode != ColorMode::Gradient {
            return None;
        }
        let range = self.settings.effect.gradient_len()?;
        Some((*range.start(), *range.end()))
    }

    /// Adds a gradient color, continuing the rainbow.
    pub fn add_color(&mut self) {
        if self.can_add_color() {
            let next = falchion_core::RAINBOW[self.settings.colors.len() % 7];
            self.edit(|s| s.colors.push(next));
        }
    }

    /// Removes the last gradient color.
    pub fn remove_color(&mut self) {
        if self.can_remove_color() {
            self.edit(|s| {
                s.colors.pop();
            });
        }
    }

    /// Sets or clears the background color.
    pub fn set_background(&mut self, background: Option<Rgb>) {
        self.edit(|s| s.background = background);
    }

    /// Sets the animation direction.
    pub fn set_direction(&mut self, direction: Direction) {
        self.edit(|s| s.direction = direction);
    }

    /// Sets thickness or density.
    pub fn set_thickness(&mut self, thickness: Thickness) {
        self.edit(|s| s.thickness = thickness);
    }

    /// Sets brightness; invalid values leave it unchanged and set an error.
    pub fn set_brightness(&mut self, value: u8) {
        match Brightness::new(value) {
            Ok(level) => self.edit(|s| s.brightness = level),
            Err(err) => self.status = Status::Error(err.to_string()),
        }
    }

    /// Sets speed; invalid values leave it unchanged and set an error.
    pub fn set_speed(&mut self, value: u8) {
        match Speed::new(value) {
            Ok(speed) => self.edit(|s| s.speed = speed),
            Err(err) => self.status = Status::Error(err.to_string()),
        }
    }

    /// Labels for the color pickers to show, one per editable color.
    pub fn color_labels(&self) -> Vec<String> {
        let settings = &self.settings;
        if settings.effect.color_modes().is_empty() {
            return Vec::new();
        }
        let count = settings.active_colors().len();
        match settings.color_mode {
            ColorMode::Single => vec!["Color".into()],
            ColorMode::Double => vec!["Color 1".into(), "Color 2".into()],
            ColorMode::Random => Vec::new(),
            ColorMode::Gradient if settings.effect == Effect::Quicksand => (1..=count)
                .map(|row| match row {
                    1 => "Row 1 (top)".to_string(),
                    _ => format!("Row {row}"),
                })
                .collect(),
            ColorMode::Gradient => (1..=count).map(|i| format!("Stop {i}")).collect(),
        }
    }

    /// Heading for the thickness control: "Density" for Starry night.
    pub fn thickness_heading(&self) -> &'static str {
        match self.settings.effect {
            Effect::StarryNight => "Density",
            _ => "Thickness",
        }
    }
}

/// Label for one thickness option, worded for the effect.
pub fn thickness_label(effect: Effect, thickness: Thickness) -> &'static str {
    match (effect, thickness) {
        (Effect::StarryNight, Thickness::Slim) => "Fewer stars",
        (Effect::StarryNight, Thickness::Normal) => "Normal",
        (Effect::StarryNight, Thickness::Thick) => "More stars",
        (_, Thickness::Slim) => "Slim",
        (_, Thickness::Normal) => "Normal",
        (_, Thickness::Thick) => "Thick",
    }
}

/// Label for a brightness level: `Off` or a percentage.
pub fn brightness_label(level: u8) -> String {
    match Brightness::new(level) {
        Ok(b) if b.value() == 0 => "Off".into(),
        Ok(b) => format!("{}%", b.percent()),
        Err(_) => "?".into(),
    }
}

/// Label for a speed level, e.g. `Normal`.
pub fn speed_label(level: u8) -> &'static str {
    Speed::new(level).map_or("?", Speed::label)
}

/// Arrow for a direction button.
pub fn direction_glyph(direction: Direction) -> &'static str {
    match direction {
        Direction::Right => "→",
        Direction::DownRight => "↘",
        Direction::Down => "↓",
        Direction::DownLeft => "↙",
        Direction::Left => "←",
        Direction::UpLeft => "↖",
        Direction::Up => "↑",
        Direction::UpRight => "↗",
        Direction::Out => "✳",
    }
}

/// Wave directions laid out as a 3 × 3 pad, by where the light moves to.
pub const DIRECTION_PAD: [[Direction; 3]; 3] = [
    [Direction::UpLeft, Direction::Up, Direction::UpRight],
    [Direction::Left, Direction::Out, Direction::Right],
    [Direction::DownLeft, Direction::Down, Direction::DownRight],
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::handle_request;
    use falchion_core::protocol::{Command as Wire, Report};
    use falchion_core::{ConnectionKind, Error, MockProvider, RAINBOW};

    fn status(effect: u8, firmware: bool) -> DeviceStatus {
        DeviceStatus {
            firmware: firmware.then(|| "13.61.31".to_string()),
            dongle_firmware: None,
            profile: 2,
            effect_code: effect,
        }
    }

    fn devices(effect: u8) -> Response {
        Response::Devices {
            devices: Ok(MockProvider::with_device().devices),
            status: Some(Ok(status(effect, true))),
        }
    }

    fn applied(result: Result<()>, save: bool) -> Response {
        Response::Applied { result, save }
    }

    fn state_with(effect: Effect) -> AppState {
        let mut state = AppState::default();
        state.select_effect(effect);
        state.pending = false;
        state
    }

    fn awake(profile: u8, effect: u8) -> DeviceStatus {
        DeviceStatus {
            profile,
            ..status(effect, true)
        }
    }

    fn state_with_keyboard(profile: u8) -> AppState {
        let mut state = AppState::default();
        state.on_response(Response::Devices {
            devices: Ok(MockProvider::with_device().devices),
            status: Some(Ok(awake(profile, Effect::Static.code()))),
        });
        state
    }

    fn power_status(sleep: SleepTimeout, charging: bool) -> PowerStatus {
        PowerStatus {
            settings: PowerSettings {
                sleep,
                ..PowerSettings::default()
            },
            battery_percent: 40,
            battery_level: 4,
            charging,
            voltage_mv: 3780,
        }
    }

    #[test]
    fn power_read_is_requested_once_after_refresh_when_idle() {
        let mut state = AppState::default();
        assert_eq!(state.take_power_request(), None, "nothing found yet");
        state.on_response(devices(4));
        state.busy = true;
        assert_eq!(state.take_power_request(), None, "busy");
        state.busy = false;
        assert_eq!(state.take_power_request(), Some(Request::ReadPower));
        assert_eq!(state.take_power_request(), None, "only once");
    }

    #[test]
    fn power_read_is_skipped_for_sleeping_or_missing_keyboards() {
        let mut state = AppState::default();
        state.on_response(Response::Devices {
            devices: Ok(MockProvider::with_device().devices),
            status: Some(Ok(status(4, false))),
        });
        assert_eq!(state.take_power_request(), None);
        state.on_response(Response::Devices {
            devices: Ok(vec![]),
            status: None,
        });
        assert_eq!(state.take_power_request(), None);
    }

    #[test]
    fn power_response_fills_status_and_draft() {
        let mut state = state_with_keyboard(1);
        state.busy = true;
        let loaded = power_status(SleepTimeout::Minutes10, true);
        state.on_response(Response::Power(Ok(loaded)));
        assert!(!state.busy);
        assert_eq!(state.power, Some(loaded));
        assert_eq!(state.power_draft.sleep, SleepTimeout::Minutes10);
        assert!(!state.power_dirty());
        assert_eq!(state.battery_summary(), "Battery 40% (charging)");
        assert_eq!(state.apply_power_request(), None, "nothing to apply");
    }

    #[test]
    fn power_edits_make_draft_dirty_and_apply_sends_it() {
        let mut state = state_with_keyboard(1);
        state.on_response(Response::Power(Ok(power_status(
            SleepTimeout::Minutes3,
            false,
        ))));
        assert_eq!(state.battery_summary(), "Battery 40%");
        state.set_power_sleep(SleepTimeout::Never);
        state.set_power_saving(PowerSaving::Dim);
        state.set_power_low_battery(LowBatteryThreshold::new(20).unwrap());
        assert!(state.power_dirty());
        let Some(Request::ApplyPower(settings)) = state.apply_power_request() else {
            panic!("expected apply");
        };
        assert_eq!(settings, state.power_draft);
        assert_eq!(settings.sleep, SleepTimeout::Never);
        state.busy = true;
        assert_eq!(state.apply_power_request(), None, "busy");
    }

    #[test]
    fn power_apply_without_reading_is_refused() {
        let mut state = AppState::default();
        state.set_power_sleep(SleepTimeout::Never);
        assert!(!state.power_dirty());
        assert_eq!(state.apply_power_request(), None);
        assert_eq!(state.battery_summary(), "Battery unknown");
    }

    #[test]
    fn background_read_keeps_unapplied_edits() {
        let mut state = state_with_keyboard(1);
        state.on_response(Response::Power(Ok(power_status(
            SleepTimeout::Minutes3,
            false,
        ))));
        state.set_power_sleep(SleepTimeout::Never);
        state.on_response(Response::Power(Ok(power_status(
            SleepTimeout::Minutes3,
            true,
        ))));
        assert_eq!(state.power_draft.sleep, SleepTimeout::Never);
        assert!(state.power.unwrap().charging);
    }

    #[test]
    fn power_applied_syncs_draft_and_reports() {
        let mut state = state_with_keyboard(1);
        state.on_response(Response::Power(Ok(power_status(
            SleepTimeout::Minutes3,
            false,
        ))));
        state.set_power_sleep(SleepTimeout::Never);
        let readback = power_status(SleepTimeout::Never, false);
        state.on_response(Response::PowerApplied(Ok(readback)));
        assert!(!state.power_dirty());
        assert_eq!(state.status, Status::Info("Power settings applied.".into()));
    }

    #[test]
    fn power_errors_are_shown_and_cleared() {
        let mut state = state_with_keyboard(1);
        state.on_response(Response::Power(Err(Error::Timeout)));
        assert!(state.power_error.as_deref().unwrap().contains("timed out"));
        assert_ne!(
            state.status,
            Status::Error("x".into()),
            "read errors are quiet"
        );
        assert!(!matches!(state.status, Status::Error(_)));
        state.on_response(Response::PowerApplied(Err(Error::Rejected("51 38".into()))));
        assert!(matches!(&state.status, Status::Error(m) if m.contains("51 38")));
        assert!(state.power_error.is_some());
        state.on_response(Response::Power(Ok(power_status(
            SleepTimeout::Minutes3,
            false,
        ))));
        assert_eq!(state.power_error, None);
    }

    #[test]
    fn select_request_gating() {
        let mut state = state_with_keyboard(2);
        assert_eq!(
            state.select_profile_request(3),
            Some(Request::SelectProfile(3))
        );
        assert_eq!(state.select_profile_request(2), None, "already active");
        assert_eq!(state.select_profile_request(0), None);
        assert_eq!(state.select_profile_request(7), None);
        state.busy = true;
        assert_eq!(state.select_profile_request(3), None);
        assert_eq!(AppState::default().select_profile_request(3), None);
        let asleep = Response::Devices {
            devices: Ok(MockProvider::with_device().devices),
            status: Some(Ok(status(0, false))),
        };
        let mut state = AppState::default();
        state.on_response(asleep);
        assert_eq!(state.active_profile(), None);
        assert_eq!(state.select_profile_request(3), None);
    }

    #[test]
    fn selecting_updates_profile_and_effect() {
        let mut state = state_with_keyboard(2);
        state.on_sent(true);
        state.pending = true;
        state.on_response(Response::ProfileSelected {
            result: Ok(awake(5, Effect::Ripple.code())),
        });
        assert!(!state.busy);
        assert_eq!(state.active_profile(), Some(5));
        assert_eq!(state.settings.effect, Effect::Ripple);
        assert!(!state.pending);
        assert_eq!(state.status, Status::Info("Profile 5 active".into()));
    }

    #[test]
    fn select_failure_keeps_profile_and_reports() {
        let mut state = state_with_keyboard(2);
        state.on_sent(true);
        state.on_response(Response::ProfileSelected {
            result: Err(Error::Rejected("51 00".into())),
        });
        assert!(!state.busy);
        assert_eq!(state.active_profile(), Some(2));
        assert!(matches!(state.status, Status::Error(_)));
    }

    #[test]
    fn poll_detects_hotkey_switch() {
        let mut state = state_with_keyboard(2);
        state.status = Status::Idle;
        state.on_response(Response::Polled(Ok(awake(4, Effect::Wave.code()))));
        assert_eq!(state.active_profile(), Some(4));
        assert_eq!(state.settings.effect, Effect::Wave);
        assert_eq!(state.status, Status::Info("Profile 4 active".into()));
    }

    #[test]
    fn poll_without_change_is_silent() {
        let mut state = state_with_keyboard(2);
        state.status = Status::Idle;
        state.settings = state.settings.with_effect(Effect::Wave);
        state.pending = true;
        state.on_response(Response::Polled(Ok(awake(2, Effect::Static.code()))));
        assert_eq!(state.status, Status::Idle);
        assert_eq!(state.settings.effect, Effect::Wave, "edits are kept");
        assert!(state.pending);
    }

    #[test]
    fn poll_errors_and_sleeping_keyboard_leave_state_intact() {
        let mut state = state_with_keyboard(2);
        state.status = Status::Idle;
        state.on_response(Response::Polled(Err(Error::Timeout)));
        state.on_response(Response::Polled(Ok(status(Effect::Wave.code(), false))));
        assert_eq!(state.status, Status::Idle);
        assert_eq!(state.active_profile(), Some(2));
    }

    #[test]
    fn poll_response_does_not_clear_busy() {
        let mut state = state_with_keyboard(2);
        state.on_sent(true);
        state.on_response(Response::Polled(Ok(awake(2, 0))));
        assert!(state.busy, "an Apply is still in flight");
    }

    #[test]
    fn poll_timing_and_gating() {
        let t0 = Instant::now();
        let state = AppState::default();
        assert!(!state.should_poll(t0), "no keyboard");
        let mut state = state_with_keyboard(2);
        assert_eq!(state.poll_request(t0), Some(Request::PollProfile));
        let t1 = t0 + Duration::from_secs(3);
        assert!(!state.should_poll(t1), "previous poll unanswered");
        state.on_response(Response::Polled(Err(Error::Timeout)));
        assert!(!state.should_poll(t0 + Duration::from_secs(1)), "too soon");
        assert!(!state.should_poll(t0), "clock going backwards");
        assert!(state.should_poll(t1));
        state.busy = true;
        assert_eq!(state.poll_request(t1), None, "busy");
        state.busy = false;
        assert_eq!(state.poll_request(t1), Some(Request::PollProfile));
    }

    #[test]
    fn on_sent_marks_busy_or_reports_dead_worker() {
        let mut state = AppState::default();
        state.on_sent(true);
        assert!(state.busy);
        assert!(matches!(state.status, Status::Info(_)));

        let mut state = AppState::default();
        state.on_sent(false);
        assert!(!state.busy);
        assert!(matches!(state.status, Status::Error(_)));
    }

    #[test]
    fn refresh_finds_devices_and_selects_current_effect() {
        let provider = MockProvider::with_device();
        let info = [0, 0, 0x13, 0x61, 0x31, 0, 6, Effect::Ripple.code(), 2];
        provider
            .transport
            .queue_response(&Report::new(Wire::DeviceInfo, &info).unwrap());
        let mut state = AppState::default();
        state.on_sent(true);
        state.on_response(handle_request(&provider, crate::worker::Request::Refresh));
        assert!(!state.busy);
        assert_eq!(state.devices.len(), 1);
        assert_eq!(state.status, Status::Info("Found 1 keyboard(s).".into()));
        assert_eq!(state.settings.effect, Effect::Ripple);
        assert!(!state.pending, "loading is not an edit");
    }

    #[test]
    fn refresh_selects_effect_only_once_and_not_over_edits() {
        let mut state = AppState::default();
        state.on_response(devices(Effect::Static.code()));
        assert_eq!(state.settings.effect, Effect::Static);
        state.on_response(devices(Effect::Wave.code()));
        assert_eq!(state.settings.effect, Effect::Static, "already synced");

        let mut edited = AppState::default();
        edited.select_effect(Effect::Current);
        edited.on_response(devices(Effect::Static.code()));
        assert_eq!(edited.settings.effect, Effect::Current);
    }

    #[test]
    fn refresh_ignores_effect_when_dongle_has_no_keyboard() {
        let mut state = AppState::default();
        state.on_response(Response::Devices {
            devices: Ok(MockProvider::with_device().devices),
            status: Some(Ok(status(Effect::Static.code(), false))),
        });
        assert_eq!(state.settings, LightingSettings::factory_default());
    }

    #[test]
    fn refresh_ignores_unknown_effect() {
        let mut state = AppState::default();
        state.on_response(devices(15));
        assert_eq!(state.settings, LightingSettings::factory_default());
        assert!(state.keyboard.is_some());
    }

    #[test]
    fn refresh_without_devices_reports_error() {
        let mut state = AppState::default();
        state.on_response(handle_request(
            &MockProvider::default(),
            crate::worker::Request::Refresh,
        ));
        assert!(matches!(state.status, Status::Error(_)));
        assert_eq!(state.keyboard_summary(), "No keyboard connected");
    }

    #[test]
    fn refresh_failure_clears_devices() {
        let mut state = AppState::default();
        state.on_response(devices(0));
        state.on_response(Response::Devices {
            devices: Err(Error::Transport("hid".into())),
            status: None,
        });
        assert!(state.devices.is_empty());
        assert!(state.keyboard.is_none());
        assert!(matches!(&state.status, Status::Error(m) if m.contains("hid")));
    }

    #[test]
    fn status_read_failure_is_reported() {
        let mut state = AppState::default();
        state.on_response(Response::Devices {
            devices: Ok(MockProvider::with_device().devices),
            status: Some(Err(Error::Timeout)),
        });
        assert_eq!(state.devices.len(), 1);
        assert!(matches!(&state.status, Status::Error(m) if m.contains("could not read")));
    }

    #[test]
    fn keyboard_summary_shows_firmware_and_profile() {
        let mut state = AppState::default();
        state.on_response(devices(0));
        let summary = state.keyboard_summary();
        assert_eq!(
            summary,
            "ROG Falchion (wired) · firmware 13.61.31 · profile 2"
        );
        state.keyboard = Some(status(0, false));
        let asleep = state.keyboard_summary();
        assert!(
            asleep.contains("asleep") && !asleep.contains("profile"),
            "{asleep}"
        );
        state.keyboard = None;
        state.devices[0].connection = ConnectionKind::Wireless;
        assert_eq!(state.keyboard_summary(), "ROG Falchion (wireless)");
    }

    #[test]
    fn applied_messages() {
        let mut state = AppState::default();
        state.on_response(applied(Ok(()), false));
        assert!(matches!(&state.status, Status::Info(m) if m.contains("not saved")));
        state.on_response(applied(Ok(()), true));
        assert!(matches!(&state.status, Status::Info(m) if m.contains("saved to")));
        state.on_response(applied(Err(Error::DeviceNotFound), false));
        let expected = Status::Error(Error::DeviceNotFound.to_string());
        assert_eq!(state.status, expected);
    }

    #[test]
    fn edits_mark_pending_and_apply_clears_it() {
        let mut state = AppState::default();
        assert!(!state.pending);
        state.set_brightness(1);
        assert!(state.pending);
        let request = state.apply_request(true);
        assert!(!state.pending);
        let Request::Apply { settings, save } = request else {
            panic!("expected apply");
        };
        assert!(save);
        assert_eq!(settings.brightness.value(), 1);
    }

    #[test]
    fn no_op_edits_are_not_pending() {
        let mut state = AppState::default();
        state.set_brightness(state.settings.brightness.value());
        state.select_effect(state.settings.effect);
        assert!(!state.pending);
    }

    #[test]
    fn live_preview_sends_pending_edits_when_idle() {
        let mut state = AppState::default();
        state.set_speed(4);
        assert_eq!(state.take_live_request(), None, "live preview off");
        state.live_preview = true;
        state.busy = true;
        assert_eq!(state.take_live_request(), None, "worker busy");
        state.busy = false;
        assert!(matches!(
            state.take_live_request(),
            Some(Request::Apply { save: false, .. })
        ));
        assert_eq!(state.take_live_request(), None, "nothing pending");
    }

    #[test]
    fn setters_validate_range() {
        let mut state = AppState::default();
        state.set_brightness(1);
        state.set_speed(4);
        assert_eq!(state.settings.brightness.value(), 1);
        assert_eq!(state.settings.speed.value(), 4);
        assert_eq!(state.status, Status::Idle);

        state.set_brightness(99);
        assert_eq!(state.settings.brightness.value(), 1);
        assert!(matches!(state.status, Status::Error(_)));

        state.status = Status::Idle;
        state.set_speed(99);
        assert_eq!(state.settings.speed.value(), 4);
        assert!(matches!(state.status, Status::Error(_)));
    }

    #[test]
    fn invalid_edits_are_refused() {
        let mut state = state_with(Effect::Static);
        state.set_color_mode(ColorMode::Random);
        assert_eq!(state.settings.color_mode, ColorMode::Single);
        assert!(matches!(state.status, Status::Error(_)));
        state.set_background(Some(Rgb::BLUE));
        assert_eq!(state.settings.background, None);
        let mut quicksand = state_with(Effect::Quicksand);
        quicksand.set_direction(Direction::Left);
        assert_eq!(quicksand.settings.direction, Direction::Up);
        assert!(!quicksand.pending);
    }

    #[test]
    fn valid_option_edits_apply() {
        let mut state = state_with(Effect::StarryNight);
        state.set_color_mode(ColorMode::Double);
        state.set_color(1, Rgb::GREEN);
        state.set_background(Some(Rgb::BLUE));
        state.set_thickness(Thickness::Slim);
        assert_eq!(state.settings.colors[1], Rgb::GREEN);
        assert_eq!(state.settings.background, Some(Rgb::BLUE));
        assert_eq!(state.settings.thickness, Thickness::Slim);
        state.set_color(99, Rgb::GREEN);
        assert_eq!(state.status, Status::Idle, "out-of-range index is ignored");
        let mut wave = state_with(Effect::Wave);
        wave.set_direction(Direction::Out);
        assert_eq!(wave.settings.direction, Direction::Out);
    }

    #[test]
    fn gradient_colors_can_grow_and_shrink_within_limits() {
        let mut state = state_with(Effect::Wave);
        assert_eq!(state.settings.colors.len(), 7);
        assert!(!state.can_add_color());
        state.add_color();
        assert_eq!(state.settings.colors.len(), 7);
        for _ in 0..10 {
            state.remove_color();
        }
        assert_eq!(state.settings.colors.len(), 1);
        assert!(!state.can_remove_color());
        state.add_color();
        assert_eq!(state.settings.colors, RAINBOW[..2]);
    }

    #[test]
    fn non_gradient_colors_cannot_grow() {
        let quicksand = state_with(Effect::Quicksand);
        assert!(!quicksand.can_add_color() && !quicksand.can_remove_color());
        let mut single = state_with(Effect::Breathing);
        single.add_color();
        single.remove_color();
        assert!(!single.pending);
    }

    #[test]
    fn reset_restores_factory_default() {
        let mut state = state_with(Effect::Static);
        state.reset_to_factory();
        assert_eq!(state.settings, LightingSettings::factory_default());
        assert!(state.pending);
    }

    #[test]
    fn color_labels_follow_mode() {
        let mut state = state_with(Effect::Breathing);
        assert_eq!(state.color_labels(), ["Color"]);
        state.set_color_mode(ColorMode::Double);
        assert_eq!(state.color_labels(), ["Color 1", "Color 2"]);
        state.set_color_mode(ColorMode::Random);
        assert!(state.color_labels().is_empty());
        let wave = state_with(Effect::Wave);
        assert_eq!(wave.color_labels().len(), 7);
        assert_eq!(wave.color_labels()[6], "Stop 7");
        let quicksand = state_with(Effect::Quicksand);
        assert_eq!(quicksand.color_labels()[0], "Row 1 (top)");
        assert_eq!(quicksand.color_labels().len(), 6);
        assert!(state_with(Effect::ColorCycle).color_labels().is_empty());
    }

    #[test]
    fn touch_bar_defaults_to_battery_gauge_and_requests_need_an_idle_keyboard() {
        let state = AppState::default();
        assert_eq!(state.touch_bar, TouchBarDisplay::BatteryGauge);
        let full = TouchBarDisplay::FollowLighting;
        assert_eq!(state.set_touch_bar_request(full), None, "no keyboard");
        let mut state = state_with_keyboard(1);
        assert_eq!(
            state.set_touch_bar_request(full),
            Some(Request::SetTouchBar(full))
        );
        state.on_sent(true);
        assert_eq!(state.set_touch_bar_request(full), None, "busy");
    }

    #[test]
    fn touch_bar_updates_only_on_success() {
        let mut state = state_with_keyboard(1);
        let full = TouchBarDisplay::FollowLighting;
        state.on_response(Response::TouchBarSet {
            mode: full,
            result: Err(falchion_core::Error::Timeout),
        });
        assert_eq!(state.touch_bar, TouchBarDisplay::BatteryGauge);
        assert!(matches!(&state.status, Status::Error(m) if m.contains("Touch bar failed")));
        assert!(!state.busy);
        state.on_response(Response::TouchBarSet {
            mode: full,
            result: Ok(()),
        });
        assert_eq!(state.touch_bar, full);
        assert_eq!(
            state.status,
            Status::Info("Touch bar: follows lighting.".into())
        );
    }

    fn key(name: &str) -> LedId {
        falchion_core::Key::parse(name).unwrap().id
    }

    #[test]
    fn painting_and_erasing_mark_dirty_only_on_change() {
        let mut state = AppState {
            paint_color: Rgb::RED,
            ..AppState::default()
        };
        state.paint_key(key("w"));
        assert!(state.keys_dirty);
        assert_eq!(state.key_map.get(key("w")), Some(Rgb::RED));
        state.keys_dirty = false;
        state.paint_key(key("w"));
        assert!(!state.keys_dirty, "same colour is a no-op");
        state.erase_key(key("a"));
        assert!(!state.keys_dirty, "nothing to erase");
        state.erase_key(key("w"));
        assert!(state.keys_dirty && state.key_map.is_empty());
    }

    #[test]
    fn fill_and_clear() {
        let mut state = AppState {
            paint_color: Rgb::BLUE,
            ..AppState::default()
        };
        state.clear_keys();
        assert!(!state.keys_dirty, "clearing an empty map is a no-op");
        state.fill_keys();
        assert_eq!(state.key_map.len(), 68);
        state.keys_dirty = false;
        state.clear_keys();
        assert!(state.keys_dirty && state.key_map.is_empty());
    }

    #[test]
    fn import_replaces_the_map_and_bad_text_keeps_it() {
        let mut state = AppState::default();
        state.import_keys("w red\ns blue\n");
        assert_eq!(state.key_map.len(), 2);
        assert!(state.keys_dirty);
        assert_eq!(state.status, Status::Info("Loaded 2 key colors.".into()));
        state.keys_dirty = false;
        state.import_keys("w red\nnope red\n");
        assert_eq!(state.key_map.len(), 2, "previous map kept");
        assert!(!state.keys_dirty);
        assert!(matches!(&state.status, Status::Error(m) if m.contains("line 2")));
        assert_eq!(
            ColorMap::from_text(&state.export_keys()).unwrap(),
            state.key_map
        );
    }

    #[test]
    fn key_files_save_and_load_with_errors_reported() {
        let path = std::env::temp_dir().join(format!("falchion-gui-{}.txt", std::process::id()));
        let mut state = AppState {
            keys_path: path.display().to_string(),
            paint_color: Rgb::GREEN,
            ..AppState::default()
        };
        state.paint_key(key("esc"));
        state.save_keys_file();
        assert!(matches!(&state.status, Status::Info(m) if m.contains("Saved 1")));
        state.clear_keys();
        state.load_keys_file();
        assert_eq!(state.key_map.get(key("esc")), Some(Rgb::GREEN));
        std::fs::remove_file(&path).unwrap();
        state.load_keys_file();
        assert!(matches!(&state.status, Status::Error(m) if m.contains("Could not read")));
        state.keys_path = path.join("no").join("such").display().to_string();
        state.save_keys_file();
        assert!(matches!(&state.status, Status::Error(m) if m.contains("Could not write")));
    }

    #[test]
    fn apply_keys_request_is_gated_and_clears_dirty() {
        let mut state = AppState::default();
        state.fill_keys();
        assert_eq!(state.apply_keys_request(), None, "no keyboard");
        state.on_response(devices(Effect::Wave.code()));
        state.busy = true;
        assert_eq!(state.apply_keys_request(), None, "busy");
        state.busy = false;
        let request = state.apply_keys_request().unwrap();
        assert!(matches!(&request, Request::ApplyKeys(m) if m.len() == 68));
        assert!(!state.keys_dirty);
    }

    #[test]
    fn auto_apply_sends_unsent_paint_only_when_enabled() {
        let mut state = AppState::new();
        state.on_response(devices(Effect::Wave.code()));
        state.paint_key(key("w"));
        assert_eq!(state.take_keys_request(), None, "auto-apply off");
        state.keys_auto_apply = true;
        assert!(state.take_keys_request().is_some());
        assert_eq!(state.take_keys_request(), None, "nothing new to send");
    }

    #[test]
    fn reconnect_in_direct_mode_reapplies_a_non_empty_map() {
        let mut state = AppState::new();
        state.paint_key(key("w"));
        state.keys_dirty = false;
        state.on_response(devices(15));
        let request = state.take_keys_request().unwrap();
        assert!(matches!(request, Request::ApplyKeys(m) if m.len() == 1));
        assert_eq!(state.take_keys_request(), None, "only once");
    }

    #[test]
    fn no_reapply_for_empty_map_other_effects_or_sleeping_keyboard() {
        let mut state = AppState::new();
        state.on_response(devices(15));
        assert_eq!(state.take_keys_request(), None, "empty map");
        state.paint_key(key("w"));
        state.keys_dirty = false;
        state.on_response(devices(Effect::Wave.code()));
        assert_eq!(state.take_keys_request(), None, "built-in effect");
        state.on_response(Response::Devices {
            devices: Ok(MockProvider::with_device().devices),
            status: Some(Ok(status(15, false))),
        });
        assert_eq!(state.take_keys_request(), None, "asleep");
        state.on_response(devices(15));
        state.busy = true;
        assert_eq!(state.take_keys_request(), None, "busy keeps it queued");
        state.busy = false;
        assert!(state.take_keys_request().is_some());
    }

    #[test]
    fn keys_applied_reports_success_and_failure() {
        let mut state = AppState {
            busy: true,
            ..AppState::new()
        };
        state.on_response(Response::KeysApplied {
            count: 3,
            result: Ok(()),
        });
        assert!(!state.busy);
        assert!(matches!(&state.status, Status::Info(m) if m.contains("3 key colors")));
        state.on_response(Response::KeysApplied {
            count: 3,
            result: Err(Error::Timeout),
        });
        assert!(state.keys_dirty, "failed send stays unsent");
        assert!(matches!(&state.status, Status::Error(m) if m.contains("Key colors failed")));
    }

    #[test]
    fn failed_auto_apply_turns_itself_off_instead_of_retrying() {
        let mut state = AppState::default();
        state.on_response(devices(15));
        state.keys_auto_apply = true;
        state.fill_keys();
        assert!(state.take_keys_request().is_some());
        state.on_response(Response::KeysApplied {
            count: 68,
            result: Err(Error::Timeout),
        });
        assert!(!state.keys_auto_apply);
        assert!(matches!(&state.status, Status::Error(m) if m.contains("Auto-apply turned off")));
        assert_eq!(state.take_keys_request(), None, "no retry loop");
    }

    #[test]
    fn keys_request_round_trips_through_the_worker() {
        let provider = MockProvider::with_device();
        let mut state = AppState::default();
        state.on_response(devices(15));
        state.paint_color = Rgb::WHITE;
        state.fill_keys();
        let request = state.apply_keys_request().unwrap();
        state.on_response(handle_request(&provider, request));
        assert!(matches!(&state.status, Status::Info(m) if m.contains("68 key colors")));
    }

    #[test]
    fn labels_for_thickness_brightness_and_speed() {
        assert_eq!(
            state_with(Effect::StarryNight).thickness_heading(),
            "Density"
        );
        assert_eq!(state_with(Effect::Wave).thickness_heading(), "Thickness");
        assert_eq!(
            thickness_label(Effect::StarryNight, Thickness::Thick),
            "More stars"
        );
        assert_eq!(thickness_label(Effect::Wave, Thickness::Slim), "Slim");
        assert_eq!(brightness_label(0), "Off");
        assert_eq!(brightness_label(3), "75%");
        assert_eq!(brightness_label(9), "?");
        assert_eq!(speed_label(4), "Fastest");
        assert_eq!(speed_label(9), "?");
    }

    #[test]
    fn direction_pad_covers_every_direction_once() {
        let mut seen: Vec<Direction> = DIRECTION_PAD.iter().flatten().copied().collect();
        seen.sort_by_key(|d| d.code());
        assert_eq!(seen, Direction::ALL);
        for direction in Direction::ALL {
            assert!(!direction_glyph(direction).is_empty());
        }
        assert_eq!(direction_glyph(Direction::Up), "↑");
    }
}
