# Plan: Gaming mode and Fn / Windows-key swap

**Status: NOT implementable now.** No protocol is known. Nothing here may be built until a command is captured and marked tested on hardware (ARCHITECTURE.md, "Adding a feature", step 1).

## Goal

1. Toggle Armoury Crate's "gaming mode" (block Alt+Tab and Alt+F4) from the CLI and GUI.
2. Investigate whether Fn and the Windows key can be swapped or locked. If so, expose it.

## Current knowledge

- FEATURES.md ("Keys (remapping)") says gaming mode exists and its protocol is unknown. The hardware lock is Fn + Windows (FEATURES.md, shortcut table), handled on the keyboard. No host command is known for it.
- PROTOCOL.md ("From Armoury Crate's keyboard HAL", Commands) lists no gaming-mode or key-lock command. Nothing in the HAL analysis matches it.
- `51 20` (remap) is accepted but has no effect on hardware (PROTOCOL.md, hardware tests "Key remap"). Fn cannot be remapped (FEATURES.md). Remapping may happen on the host.
- `43 01` (key-event log) is acknowledged, but no `43 02` reports ever arrive (hardware tests, "Key-event log"). The keyboard has standard keyboard (8- and 15-byte) and consumer interfaces besides the `0xFF00` vendor one.
- Unknown `51` sub-commands reply `FF AA`, which makes probing safe. Unknown `12` sub-commands time out.

## Blockers

- No known command for gaming mode or the Windows-key lock.
- Gaming mode may be host-side only: Armoury Crate could filter Alt+Tab and Alt+F4 in software on Windows. In that case it cannot be done in firmware, and a macOS equivalent needs a background app (as for "launch app").
- Fn is not remappable in Armoury Crate, so a swap may be impossible.

## Research steps (in order)

1. **USB capture on Windows** (PROTOCOL.md, "How to capture"). Toggle gaming mode once per capture. Then press Fn + Windows (the hardware lock), and try any Fn / Windows option in the UI. Compare captures with and without a Windows hardware lock.
2. **Check the HAL** (`AacKbHal_x64.dll`, `AacM601`) and the SDK XML for gaming or "win lock" fields.
3. **Check the result of the hardware lock**: does the lock change a readable byte (`12 00`, `12 01`, `12 02`, `52 90`)? Diff the replies before and after Fn + Windows.
4. **Probe with `falchion raw`** only around `51` sub-commands near the known settings (`51 0A`, `51 37`-`51 3A`). Expect `FF AA` for unsupported ones. Record every reply. Restore state afterwards. A person must do this.
5. **Find where it lives**: if no keyboard-side command exists, record the finding as "host-side only" and stop.

## Design (once a protocol exists)

- `falchion-core`: `Report::set_gaming_mode(bool)` (and a Windows-lock equivalent if found), and `Keyboard::set_gaming_mode`. If the setting can be read back, add `get_gaming_mode`; otherwise treat it as write-only like the other `51` settings.
- CLI: `falchion gaming on|off`. GUI: a checkbox in the Keys tab sent through a `worker::Request` variant, never on the GUI thread.
- If the setting is host-side only: out of scope for this project. Record it as N/A in FEATURES.md.

## Tasks

1. Capture and document the protocol in PROTOCOL.md (research steps 1-5). Mark entries tested on hardware.
2. Add core types, a Report constructor and a Keyboard method.
3. Add the CLI command and the GUI control.
4. Add a hardware test in `falchion-cli/src/hwtest.rs`.
5. Update the docs below. Rebuild and refresh `dist/`.

## Tests

- Unit (core): the report bytes for on and off; the response is an echo; `FF AA` becomes an error; a short reply is an error.
- Unit (CLI): argument parsing for `on`, `off` and invalid input; the error exit path.
- Unit (GUI): state handling of the worker response, success and failure.
- Hardware (manual, interactive): enable, ask the person to confirm Alt+Tab and Alt+F4 are blocked on a Windows host, then restore the previous value. A "No" answer fails the test. If the keyboard cannot report the setting, tell the person to confirm the restored state.

## Docs to update

PROTOCOL.md (new command table and "Still unknown"), FEATURES.md (gaming mode row and the Fn/Windows lock), USER-GUIDE.md, README.md (feature list), DEVELOPMENT.md (hardware test list).

## Risks

- Gaming mode may exist only in the Windows software.
- A wrong `51` value may silently change an unrelated setting. Capture first, and only send known values.
- The effect can only be observed on Windows. macOS does not use Alt+Tab or Alt+F4, so the hardware test needs a second machine.

## Definition of done

The protocol is documented and marked tested on hardware. The feature works through the core, CLI and GUI, with positive and negative unit tests. A hardware test passes and restores state. The docs are updated, the build succeeds and `dist/` is refreshed. Alternatively: the research shows the feature is host-side only, and FEATURES.md says so with the evidence.

## Open questions

- Is gaming mode a keyboard setting or a host-side filter?
- Does the Windows lock (Fn + Windows) have a host command, and is its state readable?
- Can the host see Fn at all, since the key is handled in firmware?
