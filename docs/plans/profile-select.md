# Plan: profile-select

## Goal
Select onboard profile 1-6 from the CLI and GUI, and notice when the user switches profile with the Fn+A/S/D/F/G hotkeys by polling the active profile.

## Current knowledge
- Select: `51 00 00 00 <n>`, n = 1-6 (6 = default profile); 7 gives `FF AA`. Tested ([PROTOCOL.md "Commands"](../PROTOCOL.md#commands-1), [test results](../PROTOCOL.md#hardware-test-results): profiles 2->1, 3-7, 0).
- `n` = 0 changes nothing; reply `data[4]` = active profile. `12 00` `data[10]` also reports it ([Replies](../PROTOCOL.md#replies)). `DeviceStatus.profile` already parses it.
- Hotkeys are handled on the keyboard; `43 02` key events never arrive, so polling is the only detection method ([FEATURES.md](../FEATURES.md#device-and-profiles)).
- Selecting loads that profile's stored lighting, so the active effect changes too. Unsaved live changes are lost on switch (selecting does not save).

## Design
**core**
- `protocol.rs`: `Command::SelectProfile` (`[0x51, 0x00]`, add to `ALL`); `Report::select_profile(n: u8) -> Result<Report>` (args `[0, 0, n]`, validates 1..=6); `pub const PROFILE_COUNT: u8 = 6`.
- `error.rs`: `Error::InvalidProfile(u8)` ("profile {0} is out of range (1-6)").
- `keyboard.rs`: `select_profile(&mut self, n: u8) -> Result<DeviceStatus>` sends the select, then returns `status()` so callers see the new effect; `active_profile(&mut self) -> Result<u8>` (via `status()`, no side effects).
- `Report::acknowledges` must accept the echo (command bytes `51 00`); verify it does not confuse it with other `51 xx`.

**CLI** (`falchion-cli/src/lib.rs`): new `Command::Profile(ProfileArgs)` with subcommands:
- `falchion profile` / `falchion profile show`: print `Profile: N`.
- `falchion profile select <1-6>`: prints `Selected profile N (effect: X)`. clap `value_parser!(u8).range(1..=6)` plus core validation.
- `falchion profile watch [--interval-ms 500]`: polls `active_profile`, prints a line on each change until Ctrl-C; `watch_loop` takes a poll count / sleep fn so tests stay finite.

**GUI**
- `worker.rs`: `Request::SelectProfile(u8)` and `Request::PollProfile`; `Response::ProfileSelected { result: Result<DeviceStatus> }` and `Response::Polled(Result<DeviceStatus>)`. Both open the device on the worker thread only.
- `state.rs`: `select_profile_request(n)` (None if n out of range or already active), `on_response` updates `keyboard.profile`; when the profile changed (selected or hotkey), set `selected effect` from the new status and show `Info("Profile N active")`; poll errors set no error toast (keep quiet while asleep). `should_poll(idle, now)` helper returning true every ~2 s while idle and a keyboard is present.
- `app.rs`: row of 6 selectable buttons "1".."5","Default" (highlight active), disabled while busy; a repaint timer (`ctx.request_repaint_after(2s)`) sends `PollProfile` when `should_poll`.

## Tasks
1. Core: command, report constructor, error, Keyboard methods + tests.
2. CLI: `profile` subcommands, `watch` loop + tests.
3. GUI: worker requests/responses, state logic, controls, polling.
4. Hardware test cases (`hwtest.rs`, new `tests/hardware_profile.rs`, `make hw-test` target untouched unless needed).
5. Docs; `cargo test`, clippy, build, refresh `dist/`.

## Tests
Unit (positive and negative):
- `Report::select_profile(1..=6)` bytes are `51 00 00 00 n`; 0 and 7 return `InvalidProfile`, nothing written.
- `Keyboard::select_profile`: echo then status parsed (mock); `FF AA` rejection gives `Rejected`; write failure and timeout propagate; invalid n never touches the transport.
- `active_profile` returns `data[10]`; short or garbage reply errors.
- CLI: parse `profile select 3`; reject `0`, `7`, `abc`, missing arg; output text; no keyboard gives `DeviceNotFound`; `watch` prints only on change, stops after N polls, propagates errors.
- Worker: select and poll requests against `MockProvider` (success, no device, rejection).
- State: busy/idle gating, already-active select is a no-op, hotkey change detected from poll, effect resynced, poll error leaves state intact, `should_poll` timing.

Hardware (interactive, restore afterwards): record the starting profile P, then
1. Select a different profile (e.g. next of 1-5): ask "Does the keyboard lighting match what that profile had / did it change?" and confirm `active_profile` equals the selection; restore P.
2. Select profile 6 (default): confirm; restore P.
3. Hotkey: ask the person to press Fn+A..G for a profile, then check `active_profile` changed to match (ask which they pressed); restore P by `select_profile`.
Failure if the person answers "no" or the read-back differs. No `50 55` is ever sent.

## Docs to update
- `USER-GUIDE.md`: `falchion profile` commands, GUI profile buttons, hotkeys table note, "unsaved changes are lost when switching".
- `docs/FEATURES.md`: Onboard profiles (Select: Yes) and Profile hotkeys (detected by polling: Yes).
- `README.md` feature list; `docs/DEVELOPMENT.md` hardware-test section (profile cases); `docs/ARCHITECTURE.md` only if the polling approach needs a note.

## Open questions
- Poll interval: 500 ms (CLI) and 2 s (GUI) are assumed; no measured cost of `12 00` polling, and it may wake a sleeping wireless keyboard.
- Through the dongle with no keyboard (`data[11]` = `FF`) the profile byte may be meaningless; treat as "unknown" and skip updates.
- Whether profile 6 should be labelled "Default" in the UI (FEATURES.md calls it the editable default profile).

## Implementation notes
- Done as planned. Differences: `watch` and the GUI poll use `status()` and skip polls where the keyboard is asleep (`data[11]` = `FF`); `watch_loop` also prints the starting profile; `--interval-ms` must be >= 50. Hardware cases live in `hwtest::run_profile_cases` (`profile-select`, `profile-default`, `profile-hotkey`) and `tests/hardware_profile.rs`; `make hw-test` runs both hardware files. Profile 6 is labelled "Default" in the GUI.
