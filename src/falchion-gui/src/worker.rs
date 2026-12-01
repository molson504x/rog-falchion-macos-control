//! Runs all device I/O on a background thread.
//!
//! **Never call a `DeviceProvider` on the GUI thread.** On macOS, hidapi pumps
//! the calling thread's run loop while enumerating devices. On the main thread
//! that re-enters winit's event handler, which panics inside a C callback and
//! aborts the process.

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use falchion_core::{
    ColorMap, DeviceInfo, DeviceProvider, DeviceStatus, Keyboard, LightingSettings, PowerSettings,
    PowerStatus, Result, TouchBarDisplay,
};

/// Work the GUI asks the worker to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Re-scan for keyboards and read the first one's status.
    Refresh,
    /// Apply lighting to the first keyboard, optionally saving it.
    Apply {
        /// Settings to send.
        settings: LightingSettings,
        /// Whether to persist to the onboard profile.
        save: bool,
    },
    /// Switch the first keyboard to onboard profile 1-6.
    SelectProfile(u8),
    /// Re-read the first keyboard's status to notice hotkey profile switches.
    PollProfile,
    /// Read battery state and power settings.
    ReadPower,
    /// Apply power settings, then read them back.
    ApplyPower(PowerSettings),
    /// Set the touch bar display mode.
    SetTouchBar(TouchBarDisplay),
    /// Enter per-key mode and colour the keys in the map (not stored on the keyboard).
    ApplyKeys(ColorMap),
}

/// Result of a [`Request`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Response {
    /// Outcome of [`Request::Refresh`].
    Devices {
        /// Keyboards found.
        devices: Result<Vec<DeviceInfo>>,
        /// Status of the first keyboard; `None` when none was found.
        status: Option<Result<DeviceStatus>>,
    },
    /// Outcome of [`Request::Apply`].
    Applied {
        /// Whether it succeeded.
        result: Result<()>,
        /// Echo of the request's `save` flag.
        save: bool,
    },
    /// Outcome of [`Request::SelectProfile`]: the status after switching.
    ProfileSelected {
        /// The new status, or why the switch failed.
        result: Result<DeviceStatus>,
    },
    /// Outcome of [`Request::PollProfile`].
    Polled(Result<DeviceStatus>),
    /// Outcome of [`Request::ReadPower`].
    Power(Result<PowerStatus>),
    /// Outcome of [`Request::ApplyPower`]: the status read back afterwards.
    PowerApplied(Result<PowerStatus>),
    /// Outcome of [`Request::SetTouchBar`].
    TouchBarSet {
        /// The mode that was sent.
        mode: TouchBarDisplay,
        /// Whether the keyboard accepted it.
        result: Result<()>,
    },
    /// Outcome of [`Request::ApplyKeys`], with how many keys were coloured.
    KeysApplied {
        /// How many keys the map coloured.
        count: usize,
        /// Whether the keyboard accepted it.
        result: Result<()>,
    },
}

/// Executes one request against `provider`. Runs on the worker thread.
pub fn handle_request<P: DeviceProvider>(provider: &P, request: Request) -> Response {
    match request {
        Request::Refresh => {
            let devices = provider.list();
            let found = matches!(&devices, Ok(list) if !list.is_empty());
            let status = found.then(|| read_status(provider));
            Response::Devices { devices, status }
        }
        Request::Apply { settings, save } => {
            let result = apply(provider, &settings, save);
            Response::Applied { result, save }
        }
        Request::SelectProfile(n) => Response::ProfileSelected {
            result: select_profile(provider, n),
        },
        Request::PollProfile => Response::Polled(read_status(provider)),
        Request::ReadPower => Response::Power(read_power(provider)),
        Request::ApplyPower(settings) => Response::PowerApplied(apply_power(provider, &settings)),
        Request::ApplyKeys(map) => Response::KeysApplied {
            count: map.len(),
            result: apply_keys(provider, &map),
        },
        Request::SetTouchBar(mode) => Response::TouchBarSet {
            mode,
            result: set_touch_bar(provider, mode),
        },
    }
}

fn apply_keys<P: DeviceProvider>(provider: &P, map: &ColorMap) -> Result<()> {
    let (_, transport) = provider.open_first()?;
    Keyboard::new(transport).apply_colors(map)
}

fn set_touch_bar<P: DeviceProvider>(provider: &P, mode: TouchBarDisplay) -> Result<()> {
    let (_, transport) = provider.open_first()?;
    Keyboard::new(transport).set_touch_bar_display(mode)
}

fn read_power<P: DeviceProvider>(provider: &P) -> Result<PowerStatus> {
    let (_, transport) = provider.open_first()?;
    Keyboard::new(transport).power_status()
}

fn apply_power<P: DeviceProvider>(provider: &P, settings: &PowerSettings) -> Result<PowerStatus> {
    let (_, transport) = provider.open_first()?;
    let mut keyboard = Keyboard::new(transport);
    keyboard.apply_power(settings)?;
    keyboard.power_status()
}

fn read_status<P: DeviceProvider>(provider: &P) -> Result<DeviceStatus> {
    let (_, transport) = provider.open_first()?;
    Keyboard::new(transport).status()
}

fn select_profile<P: DeviceProvider>(provider: &P, n: u8) -> Result<DeviceStatus> {
    let (_, transport) = provider.open_first()?;
    Keyboard::new(transport).select_profile(n)
}

fn apply<P: DeviceProvider>(provider: &P, settings: &LightingSettings, save: bool) -> Result<()> {
    let (_, transport) = provider.open_first()?;
    let mut keyboard = Keyboard::new(transport);
    keyboard.apply_lighting(settings)?;
    if save {
        keyboard.save()?;
    }
    Ok(())
}

/// Handle to the background device thread. Dropping it stops the thread.
#[derive(Debug)]
pub struct Worker {
    requests: Sender<Request>,
    responses: Receiver<Response>,
}

impl Worker {
    /// Starts the worker thread.
    ///
    /// `make_provider` runs on the worker thread, so the provider does not
    /// need to be `Send`. `notify` is called after each response is queued,
    /// typically to request a GUI repaint.
    pub fn spawn<P, F, N>(make_provider: F, notify: N) -> Self
    where
        P: DeviceProvider,
        F: FnOnce() -> P + Send + 'static,
        N: Fn() + Send + 'static,
    {
        let (requests, request_rx) = mpsc::channel::<Request>();
        let (response_tx, responses) = mpsc::channel();
        thread::spawn(move || {
            let provider = make_provider();
            for request in request_rx {
                let response = handle_request(&provider, request);
                if response_tx.send(response).is_err() {
                    break;
                }
                notify();
            }
        });
        Self {
            requests,
            responses,
        }
    }

    /// Queues a request. Returns `false` if the worker has stopped.
    pub fn send(&self, request: Request) -> bool {
        self.requests.send(request).is_ok()
    }

    /// Returns a finished response without blocking, if one is ready.
    pub fn try_recv(&self) -> Option<Response> {
        self.responses.try_recv().ok()
    }

    /// Waits up to `timeout` for a response.
    pub fn recv_timeout(&self, timeout: Duration) -> Option<Response> {
        self.responses.recv_timeout(timeout).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use falchion_core::protocol::{Command as Wire, Report};
    use falchion_core::{Error, MockProvider};

    const WAIT: Duration = Duration::from_secs(5);

    fn apply_request(save: bool) -> Request {
        Request::Apply {
            settings: LightingSettings::default(),
            save,
        }
    }

    fn info_reply(effect: u8) -> Report {
        Report::new(Wire::DeviceInfo, &[0, 0, 0x13, 0x61, 0x31, 0, 6, effect, 3]).unwrap()
    }

    #[test]
    fn apply_keys_sends_effect_and_colors() {
        let provider = MockProvider::with_device();
        let mut map = ColorMap::new();
        map.fill(falchion_core::Rgb::RED);
        let response = handle_request(&provider, Request::ApplyKeys(map));
        let expected = Response::KeysApplied {
            count: 68,
            result: Ok(()),
        };
        assert_eq!(response, expected);
        let written = provider.transport.written();
        assert_eq!(written.len(), 6, "effect + 5 colour reports");
        assert_eq!(written[0][..3], [0x51, 0x2C, 0x0F]);
    }

    #[test]
    fn apply_keys_without_device_or_ack_fails() {
        let mut map = ColorMap::new();
        map.fill(falchion_core::Rgb::RED);
        let response = handle_request(&MockProvider::default(), Request::ApplyKeys(map.clone()));
        let Response::KeysApplied { count, result } = response else {
            panic!("unexpected {response:?}");
        };
        assert_eq!((count, result), (68, Err(Error::DeviceNotFound)));
        let provider = MockProvider {
            transport: falchion_core::MockTransport::new(),
            ..MockProvider::with_device()
        };
        let response = handle_request(&provider, Request::ApplyKeys(map));
        let expected = Response::KeysApplied {
            count: 68,
            result: Err(Error::Timeout),
        };
        assert_eq!(response, expected);
    }

    #[test]
    fn refresh_lists_devices_and_reads_status() {
        let provider = MockProvider::with_device();
        provider.transport.queue_response(&info_reply(4));
        let response = handle_request(&provider, Request::Refresh);
        let Response::Devices { devices, status } = response else {
            panic!("unexpected {response:?}");
        };
        assert_eq!(devices.unwrap().len(), 1);
        let status = status.unwrap().unwrap();
        assert_eq!((status.profile, status.effect_code), (3, 4));
    }

    #[test]
    fn refresh_reports_status_errors_separately() {
        let provider = MockProvider {
            transport: falchion_core::MockTransport::new(),
            ..MockProvider::with_device()
        };
        let response = handle_request(&provider, Request::Refresh);
        let expected = Response::Devices {
            devices: Ok(provider.devices.clone()),
            status: Some(Err(Error::Timeout)),
        };
        assert_eq!(response, expected);
    }

    #[test]
    fn refresh_skips_status_without_devices_or_on_error() {
        let response = handle_request(&MockProvider::default(), Request::Refresh);
        let expected = Response::Devices {
            devices: Ok(vec![]),
            status: None,
        };
        assert_eq!(response, expected);

        let provider = MockProvider {
            list_error: Some(Error::Timeout),
            ..MockProvider::default()
        };
        let response = handle_request(&provider, Request::Refresh);
        let expected = Response::Devices {
            devices: Err(Error::Timeout),
            status: None,
        };
        assert_eq!(response, expected);
    }

    #[test]
    fn select_profile_sends_command_and_returns_status() {
        let provider = MockProvider::with_device();
        provider.transport.queue_raw(
            Report::new(Wire::SelectProfile, &[0, 0, 2])
                .unwrap()
                .encode(),
        );
        provider.transport.queue_response(&info_reply(4));
        let response = handle_request(&provider, Request::SelectProfile(2));
        let Response::ProfileSelected { result } = response else {
            panic!("unexpected {response:?}");
        };
        assert_eq!(result.unwrap().profile, 3);
        assert_eq!(provider.transport.written()[0][..5], [0x51, 0, 0, 0, 2]);
    }

    #[test]
    fn select_profile_failures() {
        let response = handle_request(&MockProvider::default(), Request::SelectProfile(2));
        let expected = Response::ProfileSelected {
            result: Err(Error::DeviceNotFound),
        };
        assert_eq!(response, expected);

        let provider = MockProvider::with_device();
        let response = handle_request(&provider, Request::SelectProfile(9));
        let expected = Response::ProfileSelected {
            result: Err(Error::InvalidProfile(9)),
        };
        assert_eq!(response, expected);
        assert!(provider.transport.written().is_empty());

        let provider = MockProvider {
            transport: falchion_core::MockTransport::new(),
            ..MockProvider::with_device()
        };
        let mut rejection = [0u8; falchion_core::REPORT_LEN];
        rejection[..2].copy_from_slice(&[0xFF, 0xAA]);
        provider.transport.queue_raw(rejection);
        let response = handle_request(&provider, Request::SelectProfile(2));
        let expected = Response::ProfileSelected {
            result: Err(Error::Rejected("51 00".into())),
        };
        assert_eq!(response, expected);
    }

    #[test]
    fn poll_reads_status_only() {
        let provider = MockProvider::with_device();
        provider.transport.queue_response(&info_reply(4));
        let response = handle_request(&provider, Request::PollProfile);
        let Response::Polled(Ok(status)) = response else {
            panic!("unexpected {response:?}");
        };
        assert_eq!(status.profile, 3);
        let written = provider.transport.written();
        assert_eq!(written.len(), 1);
        assert_eq!(written[0][..2], Wire::DeviceInfo.bytes());
    }

    #[test]
    fn poll_failures() {
        let response = handle_request(&MockProvider::default(), Request::PollProfile);
        assert_eq!(response, Response::Polled(Err(Error::DeviceNotFound)));
        let provider = MockProvider {
            transport: falchion_core::MockTransport::new(),
            ..MockProvider::with_device()
        };
        let response = handle_request(&provider, Request::PollProfile);
        assert_eq!(response, Response::Polled(Err(Error::Timeout)));
    }

    fn power_raw(fill: &[(usize, u8)]) -> [u8; falchion_core::REPORT_LEN] {
        let mut raw = [0u8; falchion_core::REPORT_LEN];
        raw[..2].copy_from_slice(&Wire::PowerInfo.bytes());
        for &(at, value) in fill {
            raw[at] = value;
        }
        raw
    }

    fn silent_provider() -> MockProvider {
        MockProvider {
            transport: falchion_core::MockTransport::new(),
            ..MockProvider::with_device()
        }
    }

    #[test]
    fn read_power_returns_status() {
        let provider = silent_provider();
        provider
            .transport
            .queue_raw(power_raw(&[(6, 4), (10, 55), (8, 1)]));
        let response = handle_request(&provider, Request::ReadPower);
        let Response::Power(Ok(status)) = response else {
            panic!("unexpected {response:?}");
        };
        assert_eq!(status.battery_percent, 55);
        assert!(status.charging);
        assert_eq!(
            status.settings.sleep,
            falchion_core::SleepTimeout::Minutes10
        );
        assert_eq!(provider.transport.written().len(), 1);
    }

    #[test]
    fn read_power_failures() {
        let response = handle_request(&MockProvider::default(), Request::ReadPower);
        assert_eq!(response, Response::Power(Err(Error::DeviceNotFound)));
        let response = handle_request(&silent_provider(), Request::ReadPower);
        assert_eq!(response, Response::Power(Err(Error::Timeout)));
        let provider = silent_provider();
        provider.transport.queue_raw(power_raw(&[(7, 9)]));
        let response = handle_request(&provider, Request::ReadPower);
        assert!(matches!(
            response,
            Response::Power(Err(Error::MalformedReport(_)))
        ));
    }

    #[test]
    fn apply_power_writes_three_settings_and_reads_back() {
        let provider = MockProvider::with_device();
        let settings = PowerSettings {
            sleep: falchion_core::SleepTimeout::Never,
            saving: falchion_core::PowerSaving::Dim,
            low_battery: falchion_core::LowBatteryThreshold::new(20).unwrap(),
        };
        let response = handle_request(&provider, Request::ApplyPower(settings));
        assert!(
            matches!(response, Response::PowerApplied(Ok(_))),
            "{response:?}"
        );
        let commands: Vec<[u8; 2]> = provider
            .transport
            .written()
            .into_iter()
            .map(|raw| [raw[0], raw[1]])
            .collect();
        let expected = [
            Wire::SetSleepTimeout.bytes(),
            Wire::SetPowerSaving.bytes(),
            Wire::SetLowBattery.bytes(),
            Wire::PowerInfo.bytes(),
        ];
        assert_eq!(commands, expected);
    }

    #[test]
    fn set_touch_bar_sends_one_report() {
        let provider = MockProvider::with_device();
        let response = handle_request(
            &provider,
            Request::SetTouchBar(TouchBarDisplay::FollowLighting),
        );
        let expected = Response::TouchBarSet {
            mode: TouchBarDisplay::FollowLighting,
            result: Ok(()),
        };
        assert_eq!(response, expected);
        let written = provider.transport.written();
        assert_eq!(written.len(), 1);
        assert_eq!(written[0][..5], [0x51, 0x0A, 0, 0, 0]);
    }

    #[test]
    fn set_touch_bar_failures() {
        let request = Request::SetTouchBar(TouchBarDisplay::FollowLighting);
        let response = handle_request(&MockProvider::default(), request.clone());
        assert!(matches!(
            response,
            Response::TouchBarSet {
                result: Err(Error::DeviceNotFound),
                ..
            }
        ));
        let response = handle_request(&silent_provider(), request);
        assert!(matches!(
            response,
            Response::TouchBarSet {
                result: Err(Error::Timeout),
                ..
            }
        ));
    }

    #[test]
    fn apply_power_failures() {
        let request = Request::ApplyPower(PowerSettings::default());
        let response = handle_request(&MockProvider::default(), request.clone());
        assert_eq!(response, Response::PowerApplied(Err(Error::DeviceNotFound)));
        // Rejection of the first command stops everything.
        let provider = silent_provider();
        let mut rejection = [0u8; falchion_core::REPORT_LEN];
        rejection[..2].copy_from_slice(&[0xFF, 0xAA]);
        provider.transport.queue_raw(rejection);
        let response = handle_request(&provider, request);
        assert_eq!(
            response,
            Response::PowerApplied(Err(Error::Rejected("51 38".into())))
        );
        assert_eq!(provider.transport.written().len(), 1);
    }

    #[test]
    fn apply_writes_lighting_and_optionally_saves() {
        let provider = MockProvider::with_device();
        let response = handle_request(&provider, apply_request(false));
        let expected = Response::Applied {
            result: Ok(()),
            save: false,
        };
        assert_eq!(response, expected);
        let commands = |p: &MockProvider| -> Vec<[u8; 2]> {
            let written = p.transport.written().into_iter();
            written.map(|raw| [raw[0], raw[1]]).collect()
        };
        assert_eq!(commands(&provider), [Wire::SetEffect.bytes()]);

        handle_request(&provider, apply_request(true));
        let expected = [
            Wire::SetEffect.bytes(),
            Wire::SetEffect.bytes(),
            Wire::Save.bytes(),
        ];
        assert_eq!(commands(&provider), expected);
    }

    #[test]
    fn apply_without_device_fails() {
        let response = handle_request(&MockProvider::default(), apply_request(true));
        let expected = Response::Applied {
            result: Err(Error::DeviceNotFound),
            save: true,
        };
        assert_eq!(response, expected);
    }

    #[test]
    fn apply_reports_save_failure() {
        let provider = MockProvider::with_device();
        provider.transport.fail_writes_with(Error::Timeout);
        let response = handle_request(&provider, apply_request(true));
        assert!(matches!(response, Response::Applied { result: Err(_), .. }));
    }

    #[test]
    fn worker_runs_requests_off_thread_and_notifies() {
        let (notify_tx, notified) = mpsc::channel();
        let notify = move || {
            notify_tx.send(()).expect("notification receiver");
        };
        let worker = Worker::spawn(MockProvider::with_device, notify);
        assert!(worker.send(Request::Refresh));
        let response = worker.recv_timeout(WAIT).expect("response");
        assert!(matches!(response, Response::Devices { devices: Ok(_), .. }));
        notified.recv_timeout(WAIT).expect("notification");
        assert_eq!(notified.try_recv(), Err(mpsc::TryRecvError::Empty));
    }

    #[test]
    fn try_recv_is_empty_before_any_request() {
        let worker = Worker::spawn(MockProvider::default, || {});
        assert_eq!(worker.try_recv(), None);
    }

    #[test]
    fn try_recv_returns_finished_response() {
        let worker = Worker::spawn(MockProvider::default, || {});
        worker.send(apply_request(false));
        let mut response = None;
        for _ in 0..500 {
            response = worker.try_recv();
            if response.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(matches!(response, Some(Response::Applied { .. })));
    }

    #[test]
    fn send_fails_after_worker_thread_dies() {
        let worker = Worker::spawn(|| -> MockProvider { panic!("boom") }, || {});
        // The thread panics in make_provider, dropping its receiver.
        assert_eq!(worker.recv_timeout(WAIT), None);
        assert!(!worker.send(Request::Refresh));
    }
}
