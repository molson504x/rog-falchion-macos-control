//! Interactive hardware tests.
//!
//! Each case applies a setting, asks the person at the keyboard whether it
//! looks right, then restores the baseline. Nothing is saved (`50 55` is never
//! sent), so the keyboard's stored profile is untouched. The keyboard cannot
//! report its current colors, so the baseline is the active effect (read from
//! the keyboard) with default options, unless one is given. Run with
//! `make hw-test`; see `docs/DEVELOPMENT.md`.

use std::io::{BufRead, Write};

use anyhow::{bail, Context, Result};
use clap::Parser;
use falchion_core::{
    Brightness, ColorMap, ColorMode, DeviceProvider, Direction, Effect, Keyboard, LightingSettings,
    LowBatteryThreshold, PowerSaving, PowerSettings, PowerStatus, Rgb, SleepTimeout, Speed,
    Thickness, TouchBarDisplay, PROFILE_COUNT,
};

use crate::{Cli, Command};

/// How a test talks to the person at the keyboard.
pub trait Tester {
    /// Shows a message.
    fn say(&mut self, message: &str);
    /// Asks a yes/no question. `false` also means "no answer".
    fn ask(&mut self, question: &str) -> bool;
}

/// A [`Tester`] over text streams (stdin/stderr in the hardware test).
#[derive(Debug)]
pub struct StdioTester<R, W> {
    input: R,
    output: W,
}

impl<R: BufRead, W: Write> StdioTester<R, W> {
    /// Reads answers from `input` and writes prompts to `output`.
    pub fn new(input: R, output: W) -> Self {
        Self { input, output }
    }
}

impl<R: BufRead, W: Write> Tester for StdioTester<R, W> {
    fn say(&mut self, message: &str) {
        let _ = writeln!(self.output, "{message}");
    }

    fn ask(&mut self, question: &str) -> bool {
        loop {
            let _ = write!(self.output, "{question} [y/n] ");
            let _ = self.output.flush();
            let mut line = String::new();
            match self.input.read_line(&mut line) {
                Ok(0) | Err(_) => return false,
                Ok(_) => {}
            }
            match line.trim().to_ascii_lowercase().as_str() {
                "y" | "yes" => return true,
                "n" | "no" => return false,
                _ => self.say("Please answer y or n."),
            }
        }
    }
}

/// One manual check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    /// Short identifier, used by the case filter.
    pub name: &'static str,
    /// What the person should see.
    pub expect: &'static str,
    /// Settings to apply.
    pub settings: LightingSettings,
}

/// Result of one case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// Case name.
    pub name: String,
    /// Whether the person confirmed it.
    pub passed: bool,
    /// Why it failed, if it did.
    pub note: Option<String>,
}

fn case(name: &'static str, expect: &'static str, settings: LightingSettings) -> Case {
    Case {
        name,
        expect,
        settings,
    }
}

fn level<T>(new: fn(u8) -> falchion_core::Result<T>, value: u8) -> T {
    new(value).expect("level in range")
}

/// Every lighting case, covering each effect and option.
pub fn lighting_cases() -> Vec<Case> {
    use ColorMode::{Double, Random};
    let base = LightingSettings::for_effect;
    let with = |effect, f: &dyn Fn(&mut LightingSettings)| {
        let mut settings = base(effect);
        f(&mut settings);
        settings
    };
    vec![
        case(
            "static-red",
            "Every key solid red at full brightness.",
            with(Effect::Static, &|s| s.colors = vec![Rgb::RED]),
        ),
        case(
            "brightness-25",
            "Every key dim white (25% brightness).",
            with(Effect::Static, &|s| {
                s.colors = vec![Rgb::WHITE];
                s.brightness = level(Brightness::new, 1);
            }),
        ),
        case(
            "brightness-off",
            "All key lights off.",
            with(Effect::Static, &|s| {
                s.brightness = level(Brightness::new, 0)
            }),
        ),
        case(
            "breathing-single",
            "All keys fade in and out in green.",
            with(Effect::Breathing, &|s| s.colors = vec![Rgb::GREEN]),
        ),
        case(
            "breathing-double",
            "Keys fade in and out, alternating red and blue.",
            with(Effect::Breathing, &|s| s.color_mode = Double),
        ),
        case(
            "breathing-random",
            "Keys fade in and out, in a different random color each time.",
            with(Effect::Breathing, &|s| s.color_mode = Random),
        ),
        case(
            "color-cycle",
            "The whole keyboard cycles smoothly through the rainbow.",
            base(Effect::ColorCycle),
        ),
        case(
            "reactive",
            "Keys are dark; press some: each one lights up cyan, then fades.",
            with(Effect::Reactive, &|s| s.colors = vec![Rgb::CYAN]),
        ),
        case(
            "wave-right",
            "A rainbow sweeps from left to right at a moderate speed.",
            base(Effect::Wave),
        ),
        case(
            "wave-up-slim-fast",
            "Thin rainbow bands move quickly from the bottom row to the top row.",
            with(Effect::Wave, &|s| {
                s.direction = Direction::Up;
                s.thickness = Thickness::Slim;
                s.speed = level(Speed::new, Speed::MAX);
            }),
        ),
        case(
            "wave-out-thick-slow",
            "Wide rainbow bands move slowly outward from the middle (J/K) column.",
            with(Effect::Wave, &|s| {
                s.direction = Direction::Out;
                s.thickness = Thickness::Thick;
                s.speed = level(Speed::new, 0);
            }),
        ),
        case(
            "wave-two-colors-diagonal",
            "A red/blue gradient moves diagonally from the top-left to the bottom-right.",
            with(Effect::Wave, &|s| {
                s.colors = vec![Rgb::RED, Rgb::BLUE];
                s.direction = Direction::DownRight;
            }),
        ),
        case(
            "ripple",
            "Keys are dark; press some: rainbow rings spread out from each key.",
            base(Effect::Ripple),
        ),
        case(
            "ripple-random",
            "Press some keys: rings in random colors spread out from each key.",
            with(Effect::Ripple, &|s| s.color_mode = Random),
        ),
        case(
            "starry-night",
            "White stars twinkle on random keys over a blue background.",
            with(Effect::StarryNight, &|s| {
                s.colors = vec![Rgb::WHITE];
                s.background = Some(Rgb::BLUE);
            }),
        ),
        case(
            "starry-night-sparse",
            "Fewer stars than before, in random colors, on dark keys.",
            with(Effect::StarryNight, &|s| {
                s.color_mode = Random;
                s.thickness = Thickness::Slim;
            }),
        ),
        case(
            "quicksand",
            "Rows fill up from the bottom; top row red, then orange, yellow, green, cyan.",
            base(Effect::Quicksand),
        ),
        case(
            "quicksand-down-random",
            "Rows fill from the top down, in random colors.",
            with(Effect::Quicksand, &|s| {
                s.color_mode = Random;
                s.direction = Direction::Down;
            }),
        ),
        case(
            "current",
            "Orange light flows across the keys.",
            with(Effect::Current, &|s| s.colors = vec![Rgb::ORANGE]),
        ),
        case(
            "rain-drop",
            "Green drops run down each column over a dark blue background.",
            with(Effect::RainDrop, &|s| {
                s.colors = vec![Rgb::GREEN];
                s.background = Some(Rgb::new(0, 0, 0x60));
            }),
        ),
    ]
}

/// Keeps cases whose name contains any comma-separated term of `filter`.
pub fn filter_cases(cases: Vec<Case>, filter: Option<&str>) -> Vec<Case> {
    let Some(filter) = filter.map(str::trim).filter(|f| !f.is_empty()) else {
        return cases;
    };
    let terms: Vec<&str> = filter.split(',').map(str::trim).collect();
    cases
        .into_iter()
        .filter(|c| terms.iter().any(|t| !t.is_empty() && c.name.contains(t)))
        .collect()
}

/// Parses a baseline written as `falchion lighting` options, e.g.
/// `--effect static --color red --brightness 2`.
pub fn parse_baseline(spec: &str) -> Result<LightingSettings> {
    let argv = ["falchion", "lighting"]
        .into_iter()
        .chain(spec.split_whitespace());
    let cli = Cli::try_parse_from(argv).context("invalid baseline")?;
    match cli.command {
        Command::Lighting(args) => {
            if args.save {
                bail!("the baseline must not use --save");
            }
            Ok(args.to_settings()?)
        }
        _ => unreachable!("always parsed as lighting"),
    }
}

/// Summarizes settings for a person, e.g. `wave, 7 colors, 50%, Normal speed`.
pub fn describe(settings: &LightingSettings) -> String {
    let effect = settings.effect;
    let mut parts = vec![effect.label().to_string()];
    if !effect.color_modes().is_empty() {
        let colors: Vec<String> = settings
            .active_colors()
            .iter()
            .map(Rgb::to_string)
            .collect();
        parts.push(match settings.color_mode {
            ColorMode::Random => "random colors".into(),
            _ => colors.join(" "),
        });
    }
    if let Some(background) = settings.background {
        parts.push(format!("background {background}"));
    }
    parts.push(format!("{}% brightness", settings.brightness.percent()));
    if effect.uses_speed() {
        parts.push(format!("{} speed", settings.speed.label()));
    }
    if effect.uses_direction() {
        parts.push(settings.direction.label().to_lowercase());
    }
    if effect.uses_thickness() {
        parts.push(format!("{} thickness", settings.thickness));
    }
    parts.join(", ")
}

/// Runs `cases` on the first keyboard, restoring `baseline` after each one.
/// Without a baseline, the keyboard's active effect with default options is
/// used. Ends by asking whether the keyboard looks as it did at the start.
pub fn run_cases<P: DeviceProvider, T: Tester>(
    provider: &P,
    tester: &mut T,
    cases: &[Case],
    baseline: Option<LightingSettings>,
) -> Result<Vec<Outcome>> {
    if cases.is_empty() {
        bail!("no test cases selected");
    }
    let (device, transport) = provider.open_first()?;
    let mut keyboard = Keyboard::new(transport);
    let status = keyboard.status().context("reading the active effect")?;
    let baseline = baseline.unwrap_or_else(|| {
        let effect = status.effect().unwrap_or(Effect::Wave);
        LightingSettings::factory_default().with_effect(effect)
    });
    tester.say(&format!("Testing {device}"));
    tester.say(&format!("Baseline to restore: {}", describe(&baseline)));
    tester.say("Nothing is saved to the keyboard during these tests.");

    let mut outcomes = Vec::new();
    for (index, case) in cases.iter().enumerate() {
        let total = cases.len();
        tester.say(&format!("\n[{}/{total}] {}", index + 1, case.name));
        let outcome = match keyboard.apply_lighting(&case.settings) {
            Ok(()) => {
                let question = format!("Expected: {}\nIs that what you see?", case.expect);
                let passed = tester.ask(&question);
                let note = (!passed).then(|| "the person said it looked wrong".to_string());
                Outcome {
                    name: case.name.to_string(),
                    passed,
                    note,
                }
            }
            Err(err) => Outcome {
                name: case.name.to_string(),
                passed: false,
                note: Some(format!("could not apply: {err}")),
            },
        };
        outcomes.push(outcome);
        keyboard
            .apply_lighting(&baseline)
            .context("restoring the baseline")?;
    }

    let restored = tester.ask(&format!(
        "\nRestored: {}\nDoes the keyboard look as it did before the tests?",
        describe(&baseline)
    ));
    outcomes.push(Outcome {
        name: "restore-baseline".into(),
        passed: restored,
        note: (!restored).then(|| {
            "set FALCHION_BASELINE to your usual lighting, or power-cycle the keyboard to \
             reload its saved profile"
                .to_string()
        }),
    });
    Ok(outcomes)
}

/// Profile hardware cases, in run order. `profile-hotkey` needs the person to
/// press keys; the others are driven by this program.
pub const PROFILE_CASES: [&str; 3] = ["profile-select", "profile-default", "profile-hotkey"];

/// Another profile to switch to from `start`: the next of 1-5, never `start`.
pub fn other_profile(start: u8) -> u8 {
    start % (PROFILE_COUNT - 1) + 1
}

fn outcome(name: &str, passed: bool, note: Option<String>) -> Outcome {
    Outcome {
        name: name.into(),
        passed,
        note,
    }
}

/// Switches to `target`, checks the read-back, then asks the person.
fn select_and_confirm<T: falchion_core::Transport, S: Tester>(
    keyboard: &mut Keyboard<T>,
    tester: &mut S,
    name: &str,
    target: u8,
) -> Outcome {
    let status = match keyboard.select_profile(target) {
        Ok(status) => status,
        Err(err) => return outcome(name, false, Some(format!("could not select: {err}"))),
    };
    if status.profile != target {
        let note = format!(
            "asked for profile {target}, keyboard reports {}",
            status.profile
        );
        return outcome(name, false, Some(note));
    }
    let question = format!(
        "Selected profile {target}. Did the keyboard switch to that profile (its lighting may \
         change or stay the same, depending on what it stores)?"
    );
    let passed = tester.ask(&question);
    outcome(
        name,
        passed,
        (!passed).then(|| "the person said it did not switch".into()),
    )
}

/// Selects profiles on the first keyboard, asks the person to confirm each,
/// and restores the starting profile. Never saves (`50 55`). `filter` works as
/// in [`filter_cases`]. Selecting loads a profile's stored lighting, so the
/// starting profile's lighting comes back from the keyboard itself.
pub fn run_profile_cases<P: DeviceProvider, T: Tester>(
    provider: &P,
    tester: &mut T,
    filter: Option<&str>,
) -> Result<Vec<Outcome>> {
    let names = filter_names(&PROFILE_CASES, filter);
    if names.is_empty() {
        bail!("no profile test cases selected");
    }
    let (device, transport) = provider.open_first()?;
    let mut keyboard = Keyboard::new(transport);
    let status = keyboard.status().context("reading the active profile")?;
    if status.firmware.is_none() {
        bail!("the keyboard is asleep or not connected: press a key and retry");
    }
    let start = status.profile;
    tester.say(&format!("Testing {device}"));
    tester.say(&format!("Starting profile (restored afterwards): {start}"));
    tester.say("Nothing is saved to the keyboard during these tests.");

    let mut outcomes = Vec::new();
    for (index, name) in names.iter().enumerate() {
        tester.say(&format!("\n[{}/{}] {name}", index + 1, names.len()));
        let result = match *name {
            "profile-select" => {
                select_and_confirm(&mut keyboard, tester, name, other_profile(start))
            }
            "profile-default" => {
                let target = if start == PROFILE_COUNT {
                    1
                } else {
                    PROFILE_COUNT
                };
                select_and_confirm(&mut keyboard, tester, name, target)
            }
            _ => hotkey_case(&mut keyboard, tester, name, start),
        };
        outcomes.push(result);
        let restored = keyboard
            .select_profile(start)
            .context("restoring the starting profile")?;
        if restored.profile != start {
            let note = format!("restore left the keyboard on profile {}", restored.profile);
            outcomes.push(outcome("restore-profile", false, Some(note)));
            return Ok(outcomes);
        }
    }
    let question =
        format!("\nRestored profile {start}. Is the keyboard on that profile and lit as before?");
    let ok = tester.ask(&question);
    let note = (!ok).then(|| "power-cycle the keyboard to reload its saved profile".to_string());
    outcomes.push(outcome("restore-profile", ok, note));
    Ok(outcomes)
}

/// Keeps names containing any comma-separated term of `filter`.
pub fn filter_names<'a>(names: &[&'a str], filter: Option<&str>) -> Vec<&'a str> {
    let Some(filter) = filter.map(str::trim).filter(|f| !f.is_empty()) else {
        return names.to_vec();
    };
    let terms: Vec<&str> = filter.split(',').map(str::trim).collect();
    let wanted = |n: &&str| terms.iter().any(|t| !t.is_empty() && n.contains(t));
    names.iter().copied().filter(wanted).collect()
}

/// The person presses a profile hotkey; polling must notice the change.
fn hotkey_case<T: falchion_core::Transport, S: Tester>(
    keyboard: &mut Keyboard<T>,
    tester: &mut S,
    name: &str,
    start: u8,
) -> Outcome {
    let ready = tester.ask(&format!(
        "Press a profile hotkey for a profile other than {start} (Fn+A=1, S=2, D=3, F=4, G=5), \
         then answer y. Answer n to skip."
    ));
    if !ready {
        return outcome(name, false, Some("no hotkey was pressed".into()));
    }
    let seen = match keyboard.active_profile() {
        Ok(seen) => seen,
        Err(err) => return outcome(name, false, Some(format!("could not read: {err}"))),
    };
    if seen == start {
        let note =
            format!("the keyboard still reports profile {start}: the switch was not detected");
        return outcome(name, false, Some(note));
    }
    let passed = tester.ask(&format!(
        "Polling now reports profile {seen}. Is that the profile you switched to?"
    ));
    outcome(
        name,
        passed,
        (!passed).then(|| format!("reported {seen}, person disagreed")),
    )
}

/// Power hardware cases, in run order. `power-sleep-never` takes over two
/// minutes and asks before running; the low-battery cases need a battery
/// below 50% and are skipped otherwise.
pub const POWER_CASES: [&str; 4] = [
    "power-sleep-1min",
    "power-sleep-never",
    "power-low-battery-lights-off",
    "power-low-battery-dim",
];

/// Threshold used by the low-battery cases (percent).
const ALERT_PERCENT: u8 = 50;

/// What a power case applies on top of the baseline, and what to look for.
struct PowerCase {
    target: PowerSettings,
    prompt: &'static str,
    /// Needs a battery below [`ALERT_PERCENT`].
    needs_low_battery: bool,
    /// Question asked before a slow case; `no` skips it.
    slow: Option<&'static str>,
}

fn power_case(name: &str, base: PowerSettings) -> Option<PowerCase> {
    let alert = LowBatteryThreshold::new(ALERT_PERCENT).expect("valid threshold");
    let low = |saving| PowerSettings {
        low_battery: alert,
        saving,
        ..base
    };
    Some(match name {
        "power-sleep-1min" => PowerCase {
            target: PowerSettings {
                sleep: SleepTimeout::Minutes1,
                ..base
            },
            prompt: "Sleep timeout is 1 minute. Leave the keyboard untouched for about a minute: \
                     do the lights go off, and does pressing a key wake it?",
            needs_low_battery: false,
            slow: None,
        },
        "power-sleep-never" => PowerCase {
            target: PowerSettings {
                sleep: SleepTimeout::Never,
                ..base
            },
            prompt: "Sleep timeout is never. Leave the keyboard untouched for over 2 minutes: do \
                     the keys stay lit?",
            needs_low_battery: false,
            slow: Some("This case takes over 2 minutes. Run it?"),
        },
        "power-low-battery-lights-off" => PowerCase {
            target: low(PowerSaving::LightsOff),
            prompt: "Low-battery alert is 50% with power saving 'lights-off'. Is the main \
                     lighting off and the touch bar flashing red?",
            needs_low_battery: true,
            slow: None,
        },
        "power-low-battery-dim" => PowerCase {
            target: low(PowerSaving::Dim),
            prompt: "Low-battery alert is 50% with power saving 'dim'. Are the keys dimmed (not \
                     off) and the touch bar flashing red?",
            needs_low_battery: true,
            slow: None,
        },
        _ => return None,
    })
}

/// Applies `target` and checks that `12 01` reads it back.
fn set_and_verify<T: falchion_core::Transport>(
    keyboard: &mut Keyboard<T>,
    target: &PowerSettings,
) -> std::result::Result<PowerStatus, String> {
    keyboard
        .apply_power(target)
        .map_err(|err| format!("could not apply: {err}"))?;
    let status = keyboard
        .power_status()
        .map_err(|err| format!("could not read back: {err}"))?;
    if status.settings != *target {
        let note = format!("read back {:?}, expected {target:?}", status.settings);
        return Err(note);
    }
    Ok(status)
}

fn run_power_case<T: falchion_core::Transport, S: Tester>(
    keyboard: &mut Keyboard<T>,
    tester: &mut S,
    name: &str,
    case: &PowerCase,
    baseline: &PowerStatus,
) -> Outcome {
    if case.needs_low_battery && baseline.battery_percent >= ALERT_PERCENT {
        let note = format!(
            "skipped: battery is at {}%, needs to be below {ALERT_PERCENT}%",
            baseline.battery_percent
        );
        return outcome(name, true, Some(note));
    }
    if let Some(question) = case.slow {
        if !tester.ask(question) {
            return outcome(name, true, Some("skipped by the person".into()));
        }
    }
    if let Err(note) = set_and_verify(keyboard, &case.target) {
        return outcome(name, false, Some(note));
    }
    let passed = tester.ask(case.prompt);
    outcome(
        name,
        passed,
        (!passed).then(|| "the person said it did not behave as expected".into()),
    )
}

/// Changes power settings on the first keyboard, checks each by read-back,
/// asks the person to confirm the visible behavior, and restores the
/// baseline (read from the keyboard) after every case. Never saves (`50 55`).
/// `filter` works as in [`filter_cases`]. Ends with an automatic check that
/// all three settings equal the baseline again.
pub fn run_power_cases<P: DeviceProvider, T: Tester>(
    provider: &P,
    tester: &mut T,
    filter: Option<&str>,
) -> Result<Vec<Outcome>> {
    let names = filter_names(&POWER_CASES, filter);
    if names.is_empty() {
        bail!("no power test cases selected");
    }
    let (device, transport) = provider.open_first()?;
    let mut keyboard = Keyboard::new(transport);
    let baseline = keyboard
        .power_status()
        .context("reading the power settings")?;
    let base = baseline.settings;
    tester.say(&format!("Testing {device}"));
    if device.connection == falchion_core::ConnectionKind::Wired {
        // On USB the keyboard is externally powered, so sleep and low-battery
        // power saving never trigger and every case would report a false failure.
        tester.say(
            "Connected by cable: sleep and low-battery power saving only apply on battery. \
             Unplug the cable and use the 2.4 GHz dongle, then run this test again.",
        );
        return Ok(vec![outcome(
            "power-wired",
            true,
            Some("skipped: keyboard is wired".into()),
        )]);
    }
    tester.say(&format!(
        "Battery {}%. Settings to restore: {base:?}",
        baseline.battery_percent
    ));
    tester.say("Nothing is saved to the keyboard during these tests.");

    let mut outcomes = Vec::new();
    for (index, name) in names.iter().enumerate() {
        tester.say(&format!("\n[{}/{}] {name}", index + 1, names.len()));
        let case = power_case(name, base).expect("every listed case is defined");
        outcomes.push(run_power_case(
            &mut keyboard,
            tester,
            name,
            &case,
            &baseline,
        ));
        if let Err(note) = set_and_verify(&mut keyboard, &base) {
            let note = format!("restore failed: {note}");
            outcomes.push(outcome("power-restore", false, Some(note)));
            return Ok(outcomes);
        }
    }
    let after = keyboard.power_status().context("final read-back")?;
    let same = after.settings == base;
    let note = (!same).then(|| format!("now {:?}, expected {base:?}", after.settings));
    outcomes.push(outcome("power-restore", same, note));
    Ok(outcomes)
}

/// Touch bar hardware cases, in run order.
pub const TOUCHBAR_CASES: [&str; 2] = ["touchbar-lighting", "touchbar-battery"];

/// The mode restored afterwards. The keyboard cannot report its touch bar
/// mode, so the factory default is assumed to be the baseline.
const TOUCHBAR_BASELINE: TouchBarDisplay = TouchBarDisplay::BatteryGauge;

fn touchbar_case(name: &str) -> Option<(TouchBarDisplay, &'static str)> {
    Some(match name {
        "touchbar-lighting" => (
            TouchBarDisplay::FollowLighting,
            "The touch bar strip should now mimic your keyboard's lighting effect (same colours \
             and motion) instead of the battery gauge. Does it?",
        ),
        "touchbar-battery" => (
            TouchBarDisplay::BatteryGauge,
            "The touch bar should show the battery level again (blue, or green while \
             charging). Does it?",
        ),
        _ => return None,
    })
}

/// Changes the touch bar display mode, asks the person to confirm, and always
/// restores the battery gauge at the end, even after a failure. The mode
/// cannot be read back, so there is no read-back check. Never saves (`50 55`).
pub fn run_touchbar_cases<P: DeviceProvider, T: Tester>(
    provider: &P,
    tester: &mut T,
    filter: Option<&str>,
) -> Result<Vec<Outcome>> {
    let names = filter_names(&TOUCHBAR_CASES, filter);
    if names.is_empty() {
        bail!("no touch bar test cases selected");
    }
    let (device, transport) = provider.open_first()?;
    let mut keyboard = Keyboard::new(transport);
    tester.say(&format!("Testing {device}"));
    tester.say(
        "The touch bar mode cannot be read, so the baseline is assumed to be the battery gauge \
         (the default) and is restored at the end. Nothing is saved.",
    );
    let mut outcomes = Vec::new();
    for (index, name) in names.iter().enumerate() {
        tester.say(&format!("\n[{}/{}] {name}", index + 1, names.len()));
        let (mode, prompt) = touchbar_case(name).expect("every listed case is defined");
        let result = match keyboard.set_touch_bar_display(mode) {
            Ok(()) => {
                let passed = tester.ask(prompt);
                outcome(
                    name,
                    passed,
                    (!passed).then(|| "the person said it did not behave as expected".into()),
                )
            }
            Err(err) => outcome(name, false, Some(format!("could not apply: {err}"))),
        };
        outcomes.push(result);
    }
    let restore = keyboard.set_touch_bar_display(TOUCHBAR_BASELINE);
    let note = restore
        .as_ref()
        .err()
        .map(|err| format!("restore failed: {err}"));
    outcomes.push(outcome("touchbar-restore", restore.is_ok(), note));
    Ok(outcomes)
}

/// Per-key colour hardware cases, in run order.
pub const KEYS_CASES: [&str; 6] = [
    "keys-wasd",
    "keys-arrows",
    "keys-numbers",
    "keys-all-white",
    "keys-file",
    "keys-fill",
];

const NUMBER_ROW: [(&str, &str); 10] = [
    ("1", "red"),
    ("2", "orange"),
    ("3", "yellow"),
    ("4", "green"),
    ("5", "cyan"),
    ("6", "blue"),
    ("7", "purple"),
    ("8", "magenta"),
    ("9", "pink"),
    ("0", "white"),
];

fn map_of(lines: &str) -> ColorMap {
    ColorMap::from_text(lines).expect("hardware case maps are valid")
}

/// The colour map and what the person should see, or `None` for an unknown name.
/// `keys-file` goes through a real file (written to `dir`).
fn keys_case(name: &str, dir: &std::path::Path) -> Option<(ColorMap, &'static str)> {
    Some(match name {
        "keys-wasd" => (
            map_of("w red\na red\ns red\nd red\n"),
            "W, A, S and D are red and every other key is dark.",
        ),
        "keys-arrows" => (
            map_of("all black\nup blue\nleft blue\ndown blue\nright blue\n"),
            "The four arrow keys are blue and every other key is dark.",
        ),
        "keys-numbers" => {
            let text: String = NUMBER_ROW
                .iter()
                .map(|(k, c)| format!("{k} {c}\n"))
                .collect();
            (
                map_of(&text),
                "The number row 1-0 is a rainbow, in order: red, orange, yellow, green, cyan, \
                 blue, purple, magenta, pink, white. All other keys are dark.",
            )
        }
        "keys-all-white" => (
            map_of("all white\n"),
            "Every one of the 68 keys is white (none dark).",
        ),
        "keys-file" => {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = dir.join(format!("falchion-keys-case-{}-{n}.txt", std::process::id()));
            let text = "# esc green, space orange\nesc green\nspace orange\n";
            let map = std::fs::write(&path, text)
                .and_then(|()| std::fs::read_to_string(&path))
                .ok()
                .and_then(|t| ColorMap::from_text(&t).ok());
            let _ = std::fs::remove_file(&path);
            (
                map?,
                "Only Esc (green) and Space (orange) are lit; all other keys are dark.",
            )
        }
        "keys-fill" => (
            map_of("all blue\nesc red\n"),
            "Every key is blue except Esc, which is red.",
        ),
        _ => return None,
    })
}

/// Applies per-key colour maps, asks the person to confirm each, then restores
/// the previous lighting. Per-key colours cannot be read back, so the baseline
/// is `baseline` if given, else the active built-in effect with default
/// options; if the keyboard was already in per-key mode, all keys are blanked
/// instead. Never saves (`50 55`). The final outcome asks the person whether the
/// keyboard looks as before.
pub fn run_keys_cases<P: DeviceProvider, T: Tester>(
    provider: &P,
    tester: &mut T,
    filter: Option<&str>,
    baseline: Option<LightingSettings>,
) -> Result<Vec<Outcome>> {
    let names = filter_names(&KEYS_CASES, filter);
    if names.is_empty() {
        bail!("no per-key colour test cases selected");
    }
    let (device, transport) = provider.open_first()?;
    let mut keyboard = Keyboard::new(transport);
    let status = keyboard.status().context("reading the active effect")?;
    let baseline = baseline.or_else(|| {
        status
            .effect()
            .map(|effect| LightingSettings::factory_default().with_effect(effect))
    });
    tester.say(&format!("Testing {device}"));
    match &baseline {
        Some(b) => tester.say(&format!("Baseline to restore: {}", describe(b))),
        None => tester.say(
            "The keyboard is in per-key mode, which cannot be read back; all keys will be \
             blanked afterwards.",
        ),
    }
    tester.say("Nothing is saved to the keyboard during these tests.");

    let dir = std::env::temp_dir();
    let mut outcomes = Vec::new();
    for (index, name) in names.iter().enumerate() {
        tester.say(&format!("\n[{}/{}] {name}", index + 1, names.len()));
        let result = match keys_case(name, &dir) {
            None => outcome(name, false, Some("could not build the colour map".into())),
            Some((map, expect)) => match keyboard.apply_colors(&map) {
                Ok(()) => {
                    let passed = tester.ask(&format!("Expected: {expect}\nIs that what you see?"));
                    outcome(
                        name,
                        passed,
                        (!passed).then(|| "the person said it looked wrong".into()),
                    )
                }
                Err(err) => outcome(name, false, Some(format!("could not apply: {err}"))),
            },
        };
        outcomes.push(result);
    }
    let restored = match &baseline {
        Some(b) => keyboard.apply_lighting(b),
        None => {
            let mut black = ColorMap::new();
            black.fill(Rgb::BLACK);
            keyboard.apply_colors(&black)
        }
    };
    let passed = match restored {
        Ok(()) => tester.ask("\nRestored. Does the keyboard look as it did before the tests?"),
        Err(err) => {
            let note = format!("restore failed: {err}");
            outcomes.push(outcome("keys-restore", false, Some(note)));
            return Ok(outcomes);
        }
    };
    let note = (!passed).then(|| {
        "set FALCHION_BASELINE to your usual lighting, or power-cycle the keyboard to reload \
         its saved profile"
            .to_string()
    });
    outcomes.push(outcome("keys-restore", passed, note));
    Ok(outcomes)
}

/// One line per outcome plus a total.
pub fn summary(outcomes: &[Outcome]) -> String {
    let mut lines: Vec<String> = outcomes
        .iter()
        .map(|o| {
            let mark = if o.passed { "PASS" } else { "FAIL" };
            match &o.note {
                Some(note) => format!("{mark}  {}: {note}", o.name),
                None => format!("{mark}  {}", o.name),
            }
        })
        .collect();
    let passed = outcomes.iter().filter(|o| o.passed).count();
    lines.push(format!("{passed}/{} passed", outcomes.len()));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use falchion_core::protocol::{Command as Wire, Report, REJECTED};
    use falchion_core::{Error, MockProvider, REPORT_LEN};
    use std::collections::VecDeque;

    /// Scripted answers; records everything said.
    #[derive(Default)]
    struct Script {
        answers: VecDeque<bool>,
        said: Vec<String>,
    }

    impl Script {
        fn new(answers: &[bool]) -> Self {
            Self {
                answers: answers.iter().copied().collect(),
                said: Vec::new(),
            }
        }
    }

    impl Tester for Script {
        fn say(&mut self, message: &str) {
            self.said.push(message.to_string());
        }
        fn ask(&mut self, question: &str) -> bool {
            self.said.push(question.to_string());
            self.answers.pop_front().unwrap_or(false)
        }
    }

    fn provider_with_effect(code: u8) -> MockProvider {
        let provider = MockProvider::with_device();
        let reply = Report::new(Wire::DeviceInfo, &[0, 0, 1, 2, 3, 0, 6, code, 1]).unwrap();
        provider.transport.queue_response(&reply);
        provider
    }

    fn sent_effects(provider: &MockProvider) -> Vec<u8> {
        let written = provider.transport.written().into_iter();
        written
            .filter(|raw| raw[..2] == Wire::SetEffect.bytes())
            .map(|raw| raw[2])
            .collect()
    }

    fn two_cases() -> Vec<Case> {
        filter_cases(lighting_cases(), Some("static-red,color-cycle"))
    }

    #[test]
    fn every_case_is_valid_and_uniquely_named() {
        let cases = lighting_cases();
        let mut names: Vec<&str> = cases.iter().map(|c| c.name).collect();
        for case in &cases {
            assert_eq!(case.settings.validate(), Ok(()), "{}", case.name);
        }
        for effect in Effect::ALL {
            assert!(
                cases.iter().any(|c| c.settings.effect == effect),
                "{effect}"
            );
        }
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), cases.len());
    }

    #[test]
    fn filter_selects_by_substring() {
        assert_eq!(
            filter_cases(lighting_cases(), None).len(),
            lighting_cases().len()
        );
        assert_eq!(
            filter_cases(lighting_cases(), Some(" ")).len(),
            lighting_cases().len()
        );
        let waves = filter_cases(lighting_cases(), Some("wave"));
        assert!(waves.len() >= 3 && waves.iter().all(|c| c.name.contains("wave")));
        assert_eq!(two_cases().len(), 2);
        assert!(filter_cases(lighting_cases(), Some("nothing,")).is_empty());
    }

    #[test]
    fn passing_run_applies_each_case_then_restores_baseline() {
        let provider = provider_with_effect(Effect::Breathing.code());
        let mut tester = Script::new(&[true, true, true]);
        let outcomes = run_cases(&provider, &mut tester, &two_cases(), None).unwrap();
        assert!(outcomes.iter().all(|o| o.passed), "{outcomes:?}");
        assert_eq!(outcomes.len(), 3);
        let (static_, cycle, breathing) = (0, 2, Effect::Breathing.code());
        assert_eq!(
            sent_effects(&provider),
            [static_, breathing, cycle, breathing]
        );
        assert!(tester
            .said
            .iter()
            .any(|s| s.contains("Baseline to restore: Breathing")));
        assert!(!provider
            .transport
            .written()
            .iter()
            .any(|raw| raw[..2] == Wire::Save.bytes()));
    }

    #[test]
    fn rejected_case_fails_and_still_restores() {
        let provider = provider_with_effect(15);
        let mut tester = Script::new(&[false, true, true]);
        let outcomes = run_cases(&provider, &mut tester, &two_cases(), None).unwrap();
        assert!(!outcomes[0].passed);
        assert!(outcomes[0]
            .note
            .as_deref()
            .unwrap()
            .contains("looked wrong"));
        assert!(outcomes[1].passed && outcomes[2].passed);
        // Unknown active effect (15 = direct) falls back to wave.
        assert_eq!(sent_effects(&provider)[1], Effect::Wave.code());
    }

    #[test]
    fn apply_error_is_a_failure_and_unrestored_baseline_is_reported() {
        // Device info, then reject the case, then acknowledge the restore.
        let provider = silent_provider(&[info_raw(), rejection(), ack(Wire::SetEffect)]);
        let baseline = parse_baseline("-e static -c blue").unwrap();
        let case = filter_cases(lighting_cases(), Some("static-red"));
        let mut tester = Script::new(&[false]);
        let outcomes = run_cases(&provider, &mut tester, &case, Some(baseline)).unwrap();
        let note = |i: usize| outcomes[i].note.clone().unwrap_or_default();
        assert!(note(0).contains("could not apply"));
        assert!(!outcomes[1].passed);
        assert!(note(1).contains("FALCHION_BASELINE"));
    }

    /// A non-echoing provider that replays exactly `replies`.
    fn silent_provider(replies: &[[u8; REPORT_LEN]]) -> MockProvider {
        let provider = MockProvider {
            transport: falchion_core::MockTransport::new(),
            ..MockProvider::with_device()
        };
        for reply in replies {
            provider.transport.queue_raw(*reply);
        }
        provider
    }

    fn info_raw() -> [u8; REPORT_LEN] {
        let info = Report::new(Wire::DeviceInfo, &[0, 0, 1, 2, 3, 0, 6, 0, 1]);
        info.unwrap().encode()
    }

    fn ack(command: Wire) -> [u8; REPORT_LEN] {
        Report::new(command, &[]).unwrap().encode()
    }

    fn rejection() -> [u8; REPORT_LEN] {
        let mut raw = [0u8; REPORT_LEN];
        raw[..2].copy_from_slice(&REJECTED);
        raw
    }

    #[test]
    fn restore_failure_aborts() {
        // The case is acknowledged; the restore gets no reply and times out.
        let provider = silent_provider(&[info_raw(), ack(Wire::SetEffect)]);
        let mut tester = Script::new(&[true]);
        let err = run_cases(&provider, &mut tester, &two_cases(), None).unwrap_err();
        assert!(format!("{err:#}").contains("restoring the baseline"));
    }

    #[test]
    fn run_fails_without_device_cases_or_status() {
        let mut tester = Script::default();
        let none = MockProvider::default();
        assert!(run_cases(&none, &mut tester, &two_cases(), None).is_err());
        let provider = MockProvider::with_device();
        assert!(run_cases(&provider, &mut tester, &[], None).is_err());
        provider.transport.fail_writes_with(Error::Timeout);
        let err = run_cases(&provider, &mut tester, &two_cases(), None).unwrap_err();
        assert!(format!("{err:#}").contains("active effect"));
    }

    #[test]
    fn parse_baseline_accepts_lighting_options() {
        let baseline = parse_baseline("--effect starry-night -c white -b blue -t slim").unwrap();
        assert_eq!(baseline.effect, Effect::StarryNight);
        assert_eq!(baseline.background, Some(Rgb::BLUE));
        assert_eq!(parse_baseline("").unwrap().effect, Effect::Static);
    }

    #[test]
    fn parse_baseline_rejects_bad_options_and_save() {
        assert!(parse_baseline("--effect sparkle").is_err());
        assert!(parse_baseline("--effect static --save").is_err());
        assert!(parse_baseline("-e static -m random").is_err());
    }

    #[test]
    fn describe_lists_relevant_options() {
        let wave = describe(&LightingSettings::factory_default());
        assert!(wave.starts_with("Rainbow wave, #ff0000"), "{wave}");
        assert!(wave.contains("50% brightness"));
        assert!(wave.contains("Normal speed"));
        assert!(wave.contains("left to right"));
        assert!(wave.contains("normal thickness"));
        let mut rain = LightingSettings::for_effect(Effect::RainDrop);
        rain.color_mode = ColorMode::Random;
        rain.background = Some(Rgb::BLUE);
        let rain = describe(&rain);
        assert!(rain.contains("random colors") && rain.contains("background #0000ff"));
        let stat = describe(&LightingSettings::for_effect(Effect::Static));
        assert!(!stat.contains("speed"), "{stat}");
        let cycle = describe(&LightingSettings::for_effect(Effect::ColorCycle));
        assert_eq!(cycle, "Color cycle, 100% brightness, Normal speed");
    }

    #[test]
    fn summary_counts_passes() {
        let outcomes = [
            Outcome {
                name: "a".into(),
                passed: true,
                note: None,
            },
            Outcome {
                name: "b".into(),
                passed: false,
                note: Some("why".into()),
            },
        ];
        assert_eq!(summary(&outcomes), "PASS  a\nFAIL  b: why\n1/2 passed");
    }

    fn profile_info(profile: u8) -> [u8; REPORT_LEN] {
        let info = Report::new(Wire::DeviceInfo, &[0, 0, 1, 2, 3, 0, 6, 0, profile]);
        info.unwrap().encode()
    }

    fn select_ack() -> [u8; REPORT_LEN] {
        ack(Wire::SelectProfile)
    }

    fn selected(provider: &MockProvider) -> Vec<u8> {
        let written = provider.transport.written().into_iter();
        written
            .filter(|raw| raw[..2] == Wire::SelectProfile.bytes())
            .map(|raw| raw[4])
            .collect()
    }

    #[test]
    fn other_profile_never_repeats_and_stays_in_one_to_five() {
        for start in 1..=PROFILE_COUNT {
            let other = other_profile(start);
            assert!(
                other != start && (1..PROFILE_COUNT).contains(&other),
                "{start}"
            );
        }
    }

    #[test]
    fn profile_cases_select_confirm_and_restore() {
        let provider = silent_provider(&[
            profile_info(2),
            select_ack(),
            profile_info(3), // profile-select
            select_ack(),
            profile_info(2), // restore
            select_ack(),
            profile_info(6), // profile-default
            select_ack(),
            profile_info(2), // restore
        ]);
        let mut tester = Script::new(&[true, true, true]);
        let filter = Some("profile-select,profile-default");
        let outcomes = run_profile_cases(&provider, &mut tester, filter).unwrap();
        assert!(outcomes.iter().all(|o| o.passed), "{outcomes:?}");
        assert_eq!(outcomes.len(), 3);
        assert_eq!(selected(&provider), [3, 2, 6, 2]);
        assert!(!provider
            .transport
            .written()
            .iter()
            .any(|raw| raw[..2] == Wire::Save.bytes()));
    }

    #[test]
    fn profile_case_fails_when_person_says_no_but_still_restores() {
        let provider = silent_provider(&[
            profile_info(1),
            select_ack(),
            profile_info(2),
            select_ack(),
            profile_info(1),
        ]);
        let mut tester = Script::new(&[false, true]);
        let outcomes = run_profile_cases(&provider, &mut tester, Some("profile-select")).unwrap();
        assert!(!outcomes[0].passed);
        assert!(outcomes[0]
            .note
            .as_deref()
            .unwrap()
            .contains("did not switch"));
        assert!(outcomes[1].passed);
        assert_eq!(selected(&provider), [2, 1]);
    }

    #[test]
    fn profile_case_fails_on_readback_mismatch() {
        let provider = silent_provider(&[
            profile_info(1),
            select_ack(),
            profile_info(1), // stays on 1 although 2 was requested
            select_ack(),
            profile_info(1),
        ]);
        let mut tester = Script::new(&[true]);
        let outcomes = run_profile_cases(&provider, &mut tester, Some("profile-select")).unwrap();
        assert!(!outcomes[0].passed);
        assert!(outcomes[0].note.as_deref().unwrap().contains("reports 1"));
    }

    #[test]
    fn profile_case_reports_rejection() {
        let provider =
            silent_provider(&[profile_info(1), rejection(), select_ack(), profile_info(1)]);
        let mut tester = Script::new(&[true]);
        let outcomes = run_profile_cases(&provider, &mut tester, Some("profile-select")).unwrap();
        assert!(outcomes[0]
            .note
            .as_deref()
            .unwrap()
            .contains("could not select"));
    }

    #[test]
    fn failed_restore_is_reported_and_stops() {
        let provider = silent_provider(&[
            profile_info(1),
            select_ack(),
            profile_info(2),
            select_ack(),
            profile_info(4), // restore lands elsewhere
        ]);
        let mut tester = Script::new(&[true]);
        let outcomes = run_profile_cases(&provider, &mut tester, Some("profile-select")).unwrap();
        let last = outcomes.last().unwrap();
        assert_eq!(last.name, "restore-profile");
        assert!(!last.passed);

        let provider = silent_provider(&[profile_info(1), select_ack(), profile_info(2)]);
        let mut tester = Script::new(&[true]);
        let err = run_profile_cases(&provider, &mut tester, Some("profile-select")).unwrap_err();
        assert!(format!("{err:#}").contains("restoring the starting profile"));
    }

    #[test]
    fn profile_default_uses_one_when_already_on_default() {
        let provider = silent_provider(&[
            profile_info(6),
            select_ack(),
            profile_info(1),
            select_ack(),
            profile_info(6),
        ]);
        let mut tester = Script::new(&[true, true]);
        let outcomes = run_profile_cases(&provider, &mut tester, Some("default")).unwrap();
        assert!(outcomes.iter().all(|o| o.passed), "{outcomes:?}");
        assert_eq!(selected(&provider), [1, 6]);
    }

    #[test]
    fn hotkey_case_detects_change() {
        let provider = silent_provider(&[
            profile_info(1),
            profile_info(3), // poll after the person pressed a hotkey
            select_ack(),
            profile_info(1),
        ]);
        let mut tester = Script::new(&[true, true, true]);
        let outcomes = run_profile_cases(&provider, &mut tester, Some("hotkey")).unwrap();
        assert!(outcomes[0].passed, "{outcomes:?}");
        assert_eq!(selected(&provider), [1]);
    }

    #[test]
    fn hotkey_case_failures() {
        // Person skips.
        let provider = silent_provider(&[profile_info(1), select_ack(), profile_info(1)]);
        let outcomes =
            run_profile_cases(&provider, &mut Script::new(&[false, true]), Some("hotkey")).unwrap();
        assert!(!outcomes[0].passed);
        // Profile did not change.
        let provider = silent_provider(&[
            profile_info(1),
            profile_info(1),
            select_ack(),
            profile_info(1),
        ]);
        let outcomes =
            run_profile_cases(&provider, &mut Script::new(&[true, true]), Some("hotkey")).unwrap();
        assert!(outcomes[0]
            .note
            .as_deref()
            .unwrap()
            .contains("not detected"));
        // Person disagrees with what was read.
        let provider = silent_provider(&[
            profile_info(1),
            profile_info(4),
            select_ack(),
            profile_info(1),
        ]);
        let outcomes = run_profile_cases(
            &provider,
            &mut Script::new(&[true, false, true]),
            Some("hotkey"),
        )
        .unwrap();
        assert!(!outcomes[0].passed);
        // Poll fails.
        let provider = silent_provider(&[profile_info(1)]);
        let err = run_profile_cases(&provider, &mut Script::new(&[true]), Some("hotkey"));
        assert!(err.is_err(), "restore also fails without replies");
    }

    #[test]
    fn profile_run_preconditions() {
        let mut tester = Script::default();
        assert!(run_profile_cases(&MockProvider::default(), &mut tester, None).is_err());
        let provider = MockProvider::with_device();
        assert!(run_profile_cases(&provider, &mut tester, Some("nothing")).is_err());
        let provider = silent_provider(&[]);
        let err = run_profile_cases(&provider, &mut tester, None).unwrap_err();
        assert!(format!("{err:#}").contains("active profile"));
        let mut asleep = profile_info(1);
        asleep[11] = 0xFF;
        let provider = silent_provider(&[asleep]);
        let err = run_profile_cases(&provider, &mut tester, None).unwrap_err();
        assert!(err.to_string().contains("asleep"));
    }

    fn touchbar_run(
        mock: &falchion_core::MockTransport,
        answers: &[bool],
        filter: Option<&str>,
    ) -> Vec<Outcome> {
        let provider = MockProvider {
            transport: mock.clone(),
            ..MockProvider::with_device()
        };
        run_touchbar_cases(&provider, &mut Script::new(answers), filter).unwrap()
    }

    fn touchbar_values(mock: &falchion_core::MockTransport) -> Vec<u8> {
        mock.written().iter().map(|w| w[4]).collect()
    }

    #[test]
    fn touchbar_case_names_are_all_defined() {
        for name in TOUCHBAR_CASES {
            assert!(touchbar_case(name).is_some(), "{name}");
        }
        assert!(touchbar_case("nope").is_none());
    }

    #[test]
    fn touchbar_cases_change_confirm_and_restore() {
        let mock = falchion_core::MockTransport::echoing();
        let outcomes = touchbar_run(&mock, &[true, true], None);
        assert_eq!(outcomes.len(), 3);
        assert!(outcomes.iter().all(|o| o.passed), "{outcomes:?}");
        assert_eq!(touchbar_values(&mock), [0, 1, 1], "full, battery, restore");
        assert!(mock.written().iter().all(|w| w[..2] == [0x51, 0x0A]));
    }

    #[test]
    fn touchbar_no_answer_fails_but_still_restores() {
        let mock = falchion_core::MockTransport::echoing();
        let outcomes = touchbar_run(&mock, &[false], Some("lighting"));
        assert!(!outcomes[0].passed);
        assert!(outcomes[0].note.as_deref().unwrap().contains("did not"));
        assert!(outcomes[1].passed);
        assert_eq!(touchbar_values(&mock), [0, 1]);
    }

    #[test]
    fn touchbar_apply_failure_is_reported_and_restore_attempted() {
        let mock = falchion_core::MockTransport::new();
        let outcomes = touchbar_run(&mock, &[], Some("lighting"));
        assert!(!outcomes[0].passed);
        assert!(outcomes[0]
            .note
            .as_deref()
            .unwrap()
            .contains("could not apply"));
        assert!(!outcomes[1].passed);
        assert!(outcomes[1]
            .note
            .as_deref()
            .unwrap()
            .contains("restore failed"));
        assert_eq!(touchbar_values(&mock), [0, 1]);
    }

    #[test]
    fn touchbar_run_preconditions() {
        let mut tester = Script::default();
        assert!(run_touchbar_cases(&MockProvider::default(), &mut tester, None).is_err());
        let provider = MockProvider::with_device();
        assert!(run_touchbar_cases(&provider, &mut tester, Some("nothing")).is_err());
    }

    fn keys_provider(effect: u8) -> (MockProvider, falchion_core::MockTransport) {
        let provider = provider_with_effect(effect);
        let mock = provider.transport.clone();
        (provider, mock)
    }

    fn direct_reports(mock: &falchion_core::MockTransport) -> usize {
        let written = mock.written();
        written.iter().filter(|w| w[..2] == [0xC0, 0x81]).count()
    }

    #[test]
    fn keys_case_names_are_all_defined() {
        let dir = std::env::temp_dir();
        for name in KEYS_CASES {
            let (map, expect) = keys_case(name, &dir).unwrap_or_else(|| panic!("{name}"));
            assert!(!map.is_empty() && !expect.is_empty(), "{name}");
        }
        assert!(keys_case("nope", &dir).is_none());
        let (all, _) = keys_case("keys-all-white", &dir).unwrap();
        assert_eq!(all.len(), 68);
        let (numbers, _) = keys_case("keys-numbers", &dir).unwrap();
        assert_eq!(numbers.len(), 10);
    }

    #[test]
    fn keys_file_case_fails_cleanly_in_an_unwritable_dir() {
        let missing = std::env::temp_dir().join("falchion-no-such-dir").join("x");
        assert!(keys_case("keys-file", &missing).is_none());
    }

    #[test]
    fn keys_cases_apply_confirm_and_restore_the_effect() {
        let (provider, mock) = keys_provider(4);
        let mut tester = Script::new(&[true; 7]);
        let outcomes = run_keys_cases(&provider, &mut tester, None, None).unwrap();
        assert_eq!(outcomes.len(), 7);
        assert!(outcomes.iter().all(|o| o.passed), "{outcomes:?}");
        let written = mock.written();
        let last = written.last().unwrap();
        assert_eq!(last[..3], [0x51, 0x2C, 4], "restores the wave effect");
        assert!(direct_reports(&mock) >= 6);
        assert!(written.iter().all(|w| w[..2] != Wire::Save.bytes()));
    }

    #[test]
    fn keys_no_answer_fails_but_still_restores() {
        let (provider, mock) = keys_provider(0);
        let mut tester = Script::new(&[false, true]);
        let outcomes = run_keys_cases(&provider, &mut tester, Some("wasd"), None).unwrap();
        assert!(!outcomes[0].passed);
        assert!(outcomes[0].note.as_deref().unwrap().contains("wrong"));
        assert!(outcomes[1].passed);
        assert_eq!(mock.written().last().unwrap()[2], 0);
        // Person says the restore looks wrong.
        let (provider, _) = keys_provider(0);
        let outcomes = run_keys_cases(
            &provider,
            &mut Script::new(&[true, false]),
            Some("wasd"),
            None,
        )
        .unwrap();
        assert!(!outcomes[1].passed);
        assert!(outcomes[1]
            .note
            .as_deref()
            .unwrap()
            .contains("FALCHION_BASELINE"));
    }

    #[test]
    fn keys_from_direct_mode_blanks_every_key_afterwards() {
        let (provider, mock) = keys_provider(15);
        let mut tester = Script::new(&[true, true]);
        let outcomes = run_keys_cases(&provider, &mut tester, Some("wasd"), None).unwrap();
        assert!(outcomes.iter().all(|o| o.passed));
        assert!(tester
            .said
            .iter()
            .any(|m| m.contains("cannot be read back")));
        // Each frame covers all 68 keys in 5 reports: wasd, then blanking.
        assert_eq!(direct_reports(&mock), 10);
    }

    #[test]
    fn keys_uses_the_given_baseline() {
        let (provider, mock) = keys_provider(15);
        let baseline = parse_baseline("--effect static --color red").unwrap();
        let mut tester = Script::new(&[true, true]);
        run_keys_cases(&provider, &mut tester, Some("wasd"), Some(baseline)).unwrap();
        assert_eq!(mock.written().last().unwrap()[..3], [0x51, 0x2C, 0]);
    }

    #[test]
    fn keys_apply_and_restore_failures_are_reported() {
        let provider = provider_with_effect(4);
        let mock = provider.transport.clone();
        let outcomes = run_keys_cases(
            &MockProvider {
                transport: falchion_core::MockTransport::new(),
                ..MockProvider::with_device()
            },
            &mut Script::default(),
            None,
            None,
        );
        assert!(outcomes.is_err(), "no status reply");
        drop(mock);
        // Status works but nothing acknowledges afterwards.
        let silent = falchion_core::MockTransport::new();
        let reply = Report::new(Wire::DeviceInfo, &[0, 0, 1, 2, 3, 0, 6, 4, 1]).unwrap();
        silent.queue_response(&reply);
        let provider = MockProvider {
            transport: silent,
            ..MockProvider::with_device()
        };
        let outcomes =
            run_keys_cases(&provider, &mut Script::default(), Some("wasd"), None).unwrap();
        assert!(outcomes[0]
            .note
            .as_deref()
            .unwrap()
            .contains("could not apply"));
        assert!(outcomes[1]
            .note
            .as_deref()
            .unwrap()
            .contains("restore failed"));
    }

    #[test]
    fn keys_run_preconditions() {
        let mut tester = Script::default();
        let none = MockProvider::default();
        assert!(run_keys_cases(&none, &mut tester, None, None).is_err());
        let provider = MockProvider::with_device();
        assert!(run_keys_cases(&provider, &mut tester, Some("nothing"), None).is_err());
    }

    #[test]
    fn filter_names_matches_terms() {
        assert_eq!(filter_names(&PROFILE_CASES, None).len(), 3);
        assert_eq!(
            filter_names(&PROFILE_CASES, Some("hotkey")),
            ["profile-hotkey"]
        );
        assert!(filter_names(&PROFILE_CASES, Some(",")).is_empty());
    }

    #[test]
    fn stdio_tester_reads_yes_no_and_reprompts() {
        let input = b"maybe\nYES\nn\n" as &[u8];
        let mut output = Vec::new();
        let mut tester = StdioTester::new(input, &mut output);
        assert!(tester.ask("ok?"));
        assert!(!tester.ask("ok?"));
        assert!(!tester.ask("ok?"), "end of input counts as no");
        tester.say("bye");
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("Please answer y or n."));
        assert!(text.ends_with("bye\n"));
    }

    /// A stateful fake keyboard for the power commands.
    #[derive(Debug, Clone)]
    struct FakeKeyboard {
        state: std::rc::Rc<std::cell::RefCell<FakeState>>,
    }

    #[derive(Debug)]
    struct FakeState {
        sleep: u8,
        saving: u8,
        threshold: u8,
        battery: u8,
        /// Ignore set commands (read-back will not change).
        ignore_sets: bool,
        /// Reject writes to this command.
        reject: Option<[u8; 2]>,
        pending: VecDeque<[u8; REPORT_LEN]>,
        writes: Vec<[u8; 5]>,
    }

    impl FakeKeyboard {
        fn new(battery: u8) -> Self {
            Self {
                state: std::rc::Rc::new(std::cell::RefCell::new(FakeState {
                    sleep: 2,
                    saving: 0,
                    threshold: 0,
                    battery,
                    ignore_sets: false,
                    reject: None,
                    pending: VecDeque::new(),
                    writes: Vec::new(),
                })),
            }
        }

        fn settings(&self) -> (u8, u8, u8) {
            let s = self.state.borrow();
            (s.sleep, s.saving, s.threshold)
        }

        fn writes(&self) -> Vec<[u8; 5]> {
            self.state.borrow().writes.clone()
        }
    }

    impl falchion_core::Transport for FakeKeyboard {
        fn write(&mut self, report: &[u8; REPORT_LEN]) -> falchion_core::Result<()> {
            let mut s = self.state.borrow_mut();
            let command = [report[0], report[1]];
            s.writes.push(report[..5].try_into().unwrap());
            if s.reject == Some(command) {
                let mut raw = [0u8; REPORT_LEN];
                raw[..2].copy_from_slice(&REJECTED);
                s.pending.push_back(raw);
                return Ok(());
            }
            let mut reply = *report;
            match command {
                c if c == Wire::PowerInfo.bytes() => {
                    reply[5] = s.battery / 10;
                    reply[6] = s.sleep;
                    reply[7] = s.saving;
                    reply[9] = s.threshold;
                    reply[10] = s.battery;
                }
                c if s.ignore_sets => assert_ne!(c, Wire::PowerInfo.bytes()),
                c if c == Wire::SetSleepTimeout.bytes() => s.sleep = report[4],
                c if c == Wire::SetPowerSaving.bytes() => s.saving = report[4],
                c if c == Wire::SetLowBattery.bytes() => s.threshold = report[4],
                _ => {}
            }
            s.pending.push_back(reply);
            Ok(())
        }

        fn read(&mut self, _timeout_ms: i32) -> falchion_core::Result<[u8; REPORT_LEN]> {
            let next = self.state.borrow_mut().pending.pop_front();
            next.ok_or(Error::Timeout)
        }
    }

    struct FakeProvider(FakeKeyboard);

    impl DeviceProvider for FakeProvider {
        type Transport = FakeKeyboard;

        fn list(&self) -> falchion_core::Result<Vec<falchion_core::DeviceInfo>> {
            let mut devices = MockProvider::with_device().list()?;
            for device in &mut devices {
                device.connection = falchion_core::ConnectionKind::Wireless;
            }
            Ok(devices)
        }

        fn open(&self, _: &falchion_core::DeviceInfo) -> falchion_core::Result<FakeKeyboard> {
            Ok(self.0.clone())
        }
    }

    /// Like [`FakeProvider`] but reports the keyboard as wired.
    struct WiredProvider(FakeKeyboard);

    impl DeviceProvider for WiredProvider {
        type Transport = FakeKeyboard;

        fn list(&self) -> falchion_core::Result<Vec<falchion_core::DeviceInfo>> {
            MockProvider::with_device().list()
        }

        fn open(&self, _: &falchion_core::DeviceInfo) -> falchion_core::Result<FakeKeyboard> {
            Ok(self.0.clone())
        }
    }

    fn power_run(
        fake: &FakeKeyboard,
        answers: &[bool],
        filter: Option<&str>,
    ) -> (Vec<Outcome>, Script) {
        let mut tester = Script::new(answers);
        let outcomes = run_power_cases(&FakeProvider(fake.clone()), &mut tester, filter).unwrap();
        (outcomes, tester)
    }

    #[test]
    fn power_cases_are_skipped_when_wired() {
        let fake = FakeKeyboard::new(40);
        let mut tester = Script::new(&[]);
        let outcomes = run_power_cases(&WiredProvider(fake.clone()), &mut tester, None).unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(outcomes[0].name, "power-wired");
        assert!(outcomes[0].passed);
        assert!(outcomes[0].note.as_deref().unwrap().contains("wired"));
        assert!(tester.said.iter().any(|s| s.contains("dongle")));
        // Nothing but the read-only baseline query reached the keyboard.
        assert!(!fake
            .writes()
            .iter()
            .any(|w| w[..2] == Wire::SetSleepTimeout.bytes()
                || w[..2] == Wire::SetPowerSaving.bytes()
                || w[..2] == Wire::SetLowBattery.bytes()));
    }

    #[test]
    fn power_case_names_are_all_defined() {
        for name in POWER_CASES {
            assert!(
                power_case(name, PowerSettings::default()).is_some(),
                "{name}"
            );
        }
        assert!(power_case("nope", PowerSettings::default()).is_none());
    }

    #[test]
    fn power_sleep_case_applies_confirms_and_restores() {
        let fake = FakeKeyboard::new(80);
        let (outcomes, tester) = power_run(&fake, &[true], Some("sleep-1min"));
        assert!(outcomes.iter().all(|o| o.passed), "{outcomes:?}");
        assert_eq!(outcomes.len(), 2);
        assert_eq!(fake.settings(), (2, 0, 0), "baseline restored");
        let sleeps: Vec<u8> = fake
            .writes()
            .iter()
            .filter(|w| w[..2] == Wire::SetSleepTimeout.bytes())
            .map(|w| w[4])
            .collect();
        assert_eq!(sleeps, [0, 2], "set 1 min, then restore 3 min");
        assert!(tester.said.iter().any(|s| s.contains("1 minute")));
        assert!(!fake.writes().iter().any(|w| w[..2] == Wire::Save.bytes()));
    }

    #[test]
    fn power_case_fails_when_person_says_no_but_restores() {
        let fake = FakeKeyboard::new(80);
        let (outcomes, _) = power_run(&fake, &[false], Some("sleep-1min"));
        assert!(!outcomes[0].passed);
        assert!(outcomes[0]
            .note
            .as_deref()
            .unwrap()
            .contains("did not behave"));
        assert!(outcomes[1].passed);
        assert_eq!(fake.settings(), (2, 0, 0));
    }

    #[test]
    fn power_sleep_never_is_skippable() {
        let fake = FakeKeyboard::new(80);
        let (outcomes, _) = power_run(&fake, &[false], Some("sleep-never"));
        assert!(outcomes[0].passed);
        assert!(outcomes[0].note.as_deref().unwrap().contains("skipped"));
        assert!(!fake
            .writes()
            .iter()
            .any(|w| w[..2] == Wire::SetSleepTimeout.bytes() && w[4] == 255));
        let (outcomes, _) = power_run(&fake, &[true, true], Some("sleep-never"));
        assert!(outcomes.iter().all(|o| o.passed && o.note.is_none()));
        assert_eq!(fake.settings(), (2, 0, 0));
    }

    #[test]
    fn power_low_battery_cases_set_threshold_and_mode() {
        let fake = FakeKeyboard::new(40);
        let filter = Some("low-battery");
        let (outcomes, tester) = power_run(&fake, &[true, true], filter);
        assert!(outcomes.iter().all(|o| o.passed), "{outcomes:?}");
        assert_eq!(outcomes.len(), 3);
        let writes = fake.writes();
        let saving: Vec<u8> = writes
            .iter()
            .filter(|w| w[..2] == Wire::SetPowerSaving.bytes())
            .map(|w| w[4])
            .collect();
        assert_eq!(saving, [1, 0, 2, 0]);
        assert!(writes
            .iter()
            .any(|w| w[..2] == Wire::SetLowBattery.bytes() && w[4] == 5));
        assert!(tester.said.iter().any(|s| s.contains("touch bar")));
        assert_eq!(fake.settings(), (2, 0, 0));
    }

    #[test]
    fn power_low_battery_cases_skip_on_a_full_battery() {
        let fake = FakeKeyboard::new(50);
        let (outcomes, _) = power_run(&fake, &[], Some("low-battery"));
        assert!(outcomes[0]
            .note
            .as_deref()
            .unwrap()
            .contains("battery is at 50%"));
        assert!(outcomes.iter().all(|o| o.passed));
        assert!(!fake
            .writes()
            .iter()
            .any(|w| w[..2] == Wire::SetLowBattery.bytes() && w[4] == 5));
    }

    #[test]
    fn power_readback_mismatch_fails_without_asking() {
        let fake = FakeKeyboard::new(80);
        fake.state.borrow_mut().ignore_sets = true;
        let (outcomes, tester) = power_run(&fake, &[true], Some("sleep-1min"));
        assert!(!outcomes[0].passed);
        assert!(outcomes[0].note.as_deref().unwrap().contains("read back"));
        assert!(
            !tester.said.iter().any(|s| s.contains("1 minute")),
            "no prompt"
        );
    }

    #[test]
    fn power_rejection_is_a_failure_and_stops_on_failed_restore() {
        let fake = FakeKeyboard::new(80);
        fake.state.borrow_mut().reject = Some(Wire::SetSleepTimeout.bytes());
        let (outcomes, _) = power_run(&fake, &[true], Some("sleep-1min"));
        assert!(outcomes[0]
            .note
            .as_deref()
            .unwrap()
            .contains("could not apply"));
        // The restore is rejected too, so the run stops with a restore failure.
        assert_eq!(outcomes.len(), 2);
        assert_eq!(outcomes[1].name, "power-restore");
        assert!(!outcomes[1].passed);
        assert!(outcomes[1]
            .note
            .as_deref()
            .unwrap()
            .contains("restore failed"));
    }

    #[test]
    fn power_run_preconditions() {
        let fake = FakeKeyboard::new(80);
        let mut tester = Script::new(&[]);
        let provider = FakeProvider(fake.clone());
        assert!(run_power_cases(&provider, &mut tester, Some("zzz")).is_err());
        assert!(run_power_cases(&MockProvider::default(), &mut tester, None).is_err());
        // No reply to the baseline read.
        let silent = silent_provider(&[]);
        assert!(run_power_cases(&silent, &mut tester, None).is_err());
    }
}
