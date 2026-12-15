#!/usr/bin/env python3
"""Checks this tester against the keyboard firmware (TypeMax/qmk_firmware).
CI runs it on every build and daily, against the firmware's latest `main`;
a mismatch fails the build, so a tester that no longer fits the firmware is
never released.

    python3 check_firmware.py <path to a TypeMax/qmk_firmware checkout>

It compares:
- key positions: both layouts in keyboards/ must have exactly the matrix
  positions of the firmware's keyboard.json, and the QwertyMax labels must
  match it (QwertzMax has the same switches, only different key legends);
- the factory test protocol: protocol version and message ids;
- the indicator LEDs the tester lights.
"""
import json, os, re, sys

KB = "keyboards/typemax/qwertymax_k1"
FT_H = f"{KB}/keymaps/default/handlers/factory_test.h"
HID_H = f"{KB}/keymaps/default/handlers/hid_host.h"
LEDS_H = f"{KB}/leds.h"


def keys(path):
    d = json.load(open(path))
    return sorted((tuple(k["matrix"]), k.get("label")) for l in d["layouts"].values() for k in l["layout"])


def defines(path):
    out = {}
    for m in re.finditer(r"^\s*#define\s+(\w+)\s+(0x[0-9A-Fa-f]+|\d+)\b", open(path).read(), re.M):
        out[m.group(1)] = int(m.group(2), 0)
    return out


def rust_consts(path):
    out = {}
    for m in re.finditer(r"const\s+(\w+)\s*:\s*u\d+\s*=\s*(0x[0-9A-Fa-f]+|\d+)\s*;", open(path).read()):
        out[m.group(1)] = int(m.group(2), 0)
    return out


def main():
    qmk = sys.argv[1] if len(sys.argv) > 1 else "../qmk_firmware"
    if not os.path.exists(os.path.join(qmk, KB, "keyboard.json")):
        sys.exit(f"firmware checkout not found at {qmk}")
    problems = []

    fw = keys(os.path.join(qmk, KB, "keyboard.json"))
    fw_pos = sorted(p for p, _ in fw)
    for ours in ("keyboards/keyboard.json", "keyboards/keyboard-qwertz.json"):
        if sorted(p for p, _ in keys(ours)) != fw_pos:
            problems.append(f"{ours}: key positions differ from the firmware's keyboard.json")
    if keys("keyboards/keyboard.json") != fw:
        problems.append("keyboards/keyboard.json: key labels differ from the firmware's keyboard.json")

    c = defines(os.path.join(qmk, FT_H)) | defines(os.path.join(qmk, HID_H))
    r = rust_consts("src/device.rs")
    for fw_name, rs_name in [
        ("PROTOCOL_VERSION", "PROTOCOL_VERSION"),
        ("MSG_FACTORY_TEST_START", "MSG_FT_START"),
        ("MSG_FACTORY_TEST_STATUS", "MSG_FT_STATUS"),
        ("MSG_FACTORY_TEST_STOP", "MSG_FT_STOP"),
        ("MSG_FACTORY_TEST_LEDS", "MSG_FT_LEDS"),
        ("MSG_FACTORY_TEST_KEY", "MSG_FT_KEY"),
        ("MSG_CHANNEL_INACTIVE", "MSG_CHANNEL_INACTIVE"),
    ]:
        if c.get(fw_name) != r.get(rs_name):
            problems.append(f"{fw_name} is {c.get(fw_name)} in the firmware, {rs_name} is {r.get(rs_name)} here")

    leds = {v for k, v in defines(os.path.join(qmk, LEDS_H)).items() if k.startswith("LED_IDX_")}
    m = re.search(r"ALL_LEDS: u16 = ([^;]+);", open("src/device.rs").read())
    ours = {int(b) for b in re.findall(r"1 << (\d+)", m.group(1))} if m else set()
    if leds != ours:
        problems.append(f"indicator LEDs: firmware has {sorted(leds)}, tester lights {sorted(ours)}")

    for p in problems:
        print("MISMATCH  " + p)
    if problems:
        sys.exit(1)
    print(f"tester matches the firmware: {len(fw_pos)} keys, protocol v{c['PROTOCOL_VERSION']}, {len(leds)} LEDs")


main()
