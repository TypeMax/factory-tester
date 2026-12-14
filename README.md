# TypeMax factory key tester

Production-line test for every QwertyMax K1 and QwertzMax K1 keyboard.

## On the line

1. Start `typemax-factory-tester.exe` once at the start of the shift. It opens full screen.
2. Plug a keyboard in with the USB cable. The keyboard picture appears and all lights on the keyboard turn on.
3. Press every key once. Each key turns **green**. Yellow means it is held down right now.
4. When every key is green the screen says **PASS**. Check that all 7 lights on the keyboard are on. If one is off, click **A light is off**.
5. Unplug the keyboard. The result is saved, and the screen is ready for the next one.

A key turns **red**, and the screen says **FAIL**, if:

- it was already down when the keyboard was plugged in (stuck)
- it stays down for more than 3 seconds (sticking)
- it fires twice from one press (bouncing switch)
- it fires together with another key (short between switches)
- the keyboard reports a key that does not exist (short)

Put FAIL keyboards aside. The problems are listed under the keyboard picture.
If a key went red because it was pressed by mistake (for example two keys at once with one finger), click **Test again**.

If a keyboard is unplugged before every key was pressed, it is logged as **INCOMPLETE**, with the keys that were not tested.

## Messages

| Screen says | What to do |
|---|---|
| No test mode in this keyboard's firmware | The keyboard has old firmware. Flash 2.6.4 or newer, then test it. |
| Keyboard is in wireless mode | Switch the keyboard to USB (cable) mode and plug it in again. |

## Log

Results go to the `TypeMax test logs` folder next to the program, one CSV file per day:

`time, product, firmware, serial, result, seconds, problems`

`result` is PASS, FAIL or INCOMPLETE. The counters at the top of the screen show today's totals.

## How it works

The tester puts the keyboard in **factory test mode** (firmware 2.6.4 and newer, `handlers/factory_test.c` in qmk_firmware) over the keyboard's raw HID channel.
In this mode the keyboard reports each physical key press and release by its matrix position, and types nothing. So keys like Lock, Close App or Calculator cannot disturb the test PC.
Test mode lives in RAM only. It ends when the keyboard is unplugged, when the tester closes, or 3 seconds after the tester stops talking to it. A keyboard can never ship stuck in test mode.

The key layouts are the same keyboard definitions the TypeMax Power app uses (`config-app/src/keyboards/qwertymax/`). QwertzMax is picked automatically from the USB product id.

## Building

```bash
cargo run -p typemax-factory-tester -- --demo   # fake keyboard, any OS
cargo test -p typemax-factory-tester
```

The Windows exe is built by `.github/workflows/factory-tester.yml`. Push a `factory-tester-vX.Y.Z` tag to publish a release zip.
