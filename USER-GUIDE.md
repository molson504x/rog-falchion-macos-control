# User Guide

> **Early development.** Lighting, per-key colours, profile select, power settings and touch bar display work on a real keyboard.
> Key remapping, macros and touch bar actions are not in the app yet.

ROG Falchion Control ships two programs:

- `falchion`: command-line tool
- `falchion-gui`: desktop app

## Install

Download the archive for your platform from the GitHub Releases page and extract it. To build from source instead, see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

**macOS:** the binaries are unsigned. The first time you run one, right-click it, choose **Open**, then confirm. You can also run `xattr -d com.apple.quarantine falchion falchion-gui`.

## Connect the keyboard

Use the USB cable or the 2.4 GHz dongle. Bluetooth is not supported. Then run:

```sh
falchion list
```

You should see something like `ROG Falchion (wired) 0b05:193c at ...`.

## Command-line usage

| Goal | Command |
|---|---|
| List keyboards | `falchion list` |
| Firmware, active profile and effect | `falchion info` |
| List effects and their options | `falchion effects` |
| Show the active profile | `falchion profile` |
| Switch to profile 3 (6 = default profile) | `falchion profile select 3` |
| Print a line when you switch profile with Fn+A/S/D/F/G | `falchion profile watch` (Ctrl-C stops; `--interval-ms 500`) |
| Battery and power settings | `falchion power` |
| Touch bar mimics the lighting effect | `falchion touchbar lighting` (`battery` for the gauge) |
| List key names and LED IDs | `falchion keys list` |
| Light W/A/S/D red, all other keys off | `falchion keys set w=red a=red s=red d=red` |
| Every key blue except Esc | `falchion keys set esc=red --fill blue` |
| Save / apply a colour map file | `falchion keys save map.txt w=red --fill black`, `falchion keys apply map.txt` |
| Turn every key off | `falchion keys clear` |
| Sleep after 5 minutes | `falchion power set --sleep 5` (1, 2, 3, 5, 10 or never) |
| Dim the lights when the battery is below 30% | `falchion power set --saving dim --low-battery 30` |
| Solid orange | `falchion lighting --effect static --color "#ff8800"` |
| Slow breathing, red and blue | `falchion lighting -e breathing -c red -c blue --speed 0` |
| Rainbow wave moving left, kept after power-off | `falchion lighting -e wave -d left --save` |
| Red-to-blue wave from the centre, thick bands | `falchion lighting -e wave -c red -c blue -d out -t thick` |
| White stars on a blue background | `falchion lighting -e starry-night -c white -b blue` |
| Random-colour rain drops | `falchion lighting -e rain-drop -m random` |
| Lights off | `falchion lighting --brightness 0` |
| Help | `falchion --help`, `falchion lighting --help` |
| Send a raw report (developers) | `falchion raw 12 00` (see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md#probing-the-keyboard)) |

### Profiles

The keyboard stores six onboard profiles: 1-5, plus profile 6, the default profile. Selecting one loads its stored lighting, so any lighting you applied but did not save is lost. `falchion profile watch` polls the keyboard, so it can take a moment to notice a hotkey switch, and a sleeping keyboard is skipped until you press a key.

### Effects

| Effect | What it does | Colours | Other options |
|---|---|---|---|
| `static` | One solid colour | 1 | — |
| `breathing` | Fades in and out | 1, 2 or random | speed |
| `color-cycle` | Whole keyboard cycles the spectrum | automatic | speed |
| `reactive` | Pressed keys light up | 1, 2 or random | speed |
| `wave` | Gradient sweeps across | 1–7 gradient stops | speed, direction (9), thickness |
| `ripple` | Rings spread from pressed keys | 1–7 stops or random | speed, thickness |
| `starry-night` | Random keys twinkle | 1, 2 or random | speed, density (`--thickness`), background |
| `quicksand` | Rows fill up | 6 (one per row, top first) or random | speed, direction `up`/`down` |
| `current` | Light flows across the keys | 1, 2 or random | speed, background |
| `rain-drop` | Drops run down each column | 1, 2 or random | speed, background |

### Lighting options

| Option | Values | Default |
|---|---|---|
| `-e`, `--effect` | See the table above (`rainbow` and `raindrop` also work) | `static` |
| `-c`, `--color` | Hex `#rrggbb` (the `#` is optional) or a name: `red`, `orange`, `yellow`, `green`, `cyan`, `blue`, `purple`, `magenta`, `pink`, `white`, `black`. Repeat for more colours | the effect's own |
| `-m`, `--color-mode` | `single`, `double`, `random`, `gradient` | `double` when two colours are given, otherwise the effect's first |
| `-b`, `--background` | Colour for unlit keys (`starry-night`, `current`, `rain-drop`) | none (dark) |
| `--brightness` | `0` (off) to `4` (100%), in 25% steps | `4` |
| `-s`, `--speed` | `0` (slowest) to `4` (fastest) | `2` |
| `-d`, `--direction` | Where the light moves: `right`, `left`, `up`, `down`, `up-right`, `up-left`, `down-right`, `down-left`, `out` (from the centre). Quicksand: `up` (fill from the bottom) or `down` | `right` (quicksand: `up`) |
| `-t`, `--thickness` | `slim`, `normal`, `thick` (band width; star density for `starry-night`) | `normal` |
| `--save` | Store the setting in the keyboard's active profile | off |

Options an effect doesn't support are rejected with a message saying what it accepts. Without `--save`, the setting may be lost when the keyboard powers off.

### Power settings

`falchion power` shows the battery level, whether it is charging, and three settings. `falchion power set` changes the ones you name and prints the values the keyboard reports back.

| Option | Values | Meaning |
|---|---|---|
| `--sleep` | `1`, `2`, `3`, `5`, `10` (minutes) or `never` | Idle time before the lights go off. Factory default: 3 |
| `--low-battery` | `never`, `10`, `20`, `30`, `40`, `50` (%) | Below this level the keyboard acts on `--saving`, and the touch bar flashes red |
| `--saving` | `off`, `lights-off`, `dim` | What the lights do below the low-battery level |

These apply to the whole keyboard, not to a profile, and take effect at once. They are meant for wireless use; the battery can be read while wired too. Other values are rejected before anything is sent.

### Touch bar display

`falchion touchbar battery` makes the touch bar LED strip show the battery level (blue on battery, green while charging; the default). `falchion touchbar lighting` makes the strip mimic the keyboard's lighting effect (`full` still works as an old name). The keyboard cannot report this setting, so it can't be read back. `--save` also stores it in the active profile; that is experimental, as it is untested whether the mode survives a power cycle.

### Per-key colours

`falchion keys set KEY=COLOR...` lights individual keys. Colours are hex (`#ff8800`) or names (`red`, `blue`, ...); key names come from `falchion keys list` (`esc`, `w`, `lshift`, `space`, `up`, ...; `id:17` also works; for the `-` key write `id:88=red`, since a leading `-` reads as an option). Keys you don't name go dark, unless you add `--fill COLOR`, which colours every key first so your entries override it. This switches the keyboard to per-key mode, and **the keyboard does not store these colours**: after a power cycle every key is dark until you run the command again (or `falchion keys apply`). `falchion lighting` returns to a normal effect. ISO-only keys are not supported yet.

`falchion keys save FILE KEY=COLOR...` writes a colour map without needing a keyboard; `falchion keys apply FILE` sends it. The file is plain text, one `KEY COLOR` per line:

```
# lines starting with # are comments
all #101010
w red
space orange
```

`all` colours every key first, and each key may appear only once. A malformed file is reported with its line number and nothing is sent.

## Desktop app

Launch `falchion-gui`.

1. **Header**: the connected keyboard, its firmware and active profile. Click **⟳ Refresh** after plugging it in. On start, the app selects the effect the keyboard is showing (it can't read the colours).
2. **Profile**: buttons 1-5 and **Default** (profile 6) switch the onboard profile; the active one is highlighted. Switching loads that profile's lighting and discards unsaved changes. The app checks the keyboard every 2 seconds, so switching with Fn+A/S/D/F/G updates the window too.
3. **Effect**: click one of the ten effects. Hover for a description. Only the controls that effect uses are shown below it.
4. **Colors**: choose **One color**, **Two colors**, **Random** or **Custom colors** where the effect offers a choice, then click a swatch to pick a colour. For gradients use **+**/**−** to add or remove stops (up to 7). Quicksand shows one swatch per row. Tick **Background color** for unlit keys.
5. **Motion**: speed slider; for the rainbow wave, a 3 × 3 arrow pad sets the direction (the middle **✳** is outward from the centre); thickness or star density.
6. **Brightness**: Off, 25%, 50%, 75% or 100%.
7. Bottom bar: **Apply** shows the setting on the keyboard; **Apply & Save** also stores it in the active profile. Tick **Live preview** to send each change as you make it (not saved). **Factory default** resets the controls to a 50% rainbow wave. Status and errors appear underneath.
8. **Power**: the battery level, then drop-downs for **Sleep after**, **Low-battery alert** and **Lights when low**. **Apply power settings** is enabled once you change one; it sends all three and shows what the keyboard reports back. The battery is read when the app starts or on **⟳ Refresh**.
9. **Touch bar**: **Battery gauge** or **Follows lighting** radio buttons, sent at once. The keyboard can't report its mode, so the selection shows only what this app last sent (it starts as the default, battery gauge).
10. **Per-key colors** (collapsed by default): pick a colour, then left-click a key to paint it and right-click to clear it (cleared keys go dark). **Fill all** and **Clear all** act on every key. **Apply colors** sends the map; tick **Auto-apply** to send each change (it switches itself off if a send fails). The **File** box with **Load** and **Save** reads and writes the colour map format above. The keyboard doesn't store these colours, so the app re-sends them when **⟳ Refresh** finds the keyboard still in per-key mode.

## Troubleshooting

| Problem | Fix |
|---|---|
| "no supported ROG Falchion keyboard found" | Check the cable or dongle. Unplug and replug, then run `falchion list`. Bluetooth is not supported. |
| Permission or transport error on macOS | Go to System Settings → Privacy & Security → Input Monitoring and allow your terminal app or `falchion-gui`, then restart it. |
| Permission error on Linux | Add a udev rule for vendor `0b05` that grants your user access to `hidraw`, then replug the keyboard. |
| Settings revert after unplugging | Use `--save` or **Apply & Save**. |
| "the keyboard rejected command 51 2C" | The keyboard refused the setting. Replug it and try again; if it keeps happening, open an issue with the command and the output of `falchion info`. |
| "invalid lighting settings: …" | The effect doesn't support that option. Run `falchion effects` to see what each one accepts. |
| Armoury Crate settings conflict | Profiles saved by Armoury Crate live on the keyboard. The last saved setting wins. |
