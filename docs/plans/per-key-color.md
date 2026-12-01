# Plan: per-key direct colour

## Goal
Paint any RGB on any of the 68 keys: CLI (one key, many keys, from file), GUI keyboard-layout painter, and save/load colour maps as text files. Colours are not stored on the keyboard, so the app re-sends them on demand (`falchion keys apply`, GUI "Apply" and automatically after a Refresh that finds the keyboard in direct mode).

## Current knowledge
- PROTOCOL.md "Commands" (Direct per-key colour, tested): send `51 2C 0F 00 00 64 00 00 02` (effect 15), then `C0 81 <n<=15> 00` + n x `<led_id> R G B`. Reply is `C0 82 <n>`, **not** an echo; no sync/`41 01`/`51 90` needed; wired and wireless.
- "Per-key LED IDs": `LED ID = column*8 + row`; empty slots 11 and 98 (ISO); 68 keys; verified by name for every group.
- Colours are lost after `50 55` + power cycle (effect stays `0F`, keys dark); `12 00` reports effect `0F`.
- `Keyboard::transact` requires an echo of the command bytes, so it needs a reply-matching hook for `C0 82`.

## Design
**falchion-core**
- `protocol.rs`: `Command::DirectColor` (`C0 81`), added to `ALL`. `Command::reply_bytes()` returns `[0xC0,0x82]` for it, else `bytes()`; `Report::acknowledges` compares against `request.command().map_or(request.command_bytes(), reply_bytes)`. `Report::direct_effect()` = `51 2C 0F 00 00 64 00 00 02` (brightness 100, colours empty). `Report::direct_colors(chunk: &[(LedId, Rgb)]) -> Result<Report>`: args `[n,0, id,r,g,b...]`; error `InvalidSettings` if empty or `n > 15`.
- New `keymap.rs`: `LedId(u8)` newtype (`new(col,row)` validates col<15,row<5 and not an empty slot; `column()`, `row()`); `Key { name: &'static str, id: LedId }`; `pub const KEYS: [Key; 68]` from the PROTOCOL.md grid (names like `esc`, `1`..`0`, `q`, `lshift`, `space`, `fn`, `up`, `bksp`, `enter`, `ins`...); `Key::parse(&str)` case-insensitive name lookup, also accepts `id:<n>` (must be a real key); `LAYOUT: [[Option<(&str, LedId, f32 /*width*/)>; ..]; 5]` row data for the GUI drawing (widths: Bksp 2, Tab 1.5, Caps 1.75, Enter 2.25, LShift 2.25, Space 6.25 etc., approximate).
- New `colormap.rs`: `ColorMap(BTreeMap<LedId, Rgb>)` with `set`, `fill(Rgb)`, `clear(id)`, `get`, `iter`, `len`; `to_text()` and `from_text(&str) -> Result<ColorMap>`. File format, one per line: `<key-name> <color>` (colour = existing `Rgb::from_str`: hex or name), `#` comments and blank lines ignored, `all <color>` sets every key first. Errors (new `Error::InvalidColorMap(String)` with line number): unknown key, bad colour, missing colour, duplicate key.
- `keyboard.rs`: `Keyboard::apply_colors(&mut self, map: &ColorMap) -> Result<()>` sends `direct_effect()` (waits echo `51 2C`), then chunks of 15 as `direct_colors`, each waiting for `C0 82`. Empty map is allowed and only enters direct mode. `Keyboard::set_key_colors(&mut self, &[(LedId,Rgb)])` is the same without re-sending the effect only if `status().effect_code==15`; keep it simple: always send the effect first (cheap, idempotent).
**falchion-cli** (`lib.rs`): new `Command::Keys(KeysArgs)` subcommands:
- `falchion keys list` prints key names and LED IDs.
- `falchion keys set <KEY>=<COLOR>... [--fill <COLOR>]`, e.g. `falchion keys set w=red a=red s=red d=red --fill black`. Without `--fill`, other keys go dark: the app always sends a full 68-key frame, because direct mode keeps the previous frame (found in hardware testing).
- `falchion keys apply <FILE>` and `falchion keys save <FILE> ...` (writes the map given by the same `KEY=COLOR` args; no device needed). `falchion keys clear` = fill black.
**falchion-gui**
- `worker::Request::ApplyKeys(ColorMap)` -> `Response::KeysApplied(Result<()>)`; handler opens the keyboard and calls `apply_colors` (never on the GUI thread).
- `state.rs`: `AppState` holds `key_map: ColorMap`, `paint_color: Rgb`, `selected_tool` (paint/erase/fill), `keys_dirty`; methods `paint(id)`, `erase(id)`, `fill_all()`, `load(text)`, `export()`, `apply_request()`; `Response::Devices` with effect_code 15 sets a "re-apply" prompt/auto-queues `ApplyKeys` if `key_map` is non-empty (re-send after reconnect).
- `app.rs`: new "Per-key" tab: colour picker, Fill / Clear buttons, Apply (and auto-apply on paint, debounced), Load / Save file buttons (rfd-free: path text field + buttons), and the keyboard drawn from `LAYOUT` as coloured buttons, click to paint, right-click to erase.

## Tasks
1. protocol.rs: `Command::DirectColor`, `reply_bytes`, `direct_effect`, `direct_colors`; update `Command::ALL` tests.
2. keymap.rs + colormap.rs + `Error::InvalidColorMap`; export from `lib.rs`.
3. `Keyboard::apply_colors` / `set_key_colors`.
4. CLI `keys` subcommands and output; GUI worker request, state, tab.
5. Hardware cases in `hwtest.rs`; docs.

## Tests (positive and negative)
- protocol: `direct_effect` bytes match PROTOCOL.md; `direct_colors` layout for 1 and 15 keys; rejects 0 and 16; `C0 82` acknowledges `C0 81` but a `C0 81` echo or `51 2C` does not.
- keymap: all 68 keys unique, LED id == col*8+row, empty slots 11/98 rejected, ids 0-127 outside the table rejected; `parse` accepts `W`, `lshift`, `id:17`, rejects `foo`, `id:98`, `id:200`.
- colormap: round-trip `to_text`/`from_text`; comments/blank lines; `all` then override; errors for unknown key, bad colour, missing colour, duplicate key (line number in message).
- keyboard (MockTransport): 68 keys -> effect packet + 5 colour packets (15,15,15,15,8) and each waits for `C0 82`; empty map sends only the effect; rejection (`FF AA`) and timeout propagate; unrelated replies skipped.
- CLI: parse `keys set w=red`, `--fill`; bad key/colour exits with error; `keys apply` with a temp file (good and malformed); `keys list` output; `debug_assert` still passes.
- GUI worker: `ApplyKeys` success, no-device error; state: paint/erase/fill/load (bad file keeps previous map and shows error), reconnect with effect 15 re-queues `ApplyKeys`, no re-queue for an empty map.
- Hardware (`hwtest.rs`, interactive, written only; each records `12 00` effect and restores it, then re-applies the previous lighting via the existing restore path, since the previous per-key map is unknowable): WASD red; arrows blue on black; number row rainbow; every key white (all 68); map loaded from a file; `--fill` blue with Esc red. Each asks "Is it as described?" and fails on "no".

## Docs to update
USER-GUIDE.md (per-key CLI and GUI usage, file format, "not stored: re-apply after power cycle"), README.md feature list, FEATURES.md (remove "Per-key direct colour is not yet" in CLI/GUI), ARCHITECTURE.md (keymap/colormap in core table), DEVELOPMENT.md (new hardware cases).

## Open questions
- Previous per-key colours cannot be read back, so restore after a hardware test falls back to a saved effect; acceptable?
- Auto re-apply in the GUI on reconnect: default on, since colours vanish after a power cycle.
- ISO layout key names (the extra keys at IDs 98/11) are not supported until someone with an ISO board tests.

## As built (differences from the plan)
- Colour map files: `#` comments only at the start of a line (hex colours contain `#`); `all <color>` may appear once, anywhere.
- New errors: `Error::InvalidKey`, `Error::InvalidColorMap`. `Key::parse` also takes `id:<n>`.
- `Keyboard::set_key_colors(&[(LedId, Rgb)])` and `apply_colors(&ColorMap)` always send the direct effect first. `MockTransport::echoing` answers `C0 81` with `C0 82 <n>`.
- CLI: `keys list|set|apply|save|clear`; `set`/`save` take `KEY=COLOR...` and `--fill`. `--fill` alone is valid.
- GUI: a collapsible "Per-key colors" section (not a tab): left-click paints, right-click clears, Fill/Clear all, Apply, Auto-apply, path box with Load/Save. Re-applies once after a Refresh that finds effect 15 with a non-empty map. No tool enum.
- Hardware cases: `keys-wasd`, `keys-arrows`, `keys-numbers`, `keys-all-white`, `keys-file`, `keys-fill`; restore re-applies the previous built-in effect or `FALCHION_BASELINE`, or blanks all keys if the keyboard started in per-key mode.
- Open questions resolved as proposed (restore falls back to the saved effect; auto re-apply on; no ISO keys).
