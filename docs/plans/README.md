# Feature plans

One plan per feature. Each follows ARCHITECTURE.md "Adding a feature". Only commands marked tested on hardware in [PROTOCOL.md](../PROTOCOL.md) may be built on.

| Feature | Status | Summary | Plan |
|---|---|---|---|
| Profile select | implemented | Select profile 1-6; detect Fn-hotkey switches by polling `12 00`. CLI `profile show/select/watch`, GUI buttons. | [profile-select](profile-select.md) |
| Power settings | implemented | Sleep timeout, low-battery threshold, power saving, battery status. CLI `power`, GUI section. | [power-settings](power-settings.md) |
| Touch bar display | implemented | Battery gauge or follow lighting (`51 0A`). Write-only; baseline assumed. CLI `touchbar`. | [touch-bar-display](touch-bar-display.md) |
| Per-key colour | implemented | Paint any key via `C0 81`. CLI `keys set/apply/list`, GUI painter. | [per-key-color](per-key-color.md) |
| Key remapping | blocked | `51 20` has no hardware effect; needs Windows USB capture. | [key-remapping](key-remapping.md) |
| Macros | blocked | No tested macro command; key binding unknown. | [macros](macros.md) |
| Touch bar actions | blocked | Action command unknown. | [touch-bar-actions](touch-bar-actions.md) |
| Gaming mode / Fn-Win swap | blocked | No protocol known; may be host-side only. | [gaming-mode](gaming-mode.md) |
| Aura Sync, exact speeds, power-saving interplay | blocked | Research only; needs capture and dongle probing. | [sync-lighting-and-speed](sync-lighting-and-speed.md) |
| GUI polish and distribution | blocked (partly) | Profile export/import, macOS bundle, Linux/Windows checks, WASM spike. Firmware update and launch-app keys are out of scope. | [gui-polish-and-distribution](gui-polish-and-distribution.md) |

## Recommended order

1. Profile select (smallest; adds the worker poll pattern).
2. Power settings.
3. Touch bar display.
4. Per-key colour (largest; adds a reply-matching hook in `Keyboard::transact`).
5. Packaging work in gui-polish-and-distribution (no protocol dependency).
6. Research track, in parallel and needing a Windows machine: one USB capture session of Armoury Crate covers key remapping, macros, touch bar actions, gaming mode and Aura Sync. Build each only after its bytes are tested on hardware.
