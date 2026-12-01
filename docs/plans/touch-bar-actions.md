# Plan: touch bar actions

**Status: NOT implementable now.** The command that assigns an action is unknown.

## Goal
Assign a touch bar action (zoom in/out, multimedia, keyboard function, macro, Windows shortcut, preset text, open website, default, disable) from the CLI and GUI. See [FEATURES.md](../FEATURES.md#touch-bar).

## Current knowledge
- Touch bar info `12 02` is read-only; `data[5]` = `01` ([PROTOCOL.md](../PROTOCOL.md#commands-1)).
- `51 0C <lo> <hi> <b>` is acknowledged but has no visible effect; it is probably not the action command. `51 0A` (display) is ✓ but only controls the LED strip.
- Armoury Crate's HAL only showed `51 0C`. Actions live in the SDK's touch panel XML and are not in the HAL ([Still unknown](../PROTOCOL.md#still-unknown)).
- Macro upload (`51 18` / `53`) and key remap (`51 20`, accepted but no effect) are related: macro and shortcut actions likely depend on them ([Macros](../PROTOCOL.md#macros)). Remapping may be done on the host, not in firmware.
- Nothing about touch bar actions is marked ✓.

## Blockers
1. Action command/payload format unknown.
2. Unclear whether actions are stored in firmware or applied by a host service. If host-side, they can't be done without a daemon.
3. Macro and shortcut actions depend on the unresolved macro/remap work.
4. Needs a Windows machine with Armoury Crate and a person at the keyboard.

## Research
1. USB capture per [How to capture](../PROTOCOL.md#how-to-capture): change one action at a time (zoom, each multimedia key, shortcut, text, URL, disable, default). Diff payloads on interface 1.
2. Static analysis: search the SDK (`ArmouryKbSDK.dll`) and the touch panel XML for action IDs and which HAL function they call.
3. Probe with `falchion raw` after capture: replay captured packets, read back with `12 02`, and press the strip to see whether the host receives events (check standard HID interfaces, as `43 01` showed no events).
4. Test persistence: after `50 55` save and a power cycle, wired and wireless.
5. Record findings in PROTOCOL.md with ✓ only when verified.

## Design (after research)
- `falchion-core`: `TouchBarAction` enum (`Default`, `Disabled`, `ZoomIn`, `ZoomOut`, `Media(MediaKey)`, `FunctionKey(u8)`, `Macro(slot)`, `Shortcut(..)`, `Text(String)`, `Url(String)`), `Report::touch_bar_action(..)`, and `Keyboard::set_touch_bar_action`. Validate inputs (length limits, key ranges) and reject `FF AA` replies as errors.
- CLI: `falchion touch-bar action <name> [args]`.
- GUI: a Touch bar section; requests go through `worker::Request` (never call the provider on the GUI thread).
- If host-side only: document as unsupported rather than adding a daemon, unless the user decides otherwise.
- Phase 1 candidates (no macro dependency): default, disabled, zoom, multimedia. Later: shortcut, text, URL, macro.

## Tasks
1. Capture and analysis (above); update PROTOCOL.md.
2. Core types, report builders, `Keyboard` method.
3. CLI command and parsing.
4. GUI controls and worker request.
5. Hardware test cases in `falchion-cli/src/hwtest.rs`.
6. Docs; build and copy the binary to `dist/`.

## Tests
- Unit: bytes for every action (positive); invalid media key, empty or oversize text/URL, bad slot, `FF AA` reply, no reply (negative). CLI argument parsing both ways. Mock provider for `Keyboard`.
- Hardware: set each action, ask the user to press the strip and confirm, then restore the previous action. The previous action can't be read back, so restore to `Default`, and say so in the prompt.
- Compile-check only here; never run hardware tests without a person.

## Docs to update
PROTOCOL.md (commands, ✓ marks, Still unknown), FEATURES.md (touch bar row), USER-GUIDE.md, README.md, ARCHITECTURE.md if the design changes.

## Definition of done
Capture-backed command table in PROTOCOL.md; hardware-verified actions in CLI and GUI; 90% coverage with positive and negative tests; hardware cases pass; docs updated; binary in `dist/`.

## Open questions
- Firmware-stored or host-applied actions?
- Can the previous action be read back? (`12 02` seems not to.)
- Do macro/shortcut actions reuse `51 20` / `53`?
- Are actions per-profile?
