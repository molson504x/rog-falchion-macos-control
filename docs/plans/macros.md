# Plan: Macros

**Status: NOT implementable now.** Blocked on research. No macro command is marked tested on hardware (✓) in PROTOCOL.md, and the key-to-macro binding is unknown.

## Goal

Upload macros (key-event sequences) to the keyboard, bind a key to a macro, list/delete macros, from CLI and GUI. Macro files stored as JSON/text on the host.

## Current knowledge

From [PROTOCOL.md](../PROTOCOL.md), all from static analysis of Armoury Crate's HAL, **none confirmed on hardware**:
- [Commands](../PROTOCOL.md#commands-1): `51 18 02 00 <n>` selects slot `n`; special forms `51 18 01/03/04` are unexplained. `53 <key> <count> <more> <events>` uploads.
- [Macros](../PROTOCOL.md#macros): up to 15 events per packet, 4 bytes each (`code action d0 d1`); action 2 = press, 1 = release; mouse codes `E8-E9`, `F0-F2` use another encoding *(?)*; `d0 d1` probably delay *(?)*; the last event's code is replaced with `FF`; each packet is echoed with `53`.
- `<key>` in the `53` header is the trigger key, so upload and binding may be one step. This is unproven.
- [Replies](../PROTOCOL.md#replies): the `53` echo is the ack. `FF AA` = rejected.
- Related precedent: `51 20` key remap was accepted but had no effect (the host may do the remapping), so macro playback may also be host-side. The device records macros itself with Fn + Left Alt ([FEATURES.md](../FEATURES.md)).

## Blockers

1. Never sent to hardware: slot range, `more` flag semantics, delay units, mouse action encoding, terminator behaviour are all unverified.
2. Binding unknown: unclear whether `53 <key>` binds in firmware, or whether a separate `50`/`51` command or a save (`50 55`) is needed.
3. Playback and readback unknown: no known command to list, read or delete macros. Fn + Left Alt recordings may live in the same slots.
4. Risk that macros are host-executed (as the remap appears to be), which would need a background daemon rather than a firmware feature.

## Research steps

1. USB capture on Windows ([How to capture](../PROTOCOL.md#how-to-capture)): create a 2-key macro, bind it to a key, then change one thing at a time (delay, a mouse event, a longer macro over 15 events, a different slot, delete). Record in PROTOCOL.md.
2. Probe with `falchion raw` on a spare slot only after step 1 shows the exact bytes. Replay the captured `51 18` + `53` sequence, press the key, check it fires. Save with `50 55`, power cycle, check it persists.
3. Probe negative cases: slot out of range, 0 events, over 15 events, bad key. Record the `FF AA` vs silent timeouts.
4. Test whether a Fn + Left Alt recording shows up in any `12`/`52` read, or changes slot contents.
5. Decide firmware vs host-side. If host-side, stop and re-scope as a daemon (out of scope for this plan).

## Design (once unblocked)

- `falchion-core`: `MacroEvent { key: KeyCode, action: Press|Release, delay_ms: u16 }`, `Macro { trigger: KeyCode, events }`, plus a `Report::macro_slot(n)` constructor and `Report::macro_packets(&Macro)` which chunks 15 events per packet, sets `more`, and sets the final code to `FF`. `Keyboard::upload_macro(slot, &Macro)` sends select, then each packet, checking each echo. Validate before sending: event count, delays, key-ID range.
- Key codes come from the key table in [Key IDs](../PROTOCOL.md#key-ids).
- CLI: `falchion macro upload <slot> <file>`, plus `delete`/`list` if the research finds the commands. Macro file format: one event per line (`down A`, `up A`, `delay 50`).
- GUI: a Macros tab with an event editor and an Upload button. Add `worker::Request::UploadMacro`, handle the response in `state.rs`, and never call the provider on the GUI thread ([ARCHITECTURE.md](../ARCHITECTURE.md#gui-threading-rule)).
- Follow [Adding a feature](../ARCHITECTURE.md#adding-a-feature-eg-macros-key-remap).

## Tasks

1. Research steps above, then update PROTOCOL.md with a ✓ table.
2. Core types, report builders and validation, then `Keyboard` method (with `MockProvider` tests).
3. CLI subcommand and macro file parser.
4. GUI worker request, state handling and tab.
5. Hardware test case in `hwtest.rs`: upload a macro, ask the user to press the key and confirm the output, then restore the slot to its previous contents (or clear it). Compile-check only without a keyboard.
6. Docs.

## Tests

- Positive: packet chunking at 0, 1, 15, 16 and 31 events; `more` flag; the final `FF` replacement; slot select bytes; echo ack accepted; macro file parse round trip.
- Negative: empty macro, over-limit events, invalid key, slot out of range, `FF AA` rejection, wrong or missing echo (timeout), malformed macro file, GUI state on a failed upload.
- Target 90% coverage on new core and CLI code.

## Docs to update

PROTOCOL.md (macro table with ✓ and results), FEATURES.md (Macro status row), USER-GUIDE.md (macro usage and the file format), README.md (feature list), DEVELOPMENT.md (hardware test).

## Open questions

- Is a macro bound at upload (`<key>`) or by a separate command?
- Slot count, and max events per macro? Does the 15-event packet limit hold over a wireless dongle?
- Delay units and range; mouse action encoding; are loop or repeat modes supported?
- Are macros per profile? Do they need `50 55` to persist?
- Is the `51 18 01/03/04` index form used for the Fn + Left Alt recording?

## Definition of done

Capture-backed, hardware-verified (✓) protocol docs; upload and key binding work via CLI and GUI, persist across a power cycle, and the old slot contents are restored by the hardware test; unit tests with positive and negative cases at 90%+ coverage; docs updated; compiles, with the binary in `dist/`.
