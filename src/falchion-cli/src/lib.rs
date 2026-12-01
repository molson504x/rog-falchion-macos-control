//! Command-line interface for the ROG Falchion.
//!
//! [`run`] is generic over [`DeviceProvider`] so commands are unit-tested
//! against [`falchion_core::MockProvider`].

use std::io::Write;
use std::time::Duration;

use anyhow::Result;
use clap::{Args, Parser, Subcommand};
use falchion_core::{
    Brightness, ColorMap, ColorMode, DeviceProvider, DeviceStatus, Direction, Effect, Error, Key,
    Keyboard, LedId, LightingSettings, LowBatteryThreshold, PowerSaving, PowerStatus, RawReport,
    Rgb, SleepTimeout, Speed, Thickness, TouchBarDisplay, Transport, PROFILE_COUNT, REPORT_LEN,
};

pub mod hwtest;

/// Control the ASUS ROG Falchion keyboard.
#[derive(Debug, Parser)]
#[command(name = "falchion", version, about)]
pub struct Cli {
    /// The command to run.
    #[command(subcommand)]
    pub command: Command,
}

/// Available subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// List connected Falchion keyboards.
    List,
    /// Show firmware, active profile and active effect of the first keyboard.
    Info,
    /// List lighting effects and the options each one uses.
    Effects,
    /// Set the keyboard lighting, e.g. `falchion lighting -e wave -d left`.
    Lighting(LightingArgs),
    /// Show, select or watch the onboard profile (1-6), e.g. `falchion profile select 2`.
    Profile(ProfileArgs),
    /// Show or change the wireless power settings, e.g. `falchion power set --sleep 5`.
    Power(PowerArgs),
    /// Choose what the touch bar LED strip shows, e.g. `falchion touchbar lighting`.
    Touchbar(TouchbarArgs),
    /// Colour individual keys, e.g. `falchion keys set w=red a=red --fill black`.
    Keys(KeysArgs),
    /// Developer tool: send one raw 64-byte report and print the replies.
    ///
    /// Bytes are hex, e.g. `falchion raw 12 00`. Unspecified bytes are zero.
    /// Use with care: set commands change the keyboard's settings.
    Raw(RawArgs),
}

/// Arguments for `falchion keys`.
#[derive(Debug, Args)]
pub struct KeysArgs {
    /// What to do.
    #[command(subcommand)]
    pub action: KeysAction,
}

/// Actions of `falchion keys`.
#[derive(Debug, Subcommand)]
pub enum KeysAction {
    /// List key names and their LED IDs.
    List,
    /// Colour keys. Keys you do not name go dark unless `--fill` is given.
    /// Colours are not stored on the keyboard: re-apply after a power cycle.
    Set(KeysSetArgs),
    /// Apply a colour map file (see `falchion keys save`; format in the user guide).
    Apply {
        /// Path of the colour map file.
        file: std::path::PathBuf,
    },
    /// Write a colour map file without touching the keyboard.
    Save {
        /// Path to write.
        file: std::path::PathBuf,
        /// What to save.
        #[command(flatten)]
        colors: KeysSetArgs,
    },
    /// Turn every key off (direct mode, all black).
    Clear,
}

/// The colours given on the command line: `KEY=COLOR...` and/or `--fill`.
#[derive(Debug, Args)]
pub struct KeysSetArgs {
    /// Key colours as `KEY=COLOR`, e.g. `w=red esc=#ff8800` (see `falchion keys list`).
    #[arg(value_parser = parse_assignment, required_unless_present = "fill")]
    pub assignments: Vec<(LedId, Rgb)>,
    /// Colour every key first; `KEY=COLOR` entries then override it.
    #[arg(long)]
    pub fill: Option<Rgb>,
}

impl KeysSetArgs {
    /// The colour map these arguments describe.
    pub fn to_map(&self) -> ColorMap {
        let mut map = ColorMap::new();
        if let Some(fill) = self.fill {
            map.fill(fill);
        }
        for (id, color) in &self.assignments {
            map.set(*id, *color);
        }
        map
    }
}

/// Parses `KEY=COLOR`. The key may itself be `=`, so the split is on the last `=`.
pub fn parse_assignment(text: &str) -> std::result::Result<(LedId, Rgb), String> {
    let (key, color) = text
        .rsplit_once('=')
        .ok_or_else(|| format!("'{text}': expected KEY=COLOR, e.g. w=red"))?;
    let key = Key::parse(key).map_err(|e| e.to_string())?;
    let color: Rgb = color.parse().map_err(|e: Error| e.to_string())?;
    Ok((key.id, color))
}

/// Arguments for `falchion profile`.
#[derive(Debug, Args)]
pub struct ProfileArgs {
    /// What to do; defaults to `show`.
    #[command(subcommand)]
    pub action: Option<ProfileAction>,
}

/// Actions of `falchion profile`.
#[derive(Debug, Subcommand)]
pub enum ProfileAction {
    /// Print the active profile.
    Show,
    /// Switch to a profile. Unsaved live lighting changes are lost.
    Select {
        /// Profile number: 1-5, or 6 for the default profile.
        #[arg(value_parser = clap::value_parser!(u8).range(1..=PROFILE_COUNT as i64))]
        profile: u8,
    },
    /// Print a line whenever the profile changes (e.g. Fn+A/S/D/F/G). Ctrl-C stops.
    Watch {
        /// Time between checks, in milliseconds.
        #[arg(long, default_value_t = 500, value_parser = clap::value_parser!(u64).range(50..))]
        interval_ms: u64,
    },
}

/// Arguments for `falchion power`.
#[derive(Debug, Args)]
pub struct PowerArgs {
    /// What to do; defaults to `show`.
    #[command(subcommand)]
    pub action: Option<PowerAction>,
}

/// Actions of `falchion power`.
#[derive(Debug, Subcommand)]
pub enum PowerAction {
    /// Print battery state and the power settings.
    Show,
    /// Change power settings; options you leave out stay as they are.
    Set(PowerSetArgs),
}

/// Options of `falchion power set`. At least one is required.
#[derive(Debug, Args)]
pub struct PowerSetArgs {
    /// Idle time before the lights go off: 1, 2, 3, 5, 10 (minutes) or never.
    #[arg(long, required_unless_present_any = ["saving", "low_battery"])]
    pub sleep: Option<SleepTimeout>,
    /// Lights below the low-battery threshold: off, lights-off or dim.
    #[arg(long)]
    pub saving: Option<PowerSaving>,
    /// Battery level that triggers the alert: never, 10, 20, 30, 40 or 50 (%).
    #[arg(long)]
    pub low_battery: Option<LowBatteryThreshold>,
}

/// Arguments for `falchion touchbar`.
#[derive(Debug, Args)]
pub struct TouchbarArgs {
    /// `battery` (battery gauge, the default) or `lighting` (follow the lighting effect).
    pub mode: TouchBarDisplay,
    /// Also save to the active profile (experimental: persistence is untested).
    #[arg(long)]
    pub save: bool,
}

/// Arguments for `falchion raw`.
#[derive(Debug, Args)]
pub struct RawArgs {
    /// Report bytes in hex ("12 00", "0x12 0x00" or "1200").
    #[arg(required = true, num_args = 1..)]
    pub bytes: Vec<String>,
    /// How long to wait for each reply, in milliseconds.
    #[arg(long, default_value_t = 300)]
    pub timeout: i32,
    /// Stop after this many replies.
    #[arg(long, default_value_t = 4)]
    pub max_replies: usize,
}

/// Parses hex tokens into report bytes.
///
/// Each token may hold several bytes ("512c", "51 2c") and may use a `0x`
/// prefix or `:`/`-`/whitespace separators. Fails on invalid hex, an odd digit count, no bytes, or
/// more than [`REPORT_LEN`] bytes.
pub fn parse_hex_bytes(tokens: &[String]) -> std::result::Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    for token in tokens {
        let digits: String = token
            .split(|c: char| c == ':' || c == '-' || c.is_whitespace())
            .map(|part| part.trim_start_matches("0x").trim_start_matches("0X"))
            .collect();
        if !digits.len().is_multiple_of(2) {
            return Err(format!("odd number of hex digits in {token:?}"));
        }
        for pair in digits.as_bytes().chunks(2) {
            let pair = std::str::from_utf8(pair).map_err(|e| e.to_string())?;
            let byte = u8::from_str_radix(pair, 16);
            bytes.push(byte.map_err(|_| format!("invalid hex {pair:?} in {token:?}"))?);
        }
    }
    if bytes.is_empty() {
        return Err("no bytes given".into());
    }
    if bytes.len() > REPORT_LEN {
        let len = bytes.len();
        return Err(format!("{len} bytes given, a report holds {REPORT_LEN}"));
    }
    Ok(bytes)
}

/// Formats a report as hex, dropping trailing zeros (at least 8 bytes shown).
pub fn format_hex(report: &[u8]) -> String {
    let last = report.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    let shown = &report[..last.max(8).min(report.len())];
    let mut text: Vec<String> = shown.iter().map(|b| format!("{b:02X}")).collect();
    if shown.len() < report.len() {
        text.push("…".into());
    }
    text.join(" ")
}

/// Arguments for `falchion lighting`.
#[derive(Debug, Args)]
pub struct LightingArgs {
    /// Effect: static, breathing, color-cycle, reactive, wave, ripple,
    /// starry-night, quicksand, current, rain-drop (see `falchion effects`).
    #[arg(long, short, default_value = "static")]
    pub effect: Effect,
    /// Color as hex ("#ff8800") or a name ("red"). Repeat for two colors or a
    /// gradient: `-c red -c blue`. Quicksand takes six, one per row (top first).
    #[arg(long = "color", short)]
    pub colors: Vec<Rgb>,
    /// How colors are chosen: single, double, random or gradient. Defaults to
    /// double when two colors are given, otherwise the effect's first mode.
    #[arg(long, short = 'm')]
    pub color_mode: Option<ColorMode>,
    /// Background color for unlit keys (starry-night, current, rain-drop).
    #[arg(long, short)]
    pub background: Option<Rgb>,
    /// Brightness from 0 (off) to 4 (100%), in 25% steps.
    #[arg(long, default_value_t = Brightness::MAX)]
    pub brightness: u8,
    /// Animation speed from 0 (slowest) to 4 (fastest).
    #[arg(long, short, default_value_t = 2)]
    pub speed: u8,
    /// Direction the light moves: right, left, up, down, up-right, up-left,
    /// down-right, down-left or out (wave); up or down (quicksand).
    #[arg(long, short)]
    pub direction: Option<Direction>,
    /// Band thickness (wave, ripple) or star density (starry-night): slim,
    /// normal or thick.
    #[arg(long, short, default_value = "normal")]
    pub thickness: Thickness,
    /// Save to the keyboard's active profile so it survives power cycles.
    #[arg(long)]
    pub save: bool,
}

impl LightingArgs {
    /// Validates the arguments into [`LightingSettings`].
    pub fn to_settings(&self) -> falchion_core::Result<LightingSettings> {
        let effect = self.effect;
        let base = LightingSettings::for_effect(effect);
        let modes = effect.color_modes();
        let two_colors = self.colors.len() == 2 && modes.contains(&ColorMode::Double);
        let color_mode = match self.color_mode {
            Some(mode) => mode,
            None if two_colors => ColorMode::Double,
            None => base.color_mode,
        };
        let colors = if self.colors.is_empty() {
            base.colors.clone()
        } else {
            self.colors.clone()
        };
        let settings = LightingSettings {
            effect,
            color_mode,
            colors,
            background: self.background,
            brightness: Brightness::new(self.brightness)?,
            speed: Speed::new(self.speed)?,
            direction: self.direction.unwrap_or(base.direction),
            thickness: self.thickness,
        };
        settings.validate()?;
        Ok(settings)
    }
}

/// Describes which controls `effect` uses, e.g. `colors: single, double`.
pub fn describe_controls(effect: Effect) -> String {
    let mut parts = Vec::new();
    let modes: Vec<&str> = effect.color_modes().iter().map(|m| m.name()).collect();
    if !modes.is_empty() {
        parts.push(format!("colors: {}", modes.join(", ")));
    }
    if let Some(range) = effect.gradient_len() {
        let (min, max) = (range.start(), range.end());
        let count = if min == max {
            format!("{min}")
        } else {
            format!("{min}-{max}")
        };
        parts.push(format!("gradient: {count} colors"));
    }
    if effect.uses_speed() {
        parts.push("speed".into());
    }
    if effect.uses_direction() {
        let names: Vec<&str> = effect.directions().iter().map(|d| d.name()).collect();
        parts.push(format!("direction: {}", names.join(", ")));
    }
    if effect.uses_thickness() {
        parts.push("thickness".into());
    }
    if effect.uses_background() {
        parts.push("background".into());
    }
    if effect.reacts_to_keys() {
        parts.push("reacts to key presses".into());
    }
    parts.join("; ")
}

/// Executes `cli` against devices from `provider`, writing output to `out`.
pub fn run<P: DeviceProvider>(cli: &Cli, provider: &P, out: &mut dyn Write) -> Result<()> {
    match &cli.command {
        Command::List => list(provider, out),
        Command::Info => info(provider, out),
        Command::Effects => effects(out),
        Command::Lighting(args) => lighting(provider, args, out),
        Command::Profile(args) => profile(provider, args, out),
        Command::Power(args) => power(provider, args, out),
        Command::Touchbar(args) => touchbar(provider, args, out),
        Command::Keys(args) => keys(provider, args, out),
        Command::Raw(args) => raw(provider, args, out),
    }
}

fn effect_name(status: &DeviceStatus) -> String {
    match status.effect() {
        Some(effect) => effect.name().to_string(),
        None if status.effect_code == 15 => "per-key (direct)".to_string(),
        None => format!("unknown ({})", status.effect_code),
    }
}

fn profile<P: DeviceProvider>(provider: &P, args: &ProfileArgs, out: &mut dyn Write) -> Result<()> {
    let (_, transport) = provider.open_first()?;
    let mut keyboard = Keyboard::new(transport);
    match args.action.as_ref().unwrap_or(&ProfileAction::Show) {
        ProfileAction::Show => {
            let status = keyboard.status()?;
            if status.firmware.is_none() {
                writeln!(out, "{ASLEEP}")?;
            } else {
                writeln!(out, "Profile: {}", status.profile)?;
            }
        }
        ProfileAction::Select { profile } => {
            let status = keyboard.select_profile(*profile)?;
            let effect = effect_name(&status);
            writeln!(
                out,
                "Selected profile {} (effect: {effect}).",
                status.profile
            )?;
        }
        ProfileAction::Watch { interval_ms } => {
            let interval = Duration::from_millis(*interval_ms);
            writeln!(out, "Watching the active profile. Press Ctrl-C to stop.")?;
            watch_loop(&mut keyboard, out, None, &mut || {
                std::thread::sleep(interval)
            })?;
        }
    }
    Ok(())
}

fn power<P: DeviceProvider>(provider: &P, args: &PowerArgs, out: &mut dyn Write) -> Result<()> {
    let (_, transport) = provider.open_first()?;
    let mut keyboard = Keyboard::new(transport);
    match args.action.as_ref().unwrap_or(&PowerAction::Show) {
        PowerAction::Show => {}
        PowerAction::Set(set) => {
            if let Some(sleep) = set.sleep {
                keyboard.set_sleep_timeout(sleep)?;
            }
            if let Some(saving) = set.saving {
                keyboard.set_power_saving(saving)?;
            }
            if let Some(threshold) = set.low_battery {
                keyboard.set_low_battery(threshold)?;
            }
            writeln!(out, "Power settings applied. Now:")?;
        }
    }
    let status = keyboard.power_status()?;
    write!(out, "{}", format_power(&status))?;
    Ok(())
}

fn keys<P: DeviceProvider>(provider: &P, args: &KeysArgs, out: &mut dyn Write) -> Result<()> {
    use anyhow::Context;
    match &args.action {
        KeysAction::List => {
            for key in falchion_core::KEYS {
                writeln!(out, "{:<7} {}", key.name, key.id.value())?;
            }
        }
        KeysAction::Save { file, colors } => {
            let map = colors.to_map();
            std::fs::write(file, map.to_text())
                .with_context(|| format!("writing {}", file.display()))?;
            writeln!(out, "Saved {} key colors to {}.", map.len(), file.display())?;
        }
        action => {
            let map = match action {
                KeysAction::Set(colors) => colors.to_map(),
                KeysAction::Apply { file } => {
                    let text = std::fs::read_to_string(file)
                        .with_context(|| format!("reading {}", file.display()))?;
                    ColorMap::from_text(&text)?
                }
                _ => {
                    let mut map = ColorMap::new();
                    map.fill(Rgb::BLACK);
                    map
                }
            };
            let (_, transport) = provider.open_first()?;
            Keyboard::new(transport).apply_colors(&map)?;
            writeln!(out, "Applied {} key colors.", map.len())?;
        }
    }
    Ok(())
}

fn touchbar<P: DeviceProvider>(
    provider: &P,
    args: &TouchbarArgs,
    out: &mut dyn Write,
) -> Result<()> {
    let (_, transport) = provider.open_first()?;
    let mut keyboard = Keyboard::new(transport);
    keyboard.set_touch_bar_display(args.mode)?;
    if args.save {
        keyboard.save()?;
    }
    let saved = if args.save { " (saved)" } else { "" };
    writeln!(out, "Touch bar: {}{saved}", args.mode)?;
    Ok(())
}

/// Formats battery state and power settings, one item per line.
pub fn format_power(status: &PowerStatus) -> String {
    let charging = if status.charging { ", charging" } else { "" };
    let volts = f64::from(status.voltage_mv) / 1000.0;
    let settings = &status.settings;
    format!(
        "Battery: {}%{charging} ({volts:.2} V)\nSleep after: {}\nPower saving: {}\nLow-battery alert: {}\n",
        status.battery_percent, settings.sleep, settings.saving, settings.low_battery
    )
}

const ASLEEP: &str = "Keyboard asleep or not connected: press a key, then try again.";

/// Polls the active profile and prints a line at the start and whenever it
/// changes. Stops after `polls` checks (`None` = forever); `sleep` runs
/// between checks. Polls that find the keyboard asleep are skipped.
pub fn watch_loop<T: Transport>(
    keyboard: &mut Keyboard<T>,
    out: &mut dyn Write,
    polls: Option<usize>,
    sleep: &mut dyn FnMut(),
) -> Result<()> {
    let mut last = None;
    let mut done = 0;
    while polls.is_none_or(|max| done < max) {
        if done > 0 {
            sleep();
        }
        done += 1;
        let status = keyboard.status()?;
        if status.firmware.is_none() || last == Some(status.profile) {
            continue;
        }
        match last {
            None => writeln!(out, "Profile: {}", status.profile)?,
            Some(old) => writeln!(out, "Profile changed: {old} -> {}", status.profile)?,
        }
        last = Some(status.profile);
        out.flush()?;
    }
    Ok(())
}

fn list<P: DeviceProvider>(provider: &P, out: &mut dyn Write) -> Result<()> {
    let devices = provider.list()?;
    if devices.is_empty() {
        writeln!(out, "No ROG Falchion keyboards found.")?;
    }
    for device in devices {
        writeln!(out, "{device}")?;
    }
    Ok(())
}

fn info<P: DeviceProvider>(provider: &P, out: &mut dyn Write) -> Result<()> {
    let (device, transport) = provider.open_first()?;
    let status = Keyboard::new(transport).status()?;
    writeln!(out, "{device}")?;
    let firmware = status
        .firmware
        .as_deref()
        .unwrap_or("no keyboard connected");
    writeln!(out, "Firmware: {firmware}")?;
    if let Some(dongle) = &status.dongle_firmware {
        writeln!(out, "Dongle firmware: {dongle}")?;
    }
    if status.firmware.is_none() {
        writeln!(
            out,
            "Wake the keyboard (press a key) or check it is switched on."
        )?;
        return Ok(());
    }
    writeln!(out, "Profile: {}", status.profile)?;
    writeln!(out, "Effect: {}", effect_name(&status))?;
    Ok(())
}

fn effects(out: &mut dyn Write) -> Result<()> {
    for effect in Effect::ALL {
        writeln!(out, "{:<13} {}", effect.name(), effect.description())?;
        writeln!(out, "{:<13} {}", "", describe_controls(effect))?;
    }
    Ok(())
}

fn lighting<P: DeviceProvider>(
    provider: &P,
    args: &LightingArgs,
    out: &mut dyn Write,
) -> Result<()> {
    let settings = args.to_settings()?;
    let (_, transport) = provider.open_first()?;
    let mut keyboard = Keyboard::new(transport);
    keyboard.apply_lighting(&settings)?;
    if args.save {
        keyboard.save()?;
    }
    let effect = settings.effect;
    let saved = if args.save { " and saved it" } else { "" };
    writeln!(out, "Applied {effect} lighting{saved}.")?;
    Ok(())
}

fn raw<P: DeviceProvider>(provider: &P, args: &RawArgs, out: &mut dyn Write) -> Result<()> {
    let bytes = parse_hex_bytes(&args.bytes).map_err(anyhow::Error::msg)?;
    let mut report: RawReport = [0; REPORT_LEN];
    report[..bytes.len()].copy_from_slice(&bytes);
    let (_, mut transport) = provider.open_first()?;
    transport.write(&report)?;
    writeln!(out, "sent:  {}", format_hex(&report))?;
    let mut replies = 0;
    while replies < args.max_replies {
        let reply = match transport.read(args.timeout) {
            Ok(reply) => reply,
            Err(Error::Timeout) => break,
            Err(err) => return Err(err.into()),
        };
        let echo = reply[..2] == report[..2];
        let tag = if echo { "  (echo)" } else { "" };
        writeln!(out, "reply: {}{tag}", format_hex(&reply))?;
        replies += 1;
    }
    if replies == 0 {
        writeln!(out, "no reply within {} ms", args.timeout)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;
    use falchion_core::protocol::{Command as Wire, Report};
    use falchion_core::{Error, MockProvider};

    fn parse(args: &[&str]) -> Cli {
        let argv = std::iter::once("falchion").chain(args.iter().copied());
        Cli::try_parse_from(argv).expect("valid arguments")
    }

    fn exec(args: &[&str], provider: &MockProvider) -> (Result<()>, String) {
        let mut out = Vec::new();
        let result = run(&parse(args), provider, &mut out);
        (result, String::from_utf8(out).unwrap())
    }

    fn wire_commands(provider: &MockProvider) -> Vec<Wire> {
        let written = provider.transport.written().into_iter();
        written
            .map(|raw| Report::from_raw(raw).command().expect("known command"))
            .collect()
    }

    fn settings(args: &[&str]) -> falchion_core::Result<LightingSettings> {
        let argv: Vec<&str> = std::iter::once("lighting")
            .chain(args.iter().copied())
            .collect();
        match parse(&argv).command {
            Command::Lighting(lighting) => lighting.to_settings(),
            other => panic!("parsed {other:?}"),
        }
    }

    fn power_reply(fill: &[(usize, u8)]) -> falchion_core::RawReport {
        let mut raw = [0u8; REPORT_LEN];
        raw[..2].copy_from_slice(&[0x12, 0x01]);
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

    const POWER_SAMPLE: [(usize, u8); 7] = [
        (6, 2),
        (7, 2),
        (8, 1),
        (9, 5),
        (10, 40),
        (11, 0x3E),
        (12, 0x0F),
    ];

    #[test]
    fn power_show_prints_battery_and_settings() {
        for args in [&["power"][..], &["power", "show"]] {
            let provider = silent_provider();
            provider.transport.queue_raw(power_reply(&POWER_SAMPLE));
            let (result, out) = exec(args, &provider);
            assert!(result.is_ok(), "{result:?}");
            assert!(out.contains("Battery: 40%, charging (3.90 V)"), "{out}");
            assert!(out.contains("Sleep after: 3 min"));
            assert!(out.contains("Power saving: dim"));
            assert!(out.contains("Low-battery alert: 50%"));
            assert_eq!(wire_commands(&provider), [Wire::PowerInfo]);
        }
    }

    #[test]
    fn power_show_not_charging_and_never() {
        let provider = silent_provider();
        provider
            .transport
            .queue_raw(power_reply(&[(6, 255), (10, 90)]));
        let (_, out) = exec(&["power"], &provider);
        assert!(out.contains("Battery: 90% ("));
        assert!(out.contains("Sleep after: never"));
        assert!(out.contains("Low-battery alert: never"));
    }

    #[test]
    fn power_set_sends_only_given_options_then_reads_back() {
        let provider = MockProvider::with_device();
        let (result, out) = exec(&["power", "set", "--sleep", "5"], &provider);
        assert!(result.is_ok(), "{result:?}");
        assert!(out.contains("applied"));
        assert_eq!(
            wire_commands(&provider),
            [Wire::SetSleepTimeout, Wire::PowerInfo]
        );
        assert_eq!(provider.transport.written()[0][4], 3);

        let provider = MockProvider::with_device();
        let args = [
            "power",
            "set",
            "--sleep",
            "never",
            "--saving",
            "dim",
            "--low-battery",
            "30",
        ];
        let (result, _) = exec(&args, &provider);
        assert!(result.is_ok());
        let expected = [
            Wire::SetSleepTimeout,
            Wire::SetPowerSaving,
            Wire::SetLowBattery,
            Wire::PowerInfo,
        ];
        assert_eq!(wire_commands(&provider), expected);
        let written = provider.transport.written();
        assert_eq!((written[0][4], written[1][4], written[2][4]), (255, 2, 3));
    }

    #[test]
    fn power_set_single_options() {
        let provider = MockProvider::with_device();
        exec(&["power", "set", "--saving", "lights-off"], &provider)
            .0
            .unwrap();
        assert_eq!(wire_commands(&provider)[0], Wire::SetPowerSaving);
        let provider = MockProvider::with_device();
        exec(&["power", "set", "--low-battery", "never"], &provider)
            .0
            .unwrap();
        assert_eq!(wire_commands(&provider)[0], Wire::SetLowBattery);
    }

    #[test]
    fn power_set_rejects_bad_input() {
        let bad = [
            vec!["power", "set"],
            vec!["power", "set", "--sleep", "7"],
            vec!["power", "set", "--sleep", ""],
            vec!["power", "set", "--low-battery", "15"],
            vec!["power", "set", "--low-battery", "60"],
            vec!["power", "set", "--saving", "soon"],
            vec!["power", "bogus"],
        ];
        for args in bad {
            let argv = std::iter::once("falchion").chain(args.clone());
            assert!(Cli::try_parse_from(argv).is_err(), "accepted {args:?}");
        }
    }

    #[test]
    fn power_errors_without_device_or_on_rejection() {
        let (result, out) = exec(&["power"], &MockProvider::default());
        assert!(result.is_err() && out.is_empty());
        let provider = silent_provider();
        let mut rejection = [0u8; REPORT_LEN];
        rejection[..2].copy_from_slice(&[0xFF, 0xAA]);
        provider.transport.queue_raw(rejection);
        let (result, _) = exec(&["power", "set", "--sleep", "1"], &provider);
        assert!(result.unwrap_err().to_string().contains("51 38"));
        let (result, _) = exec(&["power"], &silent_provider());
        assert!(result.unwrap_err().to_string().contains("timed out"));
    }

    #[test]
    fn touchbar_sends_one_report() {
        let provider = MockProvider::with_device();
        let (result, out) = exec(&["touchbar", "lighting"], &provider);
        result.unwrap();
        assert_eq!(out, "Touch bar: follows lighting\n");
        assert_eq!(wire_commands(&provider), [Wire::TouchBarDisplay]);
        assert_eq!(provider.transport.written()[0][..5], [0x51, 0x0A, 0, 0, 0]);
        let provider = MockProvider::with_device();
        let (_, out) = exec(&["touchbar", "BATTERY"], &provider);
        assert_eq!(out, "Touch bar: battery gauge\n");
        assert_eq!(provider.transport.written()[0][4], 1);
    }

    #[test]
    fn touchbar_save_sends_save_after() {
        let provider = MockProvider::with_device();
        let (result, out) = exec(&["touchbar", "lighting", "--save"], &provider);
        result.unwrap();
        assert!(out.contains("(saved)"));
        assert_eq!(
            wire_commands(&provider),
            [Wire::TouchBarDisplay, Wire::Save]
        );
    }

    #[test]
    fn touchbar_rejects_bad_input_and_failures() {
        for args in [
            vec!["touchbar"],
            vec!["touchbar", "blue"],
            vec!["touchbar", ""],
        ] {
            let argv = std::iter::once("falchion").chain(args.clone());
            assert!(Cli::try_parse_from(argv).is_err(), "accepted {args:?}");
        }
        let (result, out) = exec(&["touchbar", "lighting"], &MockProvider::default());
        assert!(result.is_err() && out.is_empty());
        let provider = silent_provider();
        let mut rejection = [0u8; REPORT_LEN];
        rejection[..2].copy_from_slice(&[0xFF, 0xAA]);
        provider.transport.queue_raw(rejection);
        let (result, _) = exec(&["touchbar", "lighting", "--save"], &provider);
        assert!(result.unwrap_err().to_string().contains("51 0A"));
        assert_eq!(wire_commands(&provider), [Wire::TouchBarDisplay]);
    }

    fn temp_file(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("falchion-cli-{}-{name}", std::process::id()))
    }

    /// (led id, r, g, b) of every key sent in the direct-colour reports.
    fn sent_key_colors(provider: &MockProvider) -> Vec<(u8, u8, u8, u8)> {
        let mut sent = Vec::new();
        for raw in provider.transport.written() {
            if raw[..2] == [0xC0, 0x81] {
                for i in 0..raw[2] as usize {
                    let at = 4 + i * 4;
                    sent.push((raw[at], raw[at + 1], raw[at + 2], raw[at + 3]));
                }
            }
        }
        sent
    }

    /// Colours of the keys that are not black. Every apply sends a full frame
    /// (68 keys), so dark keys are sent as black.
    fn lit_key_colors(provider: &MockProvider) -> Vec<(u8, u8, u8, u8)> {
        let sent = sent_key_colors(provider);
        assert_eq!(sent.len(), 68, "a complete frame");
        sent.into_iter()
            .filter(|&(_, r, g, b)| (r, g, b) != (0, 0, 0))
            .collect()
    }

    #[test]
    fn keys_list_prints_every_key_with_its_id() {
        let (result, out) = exec(&["keys", "list"], &MockProvider::default());
        result.unwrap();
        assert_eq!(out.lines().count(), 68);
        assert!(out.contains("w       17\n"), "{out}");
    }

    #[test]
    fn keys_set_lights_named_keys_and_blanks_the_rest() {
        let provider = MockProvider::with_device();
        let (result, out) = exec(&["keys", "set", "w=red", "A=#00ff00"], &provider);
        result.unwrap();
        assert_eq!(out, "Applied 2 key colors.\n");
        let mut expected = vec![Wire::SetEffect];
        expected.extend([Wire::DirectColor; 5]);
        assert_eq!(wire_commands(&provider), expected);
        assert_eq!(
            lit_key_colors(&provider),
            [(10, 0, 255, 0), (17, 255, 0, 0)]
        );
    }

    #[test]
    fn keys_set_fill_then_override() {
        let provider = MockProvider::with_device();
        let args = ["keys", "set", "esc=red", "--fill", "black"];
        let (result, out) = exec(&args, &provider);
        result.unwrap();
        assert_eq!(out, "Applied 68 key colors.\n");
        let sent = sent_key_colors(&provider);
        assert_eq!(sent.len(), 68);
        assert!(sent.contains(&(0, 255, 0, 0)));
        assert_eq!(sent.iter().filter(|k| k.1 == 255).count(), 1);
        // Fill alone is fine too.
        let provider = MockProvider::with_device();
        exec(&["keys", "set", "--fill", "blue"], &provider)
            .0
            .unwrap();
        assert_eq!(sent_key_colors(&provider).len(), 68);
    }

    #[test]
    fn keys_set_accepts_equals_key() {
        assert_eq!(
            parse_assignment("==red"),
            Ok((Key::parse("=").unwrap().id, Rgb::RED))
        );
    }

    #[test]
    fn keys_clear_blacks_out_every_key() {
        let provider = MockProvider::with_device();
        let (result, out) = exec(&["keys", "clear"], &provider);
        result.unwrap();
        assert_eq!(out, "Applied 68 key colors.\n");
        assert!(sent_key_colors(&provider)
            .iter()
            .all(|k| k.1 == 0 && k.2 == 0 && k.3 == 0));
    }

    #[test]
    fn keys_rejects_bad_input_before_touching_the_device() {
        let bad = [
            vec!["keys"],
            vec!["keys", "set"],
            vec!["keys", "set", "w"],
            vec!["keys", "set", "foo=red"],
            vec!["keys", "set", "w=notacolor"],
            vec!["keys", "set", "id:98=red"],
            vec!["keys", "set", "--fill", "nope"],
            vec!["keys", "apply"],
            vec!["keys", "save", "x.txt"],
        ];
        for args in bad {
            let argv = std::iter::once("falchion").chain(args.clone());
            assert!(Cli::try_parse_from(argv).is_err(), "accepted {args:?}");
        }
    }

    #[test]
    fn keys_set_fails_without_device_or_on_rejection() {
        let (result, out) = exec(&["keys", "set", "w=red"], &MockProvider::default());
        assert!(result.is_err() && out.is_empty());
        let provider = silent_provider();
        let mut rejection = [0u8; REPORT_LEN];
        rejection[..2].copy_from_slice(&[0xFF, 0xAA]);
        provider.transport.queue_raw(rejection);
        let (result, _) = exec(&["keys", "set", "w=red"], &provider);
        assert!(result.unwrap_err().to_string().contains("51 2C"));
    }

    #[test]
    fn keys_save_then_apply_round_trips_through_a_file() {
        let path = temp_file("roundtrip.txt");
        let file = path.to_str().unwrap();
        let (result, out) = exec(
            &["keys", "save", file, "w=red", "s=#0000ff"],
            &MockProvider::default(),
        );
        result.unwrap();
        assert!(out.starts_with("Saved 2 key colors"));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "w #ff0000\ns #0000ff\n"
        );
        let provider = MockProvider::with_device();
        let (result, out) = exec(&["keys", "apply", file], &provider);
        result.unwrap();
        assert_eq!(out, "Applied 2 key colors.\n");
        assert_eq!(
            lit_key_colors(&provider),
            [(17, 255, 0, 0), (18, 0, 0, 255)]
        );
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn keys_apply_rejects_malformed_and_missing_files() {
        let path = temp_file("bad.txt");
        std::fs::write(&path, "w red\nbogus red\n").unwrap();
        let provider = MockProvider::with_device();
        let (result, _) = exec(&["keys", "apply", path.to_str().unwrap()], &provider);
        assert!(result.unwrap_err().to_string().contains("line 2"));
        assert!(provider.transport.written().is_empty());
        std::fs::remove_file(&path).unwrap();
        let missing = temp_file("missing.txt");
        let (result, _) = exec(&["keys", "apply", missing.to_str().unwrap()], &provider);
        assert!(format!("{:#}", result.unwrap_err()).contains("reading"));
    }

    #[test]
    fn keys_save_reports_unwritable_paths() {
        let dir = temp_file("nodir").join("sub").join("map.txt");
        let (result, _) = exec(
            &["keys", "save", dir.to_str().unwrap(), "w=red"],
            &MockProvider::default(),
        );
        assert!(format!("{:#}", result.unwrap_err()).contains("writing"));
    }

    #[test]
    fn clap_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn parse_rejects_bad_values() {
        let bad = [
            vec!["lighting", "--color", "nothex"],
            vec!["lighting", "--effect", "sparkle"],
            vec!["lighting", "--brightness", "300"],
            vec!["lighting", "--direction", "sideways"],
            vec!["lighting", "--color-mode", "triple"],
            vec!["lighting", "--thickness", "huge"],
            vec!["lighting", "--background", "navy"],
            vec!["unknown-command"],
            vec![],
        ];
        for args in bad {
            let argv = std::iter::once("falchion").chain(args.clone());
            assert!(Cli::try_parse_from(argv).is_err(), "accepted {args:?}");
        }
    }

    #[test]
    fn list_prints_devices() {
        let provider = MockProvider::with_device();
        let (result, out) = exec(&["list"], &provider);
        assert!(result.is_ok());
        assert!(out.contains("ROG Falchion"));
    }

    #[test]
    fn list_reports_no_devices() {
        let (result, out) = exec(&["list"], &MockProvider::default());
        assert!(result.is_ok());
        assert!(out.contains("No ROG Falchion"));
    }

    #[test]
    fn list_propagates_errors() {
        let provider = MockProvider {
            list_error: Some(Error::Transport("hid".into())),
            ..MockProvider::default()
        };
        assert!(exec(&["list"], &provider).0.is_err());
    }

    fn info_reply(args: &[u8]) -> Report {
        Report::new(Wire::DeviceInfo, args).unwrap()
    }

    #[test]
    fn info_prints_firmware_profile_and_effect() {
        let provider = MockProvider::with_device();
        let reply = info_reply(&[0, 0, 0x13, 0x61, 0x31, 0, 6, 4, 2]);
        provider.transport.queue_response(&reply);
        let (result, out) = exec(&["info"], &provider);
        assert!(result.is_ok(), "{result:?}");
        assert!(out.contains("Firmware: 13.61.31"));
        assert!(out.contains("Profile: 2"));
        assert!(out.contains("Effect: wave"));
        assert!(!out.contains("Dongle"));
    }

    #[test]
    fn info_prints_dongle_and_unusual_effects() {
        let provider = MockProvider::with_device();
        provider
            .transport
            .queue_response(&info_reply(&[0, 0, 7, 0, 2, 0, 6, 15, 1, 0xFF]));
        let (_, out) = exec(&["info"], &provider);
        assert!(out.contains("Dongle firmware: 7.0.2"));
        assert!(out.contains("no keyboard connected"));
        assert!(out.contains("Wake the keyboard"));
        assert!(!out.contains("Profile"), "meaningless without a keyboard");

        let provider = MockProvider::with_device();
        provider.transport.queue_response(&info_reply(&[
            0, 0, 7, 0, 2, 0, 6, 15, 1, 1, 0x13, 0x61, 0x31,
        ]));
        let (_, out) = exec(&["info"], &provider);
        assert!(out.contains("Firmware: 13.61.31"));
        assert!(out.contains("per-key (direct)"));

        let provider = MockProvider::with_device();
        provider
            .transport
            .queue_response(&info_reply(&[0, 0, 1, 2, 3, 0, 6, 0xF1, 1]));
        let (_, out) = exec(&["info"], &provider);
        assert!(out.contains("Effect: unknown (241)"));
    }

    #[test]
    fn info_without_device_fails() {
        let (result, _) = exec(&["info"], &MockProvider::default());
        let err = result.unwrap_err().downcast::<Error>().unwrap();
        assert_eq!(err, Error::DeviceNotFound);
    }

    #[test]
    fn effects_lists_all_with_controls() {
        let (result, out) = exec(&["effects"], &MockProvider::default());
        assert!(result.is_ok());
        assert_eq!(out.lines().count(), Effect::ALL.len() * 2);
        assert!(out.contains("starry-night"));
        assert!(out.contains("direction: up, down"));
    }

    #[test]
    fn describe_controls_per_effect() {
        assert_eq!(describe_controls(Effect::Static), "colors: single");
        assert_eq!(describe_controls(Effect::ColorCycle), "speed");
        let wave = describe_controls(Effect::Wave);
        assert!(wave.contains("gradient: 1-7 colors"), "{wave}");
        assert!(wave.contains("thickness"));
        let quicksand = describe_controls(Effect::Quicksand);
        assert!(quicksand.contains("gradient: 6 colors"), "{quicksand}");
        assert!(describe_controls(Effect::RainDrop).contains("background"));
        assert!(describe_controls(Effect::Ripple).contains("reacts to key presses"));
    }

    #[test]
    fn to_settings_uses_effect_defaults() {
        let wave = settings(&["-e", "wave"]).unwrap();
        assert_eq!(wave.color_mode, ColorMode::Gradient);
        assert_eq!(wave.colors.len(), 7);
        assert_eq!(wave.direction, Direction::Right);
        assert_eq!(wave.speed.value(), 2);
        let quicksand = settings(&["-e", "quicksand"]).unwrap();
        assert_eq!(quicksand.direction, Direction::Up);
    }

    #[test]
    fn to_settings_infers_double_from_two_colors() {
        let breathing = settings(&["-e", "breathing", "-c", "red", "-c", "#0000ff"]).unwrap();
        assert_eq!(breathing.color_mode, ColorMode::Double);
        assert_eq!(breathing.colors, [Rgb::RED, Rgb::BLUE]);
        let wave = settings(&["-e", "wave", "-c", "red", "-c", "blue"]).unwrap();
        assert_eq!(wave.color_mode, ColorMode::Gradient);
        assert_eq!(wave.colors.len(), 2);
    }

    #[test]
    fn to_settings_accepts_every_option() {
        let args = [
            "-e",
            "rain-drop",
            "-m",
            "random",
            "-b",
            "#000080",
            "--brightness",
            "1",
            "-s",
            "4",
        ];
        let rain = settings(&args).unwrap();
        assert_eq!(rain.color_mode, ColorMode::Random);
        assert_eq!(rain.background, Some(Rgb::new(0, 0, 0x80)));
        assert_eq!(rain.brightness.percent(), 25);
        assert_eq!(rain.speed.value(), 4);
    }

    #[test]
    fn to_settings_rejects_options_the_effect_cannot_use() {
        let cases: [&[&str]; 5] = [
            &["-e", "static", "-m", "random"],
            &["-e", "static", "-b", "blue"],
            &["-e", "quicksand", "-d", "left"],
            &["-e", "quicksand", "-c", "red"],
            &["-e", "breathing", "-m", "double", "-c", "red"],
        ];
        for args in cases {
            let result = settings(args);
            assert!(
                matches!(result, Err(Error::InvalidSettings(_))),
                "{args:?}: {result:?}"
            );
        }
    }

    #[test]
    fn lighting_applies_without_saving_by_default() {
        let provider = MockProvider::with_device();
        let args = ["lighting", "--effect", "wave", "--speed", "2"];
        let (result, out) = exec(&args, &provider);
        assert!(result.is_ok(), "{result:?}");
        assert!(out.contains("Applied wave lighting."));
        assert_eq!(wire_commands(&provider), [Wire::SetEffect]);
    }

    #[test]
    fn lighting_save_persists() {
        let provider = MockProvider::with_device();
        let (result, out) = exec(&["lighting", "--save"], &provider);
        assert!(result.is_ok());
        assert!(out.contains("and saved it"));
        let expected = [Wire::SetEffect, Wire::Save];
        assert_eq!(wire_commands(&provider), expected);
    }

    #[test]
    fn lighting_rejects_out_of_range_before_touching_device() {
        let provider = MockProvider::with_device();
        let cases: [&[&str]; 3] = [
            &["lighting", "--brightness", "9"],
            &["lighting", "--speed", "5"],
            &["lighting", "--effect", "wave", "-m", "single"],
        ];
        for args in cases {
            assert!(exec(args, &provider).0.is_err());
        }
        assert!(provider.transport.written().is_empty());
    }

    #[test]
    fn lighting_without_device_fails() {
        let (result, _) = exec(&["lighting"], &MockProvider::default());
        assert!(result.is_err());
    }

    fn profile_info(profile: u8, firmware_flag: u8) -> Report {
        info_reply(&[0, 0, 1, 2, 3, 0, 6, 4, profile, firmware_flag])
    }

    #[test]
    fn profile_parses_actions() {
        let Command::Profile(args) = parse(&["profile", "select", "3"]).command else {
            panic!("not a profile command");
        };
        assert!(matches!(
            args.action,
            Some(ProfileAction::Select { profile: 3 })
        ));
        let Command::Profile(args) = parse(&["profile"]).command else {
            panic!("not a profile command");
        };
        assert!(args.action.is_none());
        assert!(Cli::try_parse_from(["falchion", "profile", "select", "6"]).is_ok());
    }

    #[test]
    fn profile_parse_rejects_bad_values() {
        let bad: [&[&str]; 6] = [
            &["profile", "select", "0"],
            &["profile", "select", "7"],
            &["profile", "select", "abc"],
            &["profile", "select"],
            &["profile", "watch", "--interval-ms", "1"],
            &["profile", "bogus"],
        ];
        for args in bad {
            let argv = std::iter::once("falchion").chain(args.iter().copied());
            assert!(Cli::try_parse_from(argv).is_err(), "accepted {args:?}");
        }
    }

    #[test]
    fn profile_show_prints_active_profile() {
        for args in [&["profile"][..], &["profile", "show"][..]] {
            let provider = MockProvider::with_device();
            provider.transport.queue_response(&profile_info(4, 0));
            let (result, out) = exec(args, &provider);
            assert!(result.is_ok(), "{result:?}");
            assert_eq!(out, "Profile: 4\n");
        }
    }

    #[test]
    fn profile_show_reports_sleeping_keyboard() {
        let provider = MockProvider::with_device();
        provider.transport.queue_response(&profile_info(4, 0xFF));
        let (result, out) = exec(&["profile"], &provider);
        assert!(result.is_ok());
        assert!(out.contains("asleep"), "{out}");
        assert!(!out.contains("Profile:"));
    }

    #[test]
    fn profile_select_sends_and_reports_effect() {
        let provider = MockProvider {
            transport: falchion_core::MockTransport::new(),
            ..MockProvider::with_device()
        };
        let echo = Report::select_profile(3).unwrap();
        provider.transport.queue_response(&echo);
        provider
            .transport
            .queue_response(&info_reply(&[0, 0, 1, 2, 3, 0, 6, 0, 3, 0]));
        let (result, out) = exec(&["profile", "select", "3"], &provider);
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(out, "Selected profile 3 (effect: static).\n");
        let written = provider.transport.written();
        assert_eq!(written[0][..5], [0x51, 0x00, 0, 0, 3]);
        assert_eq!(written.len(), 2);
    }

    #[test]
    fn profile_select_errors() {
        let (result, _) = exec(&["profile", "select", "2"], &MockProvider::default());
        let err = result.unwrap_err().downcast::<Error>().unwrap();
        assert_eq!(err, Error::DeviceNotFound);

        let provider = MockProvider {
            transport: falchion_core::MockTransport::new(),
            ..MockProvider::with_device()
        };
        let (result, out) = exec(&["profile", "select", "2"], &provider);
        assert!(result.is_err());
        assert!(out.is_empty());
    }

    fn scripted(profiles: &[(u8, u8)]) -> Keyboard<falchion_core::MockTransport> {
        let mock = falchion_core::MockTransport::new();
        for &(profile, flag) in profiles {
            mock.queue_response(&profile_info(profile, flag));
        }
        Keyboard::new(mock).with_timeout(10)
    }

    #[test]
    fn watch_prints_only_changes_and_stops() {
        let mut keyboard = scripted(&[(1, 0), (1, 0), (3, 0), (3, 0), (6, 0)]);
        let mut out = Vec::new();
        let mut sleeps = 0;
        watch_loop(&mut keyboard, &mut out, Some(5), &mut || sleeps += 1).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert_eq!(
            text,
            "Profile: 1\nProfile changed: 1 -> 3\nProfile changed: 3 -> 6\n"
        );
        assert_eq!(sleeps, 4);
    }

    #[test]
    fn watch_skips_sleeping_keyboard() {
        let mut keyboard = scripted(&[(1, 0xFF), (2, 0), (2, 0xFF)]);
        let mut out = Vec::new();
        watch_loop(&mut keyboard, &mut out, Some(3), &mut || {}).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "Profile: 2\n");
    }

    #[test]
    fn watch_propagates_errors() {
        let mut keyboard = scripted(&[(1, 0)]);
        let mut out = Vec::new();
        let result = watch_loop(&mut keyboard, &mut out, Some(3), &mut || {});
        assert_eq!(
            result.unwrap_err().downcast::<Error>().unwrap(),
            Error::Timeout
        );
        assert_eq!(String::from_utf8(out).unwrap(), "Profile: 1\n");
    }

    #[test]
    fn profile_watch_without_device_fails() {
        let (result, _) = exec(&["profile", "watch"], &MockProvider::default());
        assert!(result.is_err());
    }

    #[test]
    fn profile_watch_runs_until_the_keyboard_stops_answering() {
        // Echoing mock: first poll reads zeros (profile 0), then the queue is
        // empty and the next write is echoed with the wrong bytes -> not an
        // endless loop because a read error ends it.
        let provider = MockProvider {
            transport: falchion_core::MockTransport::new(),
            ..MockProvider::with_device()
        };
        provider.transport.queue_response(&profile_info(2, 0));
        let (result, out) = exec(&["profile", "watch", "--interval-ms", "50"], &provider);
        assert!(result.is_err());
        assert!(out.contains("Profile: 2"));
    }

    fn strings(tokens: &[&str]) -> Vec<String> {
        tokens.iter().map(|t| t.to_string()).collect()
    }

    #[test]
    fn parse_hex_accepts_common_forms() {
        let parsed = parse_hex_bytes(&strings(&["51", "0x2C", "0a0B", "de:ad", "0x01 02"]));
        assert_eq!(
            parsed.unwrap(),
            [0x51, 0x2C, 0x0A, 0x0B, 0xDE, 0xAD, 0x01, 0x02]
        );
    }

    #[test]
    fn parse_hex_rejects_bad_input() {
        let too_long = vec!["00".to_string(); REPORT_LEN + 1];
        for tokens in [strings(&["5"]), strings(&["zz"]), strings(&[""]), too_long] {
            assert!(parse_hex_bytes(&tokens).is_err(), "accepted {tokens:?}");
        }
    }

    #[test]
    fn format_hex_trims_trailing_zeros() {
        let mut report = [0u8; REPORT_LEN];
        report[..2].copy_from_slice(&[0x12, 0x00]);
        assert_eq!(format_hex(&report), "12 00 00 00 00 00 00 00 …");
        report[9] = 0xAB;
        assert_eq!(format_hex(&report), "12 00 00 00 00 00 00 00 00 AB …");
        assert_eq!(format_hex(&[0xFF; 4]), "FF FF FF FF");
    }

    #[test]
    fn raw_sends_bytes_and_prints_echo() {
        let provider = MockProvider::with_device();
        let mut reply = [0u8; REPORT_LEN];
        reply[..7].copy_from_slice(&[0x12, 0x00, 0, 0, 1, 2, 3]);
        provider.transport.queue_raw(reply);
        let (result, out) = exec(&["raw", "12", "00"], &provider);
        assert!(result.is_ok());
        assert_eq!(provider.transport.written()[0][..2], [0x12, 0x00]);
        assert!(out.contains("reply: 12 00 00 00 01 02 03 00 …  (echo)"));
    }

    #[test]
    fn raw_marks_unrelated_reports_and_honours_max() {
        let provider = MockProvider::with_device();
        for first in [0x43, 0x43, 0x43] {
            let mut reply = [0u8; REPORT_LEN];
            reply[0] = first;
            provider.transport.queue_raw(reply);
        }
        let (result, out) = exec(&["raw", "12", "--max-replies", "2"], &provider);
        assert!(result.is_ok());
        assert_eq!(out.matches("reply:").count(), 2);
        assert!(!out.contains("(echo)"));
    }

    #[test]
    fn raw_reports_silence() {
        let provider = MockProvider {
            transport: falchion_core::MockTransport::new(),
            ..MockProvider::with_device()
        };
        let (result, out) = exec(&["raw", "12", "00", "--timeout", "5"], &provider);
        assert!(result.is_ok());
        assert!(out.contains("no reply within 5 ms"));
    }

    #[test]
    fn raw_rejects_bad_hex_before_touching_device() {
        let provider = MockProvider::with_device();
        assert!(exec(&["raw", "xyz"], &provider).0.is_err());
        assert!(provider.transport.written().is_empty());
    }

    #[test]
    fn raw_propagates_transport_errors() {
        let provider = MockProvider::with_device();
        provider
            .transport
            .queue_error(Error::Transport("unplugged".into()));
        assert!(exec(&["raw", "12"], &provider).0.is_err());

        let provider = MockProvider::with_device();
        provider
            .transport
            .fail_writes_with(Error::Transport("busy".into()));
        assert!(exec(&["raw", "12"], &provider).0.is_err());
        assert!(exec(&["raw", "12"], &MockProvider::default()).0.is_err());
    }
}
