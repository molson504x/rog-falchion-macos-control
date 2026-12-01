# Plan: power settings

Status: implemented. Deviations from the first draft are listed under "As built".

## Goal
Read and change the wireless power settings (sleep timeout, low-battery threshold, power-saving mode) from the CLI (`falchion power ...`) and the GUI, and show battery state. Settings apply to the whole device, not per profile.

## Current knowledge
All ✓ tested on hardware (PROTOCOL.md "Commands", "Replies", "Hardware test results"):
- `51 38 00 00 <v>` sleep timer: 0-4 = 1, 2, 3, 5, 10 min; 255 = never. Read back at `12 01` `data[6]`.
- `51 39 00 00 <v>` power saving: 0 off, 1 lights turn off, 2 lights dim. Read back at `data[7]`.
- `51 3A 00 00 <v>` low-battery threshold: 0 never, 1-5 = 10-50%. Read back at `data[9]`. Not range-checked by the keyboard, so we must check.
- `12 01` also gives battery level (`data[5]` tens, `data[10]` %), charging (`data[8]`), voltage mV (`data[11..12]` LE). Works wired and wireless.
- Rejections reply `FF AA`. `51 37` is unsupported (do not use). Defaults: sleep 3 min (option 2).
- Do not send `50 55` for these: the set commands persist on their own (tests changed and restored them without a save).

## Design
New file `falchion-core/src/power.rs`, re-exported from `lib.rs`:
- `SleepTimeout { Minutes1, Minutes2, Minutes3, Minutes5, Minutes10, Never }` with `code() -> u8`, `from_code(u8) -> Option<Self>`, `minutes() -> Option<u8>`, `ALL`, `Display` (`3 min`/`never`), `FromStr` (`1`,`2`,`3`,`5`,`10`,`never`).
- `LowBatteryThreshold(u8)`: percent, newtype with `new(percent) -> Result<Self>` (0 = never, or 10/20/30/40/50, else `Error::InvalidSetting`; reuse the existing error variant `Brightness::new` uses), `percent()`, `code()` (percent/10), `from_code(u8) -> Option<Self>`, `NEVER`.
- `PowerSaving { Off, TurnOff, Dim }` with `code()`, `from_code()`, `ALL`, `Display`, `FromStr` (`off|lights-off|dim`).
- `PowerSettings { sleep: SleepTimeout, low_battery: LowBatteryThreshold, saving: PowerSaving }`.
- `PowerStatus { settings: PowerSettings, battery_percent: u8, battery_level: u8, charging: bool, voltage_mv: u16 }`.
- `parse_power_info(&Report) -> Result<PowerStatus>`: checks command is `12 01` (else `MalformedReport`), maps unknown codes in `data[6]/[7]/[9]` to `MalformedReport`.

`protocol.rs`: add `Command::{PowerInfo [12 01], SetSleepTimeout [51 38], SetPowerSaving [51 39], SetLowBattery [51 3A]}`, extend `Command::ALL` (size 3 -> 7; other planned features also extend it, so merge by hand). Constructors: `Report::power_info()`, `Report::set_sleep_timeout(SleepTimeout)`, `Report::set_power_saving(PowerSaving)`, `Report::set_low_battery(LowBatteryThreshold)`; each puts `[0, 0, code]` as args (value at `data[4]`).

`keyboard.rs`: `power_status() -> Result<PowerStatus>`, `set_sleep_timeout`, `set_power_saving`, `set_low_battery`, and `apply_power(&PowerSettings)` (sends the three in order sleep, saving, threshold; stops at first error). All use `transact`.

CLI (`falchion-cli/src/lib.rs`): `Command::Power(PowerArgs)`:
- `falchion power` (or `power show`): prints battery %, charging, voltage, then sleep / saving / low-battery.
- `falchion power set [--sleep 1|2|3|5|10|never] [--saving off|lights-off|dim] [--low-battery never|10|20|30|40|50]`; at least one option required (clap `required = true` via arg group), unspecified settings are left alone. Prints the values read back.

GUI: `worker::Request::ReadPower`, `Request::ApplyPower(PowerSettings)`; `Response::Power(Result<PowerStatus>)`, `Response::PowerApplied(Result<PowerStatus>)` (the apply handler re-reads `12 01` and returns it). `state.rs`: `power: Option<PowerStatus>`, `power_draft: PowerSettings`, `power_error`, `power_busy`; methods `request_power()`, `apply_power()`, `handle_power_response()`; read power after a successful refresh. `app.rs`: collapsible "Power" section: battery label (% and charging), combo boxes for sleep timeout, power-saving mode and low-battery threshold, Apply button (disabled while busy or draft equals device values). Never call the provider on the GUI thread.

## Tasks
1. `power.rs` types + parser + unit tests; wire into `lib.rs`.
2. `protocol.rs` commands and Report constructors; `keyboard.rs` methods.
3. CLI `power` subcommand and output formatting (pure functions, testable with `MockProvider`).
4. Worker requests/responses; `state.rs` logic; `app.rs` controls.
5. `hwtest.rs`: `power_cases()`, plus `tests/hardware_power.rs` (`#[ignore]`, same pattern as lighting) and a `make hw-test` entry.
6. Build, `cargo test`, clippy, copy binaries to `dist/`; docs.

## Tests
Unit (positive and negative):
- Each enum: `code`/`from_code` round trip; unknown code -> `None`; `FromStr` rejects `7`, `""`, `soon`.
- `LowBatteryThreshold::new`: 0, 10..50 ok; 5, 15, 60, 255 -> error.
- Report constructors: exact bytes (`51 38 00 00 04` for 10 min, `51 38 00 00 FF` never; `51 39 00 00 02`; `51 3A 00 00 05`); `power_info` is `12 01`.
- `parse_power_info`: sample reply (battery 40%, sleep 2, saving 2, threshold 5, charging, `C4 0E` = 3780 mV); wrong command -> error; bad sleep/saving/threshold code -> error.
- Keyboard: each setter writes the right report and succeeds on echo; `FF AA` -> error; transport write/read error propagates; `apply_power` stops at the first failure (later reports not written).
- CLI: `power` output; `set` with each option; `set` with no options, invalid sleep, invalid threshold, invalid saving are clap errors; no keyboard -> error.
- Worker: `ReadPower`, `ApplyPower` with `MockProvider` (success, no device, rejection). State: draft/dirty tracking, error shown on failed response, busy flag cleared.

Hardware (`hwtest::power_cases`, run via `make hw-test`; wireless or wired). Each case reads the baseline with `12 01`, applies, asks the person to confirm, then restores the baseline values (not defaults); no save:
- Sleep 1 min: "lights go off after about a minute idle; any key wakes".
- Sleep never: keys stay lit past 2 minutes (skippable; slow).
- Threshold 50% with power saving lights-off, on a battery below 50%: "main lighting off, touch bar flashes red". Skip with a message if battery is at or above 50%.
- Same with power saving dim: "keys dimmed, not off".
- Read-back: after each set, `12 01` must show the new value (automatic failure, no prompt).
- Final: all three settings equal the baseline.

## Docs to update
`USER-GUIDE.md` (power section, CLI and GUI), `README.md` feature list, `docs/FEATURES.md` Power table (App column: Yes), `docs/DEVELOPMENT.md` hardware tests (`power` cases, env filter), `docs/ARCHITECTURE.md` only if the module list changes (add `power`).

## Open questions
- Does lowering the threshold or timeout take effect while wired? Tests showed read-back changes, but visible behaviour was only verified on battery. The hardware cases say so.
- Armoury Crate blocks lighting changes while power saving is on (FEATURES.md); we do not. Left as is.
- Threshold values other than 0-5 are accepted by the keyboard; we restrict to documented steps.
- `12 01` `data[4]` is unknown and ignored.

## As built
- Threshold errors use `Error::UnknownValue` (`unknown low-battery threshold '15'`), not `OutOfRange`, because the valid set is steps of 10, not a range. `SleepTimeout`/`LowBatteryThreshold` derive `Default` (3 min / never); `PowerSaving::name()`/`label()` and `LowBatteryThreshold::all()` serve the CLI and GUI.
- `falchion power set` sends only the options given (not `apply_power`), then prints the `12 01` read-back. `apply_power` is used by the GUI worker and the hardware tests.
- GUI has no separate `power_busy`: power requests reuse the shared `busy` flag. The battery is read once after each refresh that finds an awake keyboard (`take_power_request`); a background read does not overwrite unapplied draft edits.
- Hardware cases: `power-sleep-1min`, `power-sleep-never` (asks first), `power-low-battery-lights-off`, `power-low-battery-dim` (skipped at 50% battery or more) in `tests/hardware_power.rs`; read-back mismatches fail without asking, restore uses the values read at the start. The unit tests use a stateful fake keyboard.
- Not verified on hardware by the implementer: the hardware cases only compile-checked.
