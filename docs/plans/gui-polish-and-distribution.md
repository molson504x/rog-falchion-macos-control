# Plan: GUI polish and distribution

**Status: not implementable now** (partly blocked on missing protocol knowledge; partly packaging work with no hardware dependency).

## Goal

Make the app easy to install and keep: macOS `.app` bundle, verified Linux/Windows support, optional web GUI, and export/import of settings. Record what is deliberately out of scope.

## Current knowledge

- Cross-platform: hidapi covers macOS/Linux/Windows ([ARCHITECTURE.md](../ARCHITECTURE.md) Key decisions). CI already tests all three OSes and `release.yml` builds all targets ([DEVELOPMENT.md](../DEVELOPMENT.md#ci--release)). Only macOS has been run on hardware ([PROTOCOL.md](../PROTOCOL.md#hardware-test-results)). Vendor interface is `0xFF00`, 64-byte ([Key-event log row](../PROTOCOL.md#hardware-test-results)); other OSes may enumerate it differently.
- Export: the keyboard cannot report its colours, only the active effect (`12 00`) ([ARCHITECTURE.md](../ARCHITECTURE.md#lighting-model); [PROTOCOL.md](../PROTOCOL.md#replies)). `51 2C` and `50 55` (save) are tested ✓. Read-back probes `52 xx` all returned `FF AA` except `52 90`. So a backup must come from host-side state, not the device.
- Web GUI: [ARCHITECTURE.md](../ARCHITECTURE.md) says core can compile to WASM and use WebHID; WebHID needs Chromium and a secure context.
- Out of scope: firmware update ([FEATURES.md](../FEATURES.md#firmware-update): bricking risk, no tested protocol); launch app / open website keys ([FEATURES.md](../FEATURES.md#keys-remapping): done by Armoury Crate on the PC, needs a background app, and key remap `51 20` had no effect in hardware tests).

## Design

1. **Profile file (`falchion-core::profile_file`)**: serde TOML/JSON `{version, lighting: LightingSettings, power: PowerSettings, touch_bar}`; `validate()` reuses `Effect::validate()`. It records what the *app last applied* (stored in the user config dir by CLI/GUI on each successful apply), plus the active effect read from `12 00` as a cross-check. Import applies via existing `Keyboard` methods and may then send `50 55` on request. CLI: `falchion profile export <file>` / `import <file> [--save]`. GUI: Export/Import buttons via a `worker::Request` (file dialogs via `rfd`, run off the render path).
2. **macOS bundle**: `make bundle` builds `dist/Falchion.app` (Info.plist, icon, `falchion-gui` as executable, `falchion` CLI in `Contents/Resources`), ad-hoc `codesign`, then a `.dmg`. Notarization needs a paid Apple Developer ID; document ad-hoc signing and the Gatekeeper "open anyway" step until then. Add to `release.yml` on the macOS jobs.
3. **Linux/Windows**: ship udev rule (`/etc/udev/rules.d/`, VID `0b05`, PIDs `193C`/`193E`) so non-root access works; Windows needs no driver. Add a tested-platform matrix to README.
4. **Web GUI (optional, last)**: separate `falchion-web` crate (WASM + WebHID). Only start if core compiles to `wasm32` without `hidapi`; transport behind the existing `Transport` trait. Skip if it needs a server.

## Tasks

1. Blockers first: someone with a Linux and a Windows machine runs `make hw-test` and `falchion raw 12 00`; record results in PROTOCOL.md. Fix enumeration/permission issues found.
2. Implement profile file, with tests, then CLI, then GUI (worker request).
3. Add udev rule and docs; Windows/Linux install notes.
4. Add `make bundle`, release workflow step, icon.
5. Spike: `cargo check -p falchion-core --target wasm32-unknown-unknown`; decide on web GUI.
6. Move the out-of-scope items into a "Won't do" table in FEATURES.md.

## Tests

- Unit (positive and negative): round-trip serialize/parse; reject bad version, unknown effect, out-of-range brightness, truncated/garbage file, missing file, unwritable path; import calls the expected `Report`s on `MockProvider` and stops on the first send error.
- GUI: worker handles export/import requests without touching the provider on the GUI thread; `state.rs` shows errors.
- Hardware (`hwtest.rs`, compile-checked only by agents): export current lighting, change it, import, user confirms it matches, restore baseline.
- CI: wasm32 check job (if adopted); bundle smoke test (`codesign --verify`, `plutil -lint`).

## Risks

- Backup is host-side state, so it can drift if the keyboard is changed with Fn shortcuts or another tool; say so in the guide.
- Unsigned macOS apps trigger Gatekeeper; HID access may prompt for Input Monitoring permission.
- WebHID is Chromium-only; a web GUI duplicates egui UI work.
- Linux hidraw naming differs and may expose several interfaces; selection logic in `discovery.rs` needs tests per platform.

## Definition of done

Profile export/import works in CLI and GUI with tests at or above 90% coverage; hardware case added; `make bundle` yields a launchable `Falchion.app` in `dist/`; Linux and Windows verified on real hardware or explicitly labelled untested; out-of-scope items documented with rationale.

## Docs to update

USER-GUIDE.md (install per OS, export/import, Gatekeeper, udev), README.md (platform matrix), FEATURES.md (Won't-do table), DEVELOPMENT.md (`make bundle`, release), PROTOCOL.md (cross-OS results), ARCHITECTURE.md (profile module, web crate if built).

## Open questions

- Is an Apple Developer ID available for notarization?
- Is a web GUI wanted at all, given the egui app and the extra maintenance?
- Should import also write to the keyboard's saved profile (`50 55`) by default?
- Who can supply Linux/Windows hardware runs?
