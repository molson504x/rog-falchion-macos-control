# Plan: Key remapping

**Status: NOT implementable now.** No remap command is verified on hardware. Do not write production code until the blockers below are cleared.

## Goal

Assign any key (except Fn) one of: default, keyboard function (key or combo), mouse button, multimedia, Windows shortcut, preset text, disabled ([FEATURES.md](../FEATURES.md#keys-remapping)). Usable from CLI and GUI, persisting across power cycles where possible.

## Current knowledge

- `51 20 <src_lo> <src_hi> <dst_lo> <dst_hi>` is accepted (echo) but **no effect** in four key-code encodings, live or after `50 55`; scan-matrix codes with high byte `06` give `FF AA` ([PROTOCOL.md Commands](../PROTOCOL.md#commands-1), [Hardware test results](../PROTOCOL.md#hardware-test-results), "Key remap" row).
- Key IDs and macro upload (`51 18`, `53`) are from static HAL analysis only, not hardware-tested ([Key IDs](../PROTOCOL.md#key-ids), [Macros](../PROTOCOL.md#macros)).
- Key-event log (`43 01`) produced no `43 02` reports; wired device exposes a vendor interface (`0xFF00`) plus standard keyboard and consumer interfaces ([Still unknown](../PROTOCOL.md#still-unknown)).
- Hypothesis: remapping is **host-side** (Armoury Crate intercepts key events and re-injects). Unconfirmed.

## Blockers

1. No verified firmware command for remap (or evidence none exists).
2. If host-side: no verified way to receive key events from the keyboard on macOS, and macOS needs Input Monitoring / Accessibility permissions for any event tap.

## Research (in order)

1. **USB capture on Windows** (Armoury Crate + Wireshark/USBPcap, [How to capture](../PROTOCOL.md#how-to-capture)). One change per capture: remap one key to each type (key, combo, mouse, media, shortcut, text, disable), then restore default. Note whether any OUT report to interface 1 is sent at all.
2. If no remap traffic appears, or only a `53` macro upload: remapping is host-side or macro-based. Check whether Armoury Crate runs a background service while the remap is active (stop it and see if the remap stops).
3. If traffic appears: diff against `51 20`, replay with `falchion raw` on a sacrificial key (never Fn, Esc, or the keys needed to recover), record results in PROTOCOL.md with the tested mark.
4. Probe macro path (`51 18`, `53`) only with a captured, known-good sequence.
5. Test what the keyboard sends on its standard HID interfaces (e.g. Fn combos) to find where a host daemon would read events.

## Design (by research outcome)

- **A. Firmware command found:** `falchion-core` gets `KeyAction` enum (Default, Key(code), Combo, Mouse, Media, Shortcut, Text, Disabled) plus `Report::remap_key` and `Keyboard::set_key_action`; clamp/validate codes, reject Fn. Add CLI `falchion remap <key> <action>`, GUI Keys tab via `worker::Request` (never call the provider on the GUI thread), save with `50 55`. Text/shortcut types likely map to macros (`53`).
- **B. Host-side daemon (fallback):** new crate `falchion-remapd`. Mappings stored in a config file (TOML) alongside profiles. Daemon uses an OS event tap (macOS CGEventTap; cross-platform later via a trait `EventBackend`) to swallow the source key and post the replacement (key, combo, mouse, media, text typed, shortcut). Pure mapping logic (`RemapTable::resolve(event) -> Vec<Output>`) stays OS-free and fully unit-tested; the OS layer is a thin, mockable adapter. CLI `falchion remap daemon start|stop|status`; GUI edits the config and signals the daemon. Limits: only works while the daemon runs, does not persist in firmware, requires permissions, and does not apply to other computers.
- **C. Hybrid:** firmware for what it supports (A), daemon for the rest.

## Tasks

1. Run research steps 1-3; document results in PROTOCOL.md; pick A, B or C. (Needs a person with Windows and the keyboard.)
2. Core types and mapping logic with tests.
3. Backend (firmware report or OS event adapter).
4. CLI commands, then GUI tab through `worker.rs`.
5. Hardware tests in `falchion-cli/src/hwtest.rs`: remap a key, ask user to confirm it, restore the previous mapping (failure if user rejects).
6. Docs, then build and copy the binary to `dist/`.

## Tests

- Unit (positive and negative): action to bytes encoding; reject Fn, out-of-range or unknown key IDs, empty text, over-long text/combos; round-trip config parse/serialize and malformed config; `RemapTable::resolve` for each action type, unmapped keys, modifier state, key-up handling, disabled key, no feedback loop on injected events.
- Mock `DeviceProvider` and `EventBackend` for CLI/GUI/daemon paths; error-path replies (`FF AA`, timeout).
- Hardware (manual, compile-checked only by automation): per action type, confirm, restore baseline.

## Risks

- Remapping the wrong key (or Fn / modifier) can make the keyboard unusable; the default mapping must be restorable from the CLI and a hardware-reset path documented.
- Firmware remap may corrupt stored profile; read-back is unavailable (`52 xx` rejected), so the baseline cannot be read and restore relies on "Default".
- Daemon: permission prompts, secure input fields bypassing taps, latency, stuck keys if the daemon crashes (release all held outputs on exit).
- Armoury Crate remaps may be stored in its own profile format we cannot read.

## Definition of done

- The remap mechanism (A, B or C) is documented in PROTOCOL.md with verified-on-hardware commands, or the daemon design is documented in ARCHITECTURE.md.
- All seven assignment types work from CLI and GUI, with "Default" restoring the original behaviour.
- Unit tests at 90% coverage with positive and negative cases; hardware test cases written and passing with a person.
- USER-GUIDE.md, README.md, FEATURES.md, PROTOCOL.md (and ARCHITECTURE.md for a daemon) updated; app builds and `dist/` binary is current.

## Docs to update

FEATURES.md (status), PROTOCOL.md (results, new commands, mark tested), ARCHITECTURE.md (daemon/crate, if B/C), DEVELOPMENT.md (daemon and hwtest notes), USER-GUIDE.md, README.md.

## Open questions

- Does Armoury Crate remap persist with its service stopped (decides firmware vs host-side)?
- Are preset text and Windows shortcuts macros (`53`) or host-side only?
- Is a host daemon acceptable to the user (permissions, always-running) as the macOS answer?
- Should remaps be per profile (1-6) or global?
