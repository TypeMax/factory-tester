# TypeMax factory key tester

Production-line test for every QwertyMax K1 and QwertzMax K1 keyboard.

## On the line

The screen is in **Simplified Chinese** (key labels stay as printed on the keycaps). The **English** button at the top right switches to English, and **中文** switches back. Start with `--lang en` for English. The log file stays in English.

1. Start **TypeMax Factory Tester** once at the start of the shift (desktop or Start menu icon). It opens full screen.
2. Plug a keyboard in with the USB cable. The keyboard picture appears and all lights on the keyboard turn on.
3. Press every key once. Each key turns **green**. Yellow means it is held down right now.
4. When every key is green the screen says **PASS**. Check that all 7 lights on the keyboard are on. If one is off, click **A light is off**.
5. Unplug the keyboard. The result is saved, and the screen is ready for the next one.

A key turns **orange** when the tester is not sure: two keys came down at exactly the same moment, a key re-fired very fast once, or a key showed up together with a ghost.
Press each orange key again, **on its own** (no other key held). It turns green if it is fine. The line under the keyboard says what to do.

A key turns **red**, and the screen says **FAIL**, only when a fault repeats:

- it fires twice from one press, again (bouncing switch)
- it fires together with the same other key, again (short between switches)
- the keyboard reports a key that does not exist (short)

Put FAIL keyboards aside. The problems are listed under the keyboard picture.
**Test again** restarts the test on the same keyboard.

A key that is held down when the keyboard is plugged in, or stays down for seconds, is not red: it stays yellow and the screen asks to release it. A stuck key never turns green, so the keyboard cannot PASS.

If a keyboard is unplugged before every key was pressed, it is logged as **INCOMPLETE**, with the keys that were not tested.

## Installing

Run `TypeMax-Factory-Tester-Setup-x.y.z.exe` on each line PC. It installs for the signed-in Windows user (no administrator password), adds Start menu and desktop icons, and can start the tester with Windows. Uninstall from Settings > Apps. Running the setup of a newer version updates it.

Or, without installing: unzip `typemax-factory-tester-windows.zip` into a folder (Extract All) and double-click `typemax-factory-tester.exe`.

The first time, Windows SmartScreen says "Windows protected your PC" because the program is not signed yet: click **More info**, then **Run anyway**.

## Messages

| Screen says | What to do |
|---|---|
| No test mode in this keyboard's firmware | The keyboard has old firmware. Flash 2.6.4 or newer, then test it. |
| Keyboard is in wireless mode | Switch the keyboard to USB (cable) mode and plug it in again. |

## Log

Results go to `Documents\TypeMax test logs`, one CSV file per day (the path is shown at the bottom of the screen):

`time, product, firmware, serial, result, seconds, problems`

`result` is PASS, FAIL or INCOMPLETE. The counters at the top of the screen show today's totals.

## How it works

The tester puts the keyboard in **factory test mode** (firmware 2.6.4 and newer, `handlers/factory_test.c` in qmk_firmware) over the keyboard's raw HID channel.
In this mode the keyboard reports each physical key press and release by its matrix position, and types nothing. So keys like Lock, Close App or Calculator cannot disturb the test PC.
Test mode lives in RAM only. It ends when the keyboard is unplugged, when the tester closes, or 3 seconds after the tester stops talking to it. A keyboard can never ship stuck in test mode.

### No false reds

The rules are tuned so that a good keyboard cannot turn red from how a worker presses keys. `cargo test` runs, besides the unit tests:

- 20,000 simulated good keyboards with a deliberately sloppy worker (random order, rolling presses, accidental double taps, two keys hit on the same instant, a palm on three keys, long holds, a finger resting at plug-in). Every one must PASS. Soak runs of 200,000 (`FT_UNITS=40000 FT_SEED=n`) found none failing.
- 5,000 faulty keyboards (bouncing switch, shorted pair, dead key, stuck key, phantom key). None may PASS; bouncing and shorts must be red.
- The real firmware's event stream from the qmk_firmware simulator, replayed: it must PASS, and with a key left out it must not.

The firmware side (`tests/qwertymax_sim` in qmk_firmware) checks that in test mode every key reports exactly one press and one release even when rolled fast or pressed 4 at a time, that nothing reaches the PC, and that Fn Lock, language and Caps are untouched afterwards.

A switch that bounces only now and then can still pass if it happens to behave during the test (a single press per key cannot see it). That is the same for any key tester.

The key layouts are in `keyboards/`, from the firmware's `keyboard.json` (TypeMax/qmk_firmware, `keyboards/typemax/qwertymax_k1/`). QwertzMax has the same switch positions with different key legends.

### Kept in step with the firmware

Every CI build first reads the firmware repo's latest `main` (through the private GitHub App "TypeMax CI firmware reader", which can only read qmk_firmware; its ID and key are this repo's `FIRMWARE_APP_ID` and `FIRMWARE_APP_PRIVATE_KEY` secrets) and runs `check_firmware.py`, which fails the build unless the tester matches it:

- the key positions of both layouts (and the QwertyMax labels)
- the factory test protocol (version and message ids)
- the indicator LEDs the tester lights

It also runs every day, so a firmware change that would affect the tester shows up as a failed run even when nobody touched the tester. Run it locally with `python3 check_firmware.py ../qmk_firmware`.

Normal firmware updates (what keys do, shortcuts, Fn/Lang behaviour) do not affect the tester: test mode reports the physical switch positions before any of that.

## Building

```bash
cargo run -- --demo   # fake keyboard, any OS
cargo test
```

The Windows exe and installer (`installer.iss`, Inno Setup) are built by `.github/workflows/build.yml`. Bump `version` in `Cargo.toml`, then push a matching `vX.Y.Z` tag to publish a release. The icon is drawn by `assets/make_icon.py`.
