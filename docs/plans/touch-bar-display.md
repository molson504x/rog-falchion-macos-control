# Plan: touch bar display mode

Status: implemented (hardware cases compile-checked only). The CLI uses `FromStr` rather than `ValueEnum`; the hardware test lives in `tests/hardware_touchbar.rs`.

## Goal
Let the user choose what the touch bar LED strip shows: the battery gauge or a strip that follows the lighting effect. CLI `falchion touchbar`, plus a GUI section.

## Current knowledge
- `51 0A 00 00 <v>` is tested on hardware: 1 = battery gauge (default), 0 = follows the lighting effect (hardware test showed it mimics the active effect, not a fixed red strip). The keyboard echoes it (PROTOCOL.md, Commands, "Touch bar display"; Hardware test results, "Touch bar display").
- The mode **cannot be read back**: `52 0A` → `FF AA`, and `12 02` did not change (PROTOCOL.md, "Read-back probes", "Touch bar info"). The app can only remember what it last sent, and the default is 1.
- The full-strip colour is unknown (*?: the lighting colour*). Whether `50 55` persists the mode is untested.
- Do not use `51 0C` (no visible effect).

## Design
**core `protocol.rs`**
- `Command::TouchBarDisplay` = `[0x51, 0x0A]`; add it to `Command::ALL` (the array length becomes 4+; other planners also edit `ALL`, so merge carefully).
- `Report::set_touch_bar_display(mode: TouchBarDisplay) -> Self` builds `51 0A 00 00 <v>`.

**core `touchbar.rs`** (new, re-exported from `lib.rs`)
- `enum TouchBarDisplay { BatteryGauge, FollowLighting }` with `value() -> u8` (1 / 0), `from_value(u8) -> Result<Self>` (anything but 0 or 1 is `Error::UnknownValue`), `name()` ("battery" / "lighting"), `FromStr` (case-insensitive; accepts "battery", "lighting", and "full" as an alias), `Display`, and `ALL`.

**core `keyboard.rs`**
- `Keyboard::set_touch_bar_display(&mut self, mode) -> Result<()>`. It sends the report and checks the echo the same way `apply_lighting` does, so a `FF AA` reply becomes the existing rejection error.

**CLI** (`falchion-cli/src/lib.rs`)
- `falchion touchbar <battery|full> [--save]`. Prints "Touch bar: battery gauge" or "follows lighting". `--save` sends `50 55` afterwards. It is documented as experimental, because persistence is untested.
- A clap `ValueEnum` or `FromStr` error covers a bad mode.

**GUI**
- `worker::Request::SetTouchBar(TouchBarDisplay)`, `Response::TouchBarSet { mode, result }`.
- `state.rs`: `touch_bar: TouchBarDisplay` (default `BatteryGauge`, shown as "last sent, not read back"), `set_touch_bar(mode) -> Request`, and `apply_response` updates the field only on success and otherwise sets the status/error message.
- `app.rs`: a "Touch bar" group with two radio buttons (Battery gauge / Follows lighting) that call `state.set_touch_bar` and send the request via the worker. The controls are disabled with no device. They never call a provider directly.

## Tasks
1. Core: enum, `Command`, `Report` constructor, `Keyboard` method, unit tests.
2. CLI subcommand and tests.
3. GUI worker request/response, state, controls and tests.
4. Hardware cases in `hwtest.rs`, wired into `tests/hardware_lighting.rs`.
5. Docs. Then `cargo test`, `cargo build --release`, and copy the binary to `dist/`.

## Tests
- **Core, positive**: the report bytes are `51 0A 00 00 01` and `… 00`; `value`/`from_value` round-trip; the parsing is case-insensitive; `Command::from_bytes([0x51, 0x0A])` works; `set_touch_bar_display` succeeds against a mock that echoes.
- **Core, negative**: `from_value(2)` and `from_value(255)` fail; parsing "blue" and "" fails; a mock replying `FF AA` gives the rejection error; a mock timeout gives a timeout error; a mismatched echo is an error.
- **CLI, positive**: `touchbar lighting` sends one `51 0A … 00` report; `--save` sends `51 0A` then `50 55`. **Negative**: a bad mode is a clap error; with no device the exit is an error; a rejected reply returns an error and `50 55` is not sent.
- **GUI**: state changes after a success response and does not change on an error response; the request carries the right mode; the worker test with `MockProvider` returns `TouchBarSet`.
- **Hardware** (interactive, compile-checked only). The baseline is assumed to be BatteryGauge, because the mode cannot be read; say so in the prompt. Cases: (1) follow lighting → ask "does the strip mimic the keyboard lighting?"; (2) battery gauge → ask "does it show the battery level again?". A "no" answer means failure. Always restore with `01` at the end, even on failure or error.

## Docs to update
USER-GUIDE.md (touchbar command, GUI group, "cannot be read back, default is battery gauge"), FEATURES.md (the touch bar display row: implemented), README.md (feature list), DEVELOPMENT.md (new hardware cases), ARCHITECTURE.md only if the module list changes.

## Open questions
- Does `50 55` persist the mode across a power cycle? Test it, then document the result in PROTOCOL.md.
- Resolved: mode 0 follows the lighting effect.
- Because the mode cannot be read, the GUI may show a stale value after another tool changes it. Accepted and documented.
