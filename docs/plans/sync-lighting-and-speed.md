# Plan: Aura Sync lighting, exact speed values, wireless power-saving interplay

**Status: research only. Not implementable now.** No new command bytes are known and none can be derived from macOS probing alone (see Blockers).

## Goal
1. Make host-driven / Aura Sync lighting work (or prove it is not a keyboard-side feature).
2. Replace our own five speed bytes (`FF A0 60 30 10`) with Armoury Crate's exact Slow/Normal/Fast values per effect.
3. Document and handle how wireless power saving (`51 39`, `51 3A`, sleep `51 38`) interacts with lighting.

## Current knowledge
- `41 <0|1>` is accepted; other values return `FF AA`. Enabling it changed nothing visible, with or without per-key colour ([PROTOCOL.md Commands (HAL)](../PROTOCOL.md#commands-1), [Hardware test results](../PROTOCOL.md#hardware-test-results)). Per-key direct colour (`C0 81`) works without it.
- Speed is a raw byte, lower = faster; Armoury Crate uses 3 levels (0 Fast, 1 Normal, 2 Slow) mapped by a per-effect table inside the driver. The table values are unknown ([Set effect fields](../PROTOCOL.md#set-effect-fields), [FEATURES.md](../FEATURES.md#lighting)).
- Power: `51 38` sleep timer, `51 39` power saving (0 off, 1 lights off below threshold, 2 dim), `51 3A` threshold; all read back via `12 01` bytes 6, 7, 9. Tested wired and wireless. Below threshold lights turn off or dim and the touch bar flashes red.
- The 2.4 GHz model has an Aura Sync lighting mode (effect 241, brightness only) in Armoury Crate's capability files; never sent to hardware ([FEATURES.md](../FEATURES.md#device-and-profiles)).
- Unknown: items under [Still unknown](../PROTOCOL.md#still-unknown) include the exact speed bytes.

## Blockers
- Aura Sync is likely host software (the Aura service streaming per-key frames), so `41 01` may only be a mode flag, with effect 241 being the real dongle-side switch. Neither is observable without a reference trace.
- Speed table lives in `AacKbHal_x64.dll` / the keyboard SDK; recovering it needs either deeper static analysis or a capture. The user's rule: nothing is built on untested bytes.
- No Windows machine or hardware available to the implementer; every hardware step needs a person.

## Research steps
1. **USB capture on Windows** (Wireshark + USBPcap, wired keyboard, Armoury Crate installed): record (a) each effect at Slow, Normal, Fast; (b) toggling Aura Sync on/off and adding another Aura device; (c) switching wireless lighting to Aura Sync mode. Extract the `51 2C` speed byte per effect and level, any `41` traffic, and any effect-241 packet.
2. **Probe from macOS with `falchion raw`** ([DEVELOPMENT.md](../DEVELOPMENT.md#probing-the-keyboard)), only on the dongle: `51 2C F1 ...` (effect 241) with brightness variations, then `41 01` before and after; record echo and visible result. Restore settings and save (`50 55`) afterwards.
3. **Static analysis:** locate the speed lookup table in the HAL for Falchion model `6460`/`6462`, cross-check against the capture.
4. **Power interplay test (person at keyboard):** with `51 39 = 1` and `= 2` and a high threshold, check whether each effect (esp. direct mode, effect 241) is dimmed/off, and whether `41 01` or host-sent frames override it; check sleep timer wake behaviour in direct mode.
5. Record all results in PROTOCOL.md, mark verified commands with a check mark.

## Design (applies only after research confirms bytes)
- **Speed:** add a per-effect `SpeedLevel { Slow, Normal, Fast }` to `falchion-core` mapping to the verified bytes; keep raw speed as an advanced option. `LightingSettings::validate()` stays the single rule set. Migrate the five-level GUI slider to three named levels plus an "advanced" raw value, so saved presets still load.
- **Aura Sync / effect 241:** if confirmed, add `Effect::AuraSync` (brightness only) via `Report::set_effect`, and a `Keyboard::set_sync(bool)` wrapping `41 <0|1>` only if it has an observable effect. Wireless-only effect: hide it for wired devices (check PID `0x193E`).
- **Power interplay:** surface a read-only warning from `12 01` when power saving is active and battery is below threshold ("lighting may be off/dimmed"); no new write commands.
- CLI: `falchion lighting --speed slow|normal|fast`, `falchion lighting --effect aura-sync`. GUI: new requests go through `worker.rs` (never the GUI thread).

## Tasks
1. Capture and analysis (above); document results in PROTOCOL.md. Gate: bytes marked tested.
2. Core types and report constructors, unit tests.
3. CLI flags; GUI controls and worker request variants.
4. Hardware test cases in `hwtest.rs` (see below); compile-check only.
5. Docs.

## Tests
- Unit, positive: each effect/level yields the documented byte; effect 241 encodes brightness only; `set_sync(true/false)` encodes `41 01`/`41 00`.
- Unit, negative: invalid speed level or raw value rejected; Aura Sync on a wired PID rejected; sync value >1 rejected; `FF AA` reply maps to an error; power-warning absent when saving is off or battery above threshold.
- Hardware (interactive, restores baseline): each speed level per effect with user confirmation; Aura Sync mode on dongle; power-saving dim/off with threshold set above current battery, then restore `51 38/39/3A`.

## Docs to update
PROTOCOL.md (bytes, remove from "Still unknown"), FEATURES.md (Sync row and speed notes), USER-GUIDE.md (speed levels, Aura Sync, power-saving note), DEVELOPMENT.md (new hardware tests), README.md if the feature list changes.

## Risks
- Aura Sync may be purely host-side, so the correct outcome might be "no keyboard feature; document and close".
- Effect 241 packets could leave the dongle in a mode that wired settings do not reset; always `50 55` only after confirming the state, and keep the baseline restore.
- Speed tables may differ by effect or firmware; verify against firmware 13.61.31 only, record the version.

## Definition of done
Capture-confirmed speed bytes and sync behaviour documented in PROTOCOL.md with hardware verification; CLI and GUI expose three speed levels and (if real) Aura Sync; unit tests (positive and negative) meet 90% coverage; hardware tests compile and pass when run by a person; docs updated; binary built into `dist/`. Or, if research shows sync is host-only, a documented conclusion and speed levels alone delivered.

## Open questions
- Does `41 01` do anything on the dongle versus wired?
- Is effect 241 a real firmware effect or a host-software marker?
- Are speed values per effect or global?
- Does power saving override host-streamed frames?
