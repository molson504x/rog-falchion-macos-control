//! Hardware-independent logic for controlling the ASUS ROG Falchion.
//!
//! This crate has no I/O. Front ends (CLI, GUI) talk to a [`DeviceProvider`],
//! which hands out [`Transport`]s; [`Keyboard`] turns high-level operations into
//! [`Report`]s. The `falchion-hid` crate supplies the real hardware provider and
//! [`mock`] supplies test doubles.

pub mod color;
pub mod colormap;
pub mod device;
pub mod error;
pub mod keyboard;
pub mod keymap;
pub mod lighting;
pub mod mock;
pub mod power;
pub mod protocol;
pub mod touchbar;
pub mod transport;

pub use color::Rgb;
pub use colormap::ColorMap;
pub use device::{ConnectionKind, DeviceInfo, KnownDevice};
pub use error::{Error, Result};
pub use keyboard::Keyboard;
pub use keymap::{Key, LedId, KEYS, LAYOUT};
pub use lighting::{
    Brightness, ColorMode, Direction, Effect, LightingSettings, Speed, Thickness, RAINBOW,
};
pub use mock::{MockProvider, MockTransport};
pub use power::{
    parse_power_info, LowBatteryThreshold, PowerSaving, PowerSettings, PowerStatus, SleepTimeout,
};
pub use protocol::{DeviceStatus, RawReport, Report, PROFILE_COUNT, REPORT_LEN};
pub use touchbar::TouchBarDisplay;
pub use transport::{DeviceProvider, Transport};
