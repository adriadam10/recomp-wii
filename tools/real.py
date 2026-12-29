# /// script
# requires-python = ">=3.11"
# dependencies = ["evdev>=1.7"]
# ///
"""Plays a file of orders (crates/orders) with a real keyboard and mouse, or a real gamepad, in a port that is open and taking them.

Why: an order presses the game's Wii Remote by itself, so a run of orders says nothing of the keys, the gamepad, the window or
the bindings a player uses. Here each press is made outside the game: with the X server's test keyboard and mouse, or with a
gamepad the kernel takes for an Xbox 360 one (uinput). The game stands still until it says that it has got it, and only then do
the fields it is held for go by: so nothing depends on how long the PC takes, and the file plays as it does with orders.

It never touches the desktop: the keys go to the hidden session the game runs in, and to no other; and the gamepad, which KDE would
turn into keys and a mouse for the desktop while no program has it, does nothing until the game has it.

Usage: DATA=FOLDER uv run real.py PORT.toml keyboard|gamepad FILE [ORDER...]
       FILE may be - for none; then the ORDERs. The port runs as `PROGRAM --play --data FOLDER ...` in a hidden gamescope session, reads its
       orders from FOLDER/ctl and says what it does in FOLDER/live.log.
       PORT.toml is what a player presses in that port:
         own = ["defend"]      # its own orders (wii_orders::Own), pressed here as `needs` tells
         [keyboard]            # each button of the Wii Remote, by xdotool's names; u d l r are the directions
         A = "space"
         [gamepad]             # by Linux's names; the directions are the left stick, and the pointer the right one
         A = "BTN_A"
Needs xdotool, and to write in /dev/uinput (the group `input`, or an ACL).
"""

import os
import re
import subprocess
import sys
import time
import tomllib
from pathlib import Path

DATA = Path(os.environ.get("DATA", ".")).resolve()
# What an order takes: crates/orders, MOMENT.
MOMENT = 9
# Seconds that the game may take to get what is pressed.
PATIENCE = 3.0
NEAR = 0.012


class Game:
    """The open game: its orders and its answers."""

    def __init__(self):
        self.log = (DATA / "live.log").open()
        self.log.seek(0, os.SEEK_END)
        self.pipe = (DATA / "ctl").open("w", buffering=1)
        self.rest = ""
        # (The port itself, and not the session around it.)
        said = subprocess.run(["pgrep", "-f", f"^[^ ]+ --play --data {re.escape(str(DATA))} "], check=False, capture_output=True, text=True)
        if not said.stdout:
            sys.exit(f"real: no port is open with the data in {DATA}")
        self.pid = said.stdout.split()[0]

    def order(self, line, patience=600.0):
        """Gives an order, waits until it is done, and returns what the game read for it."""
        self.pipe.write(line + "\n")
        read, until = [], time.monotonic() + patience
        while time.monotonic() < until:
            self.rest += self.log.readline()
            if not self.rest.endswith("\n"):
                time.sleep(0.0005)
                continue
            said, self.rest = self.rest.rstrip("\n"), ""
            if said.startswith(f"ctl: done {line} (field"):
                return read
            if said.startswith("ctl: failed") or "panicked" in said:
                sys.exit(f"real: {said}")
            if said.startswith(("ctl: read", "ctl: alive")):
                read.append(said)
        sys.exit(f"real: no answer to {line!r}: is the game still open?")

    def waits_for(self, start):
        """Until the game's log has a new line that starts so."""
        until = time.monotonic() + 15
        while not (self.rest.startswith(start) and self.rest.endswith("\n")):
            if self.rest.endswith("\n"):
                self.rest = ""
            self.rest += self.log.readline()
            if time.monotonic() > until:
                sys.exit(f"real: the game does not say {start!r}")
            time.sleep(0.002)
        self.rest = ""

    def controls(self):
        """What the game gets of the controls: the buttons, and where they point."""
        *_, buttons, place = self.order("controls")[-1].split()
        return set() if buttons == "none" else set(buttons), None if place == "away" else tuple(map(float, place.split("/")))

    def gets(self, buttons):
        until = time.monotonic() + PATIENCE
        while (got := self.controls()[0]) != set(buttons):
            if time.monotonic() > until:
                sys.exit(f"real: pressed {buttons or 'nothing'}, and the game gets {''.join(sorted(got)) or 'nothing'}")
            time.sleep(0.002)


class Keyboard:
    def __init__(self, game, keys):
        self.game, self.keys = game, keys
        # The session of the game, from the game itself; and never the one this runs in.
        env = dict(one.split("=", 1) for one in Path(f"/proc/{game.pid}/environ").read_text().split("\0") if "=" in one)
        if "GAMESCOPE_WAYLAND_DISPLAY" not in env or env["DISPLAY"] == os.environ.get("DISPLAY"):
            sys.exit("real: the game is not open in a hidden session")
        self.env = {**os.environ, "DISPLAY": env["DISPLAY"]}
        self.env.pop("WAYLAND_DISPLAY", None)
        self.size = tuple(map(int, self.x("getdisplaygeometry").split()))
        # (The window opens with the first picture, and only then gets the keys.)
        game.order(f"shot {DATA / 'live.png'}")

    def x(self, *what):
        return subprocess.run(["xdotool", *what], env=self.env, check=True, capture_output=True, text=True).stdout

    def press(self, buttons, down):
        self.x(*(word for one in buttons for word in ("keydown" if down else "keyup", self.keys[one])))

    def point(self, place):
        self.x("mousemove", *(str(round(at * size)) for at, size in zip(place, self.size)))
        until = time.monotonic() + PATIENCE
        while (at := self.game.controls()[1]) is None or max(abs(a - b) for a, b in zip(at, place)) > NEAR:
            if time.monotonic() > until:
                sys.exit(f"real: the mouse is at {place}, and the game's pointer at {at}")
            time.sleep(0.002)


class Gamepad:
    def __init__(self, game, buttons):
        from evdev import AbsInfo, UInput
        from evdev import ecodes as e

        self.game, self.e = game, e
        stick, trigger, hat = AbsInfo(0, -32768, 32767, 16, 128, 0), AbsInfo(0, 0, 255, 0, 0, 0), AbsInfo(0, -1, 1, 0, 0, 0)
        self.buttons = {one: getattr(e, name) for one, name in buttons.items()}
        every = [e.BTN_A, e.BTN_B, e.BTN_X, e.BTN_Y, e.BTN_TL, e.BTN_TR, e.BTN_SELECT, e.BTN_START, e.BTN_MODE, e.BTN_THUMBL, e.BTN_THUMBR]
        axes = {e.ABS_X: stick, e.ABS_Y: stick, e.ABS_RX: stick, e.ABS_RY: stick, e.ABS_Z: trigger, e.ABS_RZ: trigger, e.ABS_HAT0X: hat, e.ABS_HAT0Y: hat}
        # (Microsoft's numbers: every program knows its buttons.)
        self.pad = UInput({e.EV_KEY: every, e.EV_ABS: list(axes.items())}, name="Microsoft X-Box 360 pad", vendor=0x045E,
                          product=0x028E, version=0x110, bustype=e.BUS_USB)
        # Nothing is pressed until the game has it.
        game.waits_for("[input] gamepad connected")

    def push(self, axes, at):
        for axis, way in zip(axes, at):
            self.pad.write(self.e.EV_ABS, axis, round(way * 32767))
        self.pad.syn()

    def press(self, buttons, down):
        for one in set(buttons) - set("udlr"):
            if one not in self.buttons:
                sys.exit(f"real: a gamepad has no button for {one}")
            self.pad.write(self.e.EV_KEY, self.buttons[one], int(down))
        ways = [("r" in buttons) - ("l" in buttons), ("d" in buttons) - ("u" in buttons)]
        self.push((self.e.ABS_X, self.e.ABS_Y), ways if down else (0, 0))

    def point(self, place):
        """Pushes the right stick towards it until the pointer is there, as a player does."""
        right, until = (self.e.ABS_RX, self.e.ABS_RY), time.monotonic() + 20
        while True:
            at = self.game.controls()[1] or (0.5, 0.5)
            away = [b - a for a, b in zip(at, place)]
            if max(map(abs, away)) < NEAR:
                break
            if time.monotonic() > until:
                sys.exit(f"real: the pointer stays at {at}, on its way to {place}")
            far = max(map(abs, away))
            self.push(right, [way / far * min(1.0, 0.35 + 2 * far) for way in away])
            time.sleep(0.004)
        self.push(right, (0, 0))


BUTTONS = re.compile(r"([ABudlr12+-]+)(?: (\d+))?")
PLACE = re.compile(r"([\d.]+)/([\d.]+)")


def own(game, device, name):
    """Presses what one of the port's own orders would, until it is over."""
    held = ""

    def hold(buttons):
        nonlocal held
        if buttons != held:
            if held:
                device.press(held, False)
            if buttons:
                device.press(buttons, True)
            game.gets(buttons)
            held = buttons

    while (needs := game.order(f"needs {name}")[-1].split()[3:]) != ["over"]:
        buttons, fields, after = needs
        hold("" if buttons == "none" else buttons)
        game.order(f"run {fields}")
        if int(after):
            hold("")
            game.order(f"run {after}")
    hold("")


def play(game, device, owns, line):
    """One order: a press and a place are made with the device, and the others are the game's own."""
    if (loop := re.fullmatch(r"loop (!?)(.+?): (.*)", line)) is not None:
        rounds = 0
        while bool(game.order(f"where {loop[2]}")) != bool(loop[1]):
            for one in loop[3].split(","):
                play(game, device, owns, one.strip())
            rounds += 1
        print(f"real: looped {rounds} times, until there was {'a' if loop[1] else 'no'} {loop[2]}", flush=True)
    elif line in owns:
        own(game, device, line)
    elif (press := BUTTONS.fullmatch(line)) is not None:
        device.press(press[1], True)
        game.gets(press[1])
        game.order(f"run {press[2] or MOMENT}")
        device.press(press[1], False)
        game.gets("")
        game.order(f"run {MOMENT}")
    elif (place := PLACE.fullmatch(line)) is not None:
        device.point((float(place[1]), float(place[2])))
        game.order(f"run {MOMENT}")
    else:
        for said in game.order(line):
            print(said, flush=True)


def main():
    if len(sys.argv) < 4 or sys.argv[2] not in ("keyboard", "gamepad"):
        sys.exit(__doc__)
    _, port, which, file, *orders = sys.argv
    port = tomllib.loads(Path(port).read_text())
    lines = [] if file == "-" else Path(file).read_text().splitlines()
    game = Game()
    game.order("real")
    device = (Keyboard if which == "keyboard" else Gamepad)(game, port[which])
    for line in [*lines, *orders]:
        if (line := line.strip()) and not line.startswith("#"):
            if line == "exit":
                break
            play(game, device, port.get("own", []), line)
    print("real: done", flush=True)


if __name__ == "__main__":
    main()
