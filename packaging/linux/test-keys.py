"""Presses keys on a pretend keyboard and looks at what the installed program does with them, also after an
update: test-keys.py USER COMMAND, as root. The command installs the program again.
It is for GitHub's machines. On your own PC it would take your keyboards and your screen, and replace your shortcuts."""
import os, pathlib, re, subprocess, sys, time
from evdev import InputDevice, UInput, ecodes as e, list_devices

user = sys.argv[1]
home = pathlib.Path(f"~{user}").expanduser()
settings, marks = home / ".config/padcuts", home / "marks"

def wait(ready, seconds=15):
    end = time.time() + seconds
    while time.time() < end:
        if answer := ready(): return answer
        time.sleep(.05)

def check(what, ok):
    print("ok   " if ok else "WRONG", what, flush=True)
    if not ok:
        subprocess.run("systemctl status --no-pager --full padcuts-test; loginctl --no-pager; cat /run/systemd/seats/*", shell=True)
        sys.exit(1)

def tap(name):
    for value in (1, 0):
        board.write(e.EV_KEY, e.ecodes["KEY_" + name], value)
        board.syn()
        time.sleep(.03)

def copy():
    """The keyboard that the desktop gets in place of the real one."""
    return next((d for d in map(InputDevice, list_devices()) if (d.name, d.phys) == (board.name, "padcuts")), None)

def moments():
    """When that keyboard appears and when its lamps are ready: from then on, padcuts-keys sees what a desktop answers."""
    end, made = time.time() + 15, None
    while time.time() < end:
        for name in set(os.listdir("/dev/input")) - known:
            if name.startswith("event") and pathlib.Path(f"/sys/class/input/{name}/device/phys").read_text().strip() == "padcuts":
                made = made or time.monotonic()
                if e.LED_SCROLLL in InputDevice(f"/dev/input/{name}").leds(): return name, made, time.monotonic()
        time.sleep(.001)
    return None, 0, 0

def heard(name):
    """When desktops hear about it. They are told by udev."""
    for line in udev.stdout:
        if found := re.match(rf"UDEV +\[([\d.]+)\] add .*/{name} ", line): return float(found[1])

def typed():
    """What the desktop got since the last time."""
    try: return [e.KEY[key.code] for key in desktop.read() if key.type == e.EV_KEY and key.value == 1]
    except BlockingIOError: return []

def runs(): return marks.read_text().count("seven") if marks.exists() else 0

for old in (marks, settings / "off"): old.unlink(missing_ok=True)
settings.mkdir(parents=True, exist_ok=True)
(settings / "keys.tsv").write_text("7\tscript\techo seven >> ~/marks\tSeven\n")
subprocess.run(["chown", "-R", user, home / ".config"], check=True)
board = UInput({e.EV_KEY: range(1, 112), e.EV_LED: [e.LED_NUML, e.LED_CAPSL, e.LED_SCROLLL]}, name="Test keyboard")

udev = subprocess.Popen(["timeout", "60", "stdbuf", "-oL", "udevadm", "monitor", "--udev", "--subsystem-match=input"], stdout=subprocess.PIPE, text=True)
while udev.stdout.readline().strip(): pass # it listens from the first empty line on
known = set(os.listdir("/dev/input"))

# As a normal user who sits at the PC: only that one may use the keyboards.
login = ["PAMName=login", "TTYPath=/dev/tty1", "StandardInput=tty-force", "Conflicts=getty@tty1.service", "After=getty@tty1.service"]
subprocess.run(["chvt", "1"], check=True)
subprocess.run(["systemd-run", "--quiet", "--unit=padcuts-test", f"--uid={user}", *(f"--property={line}" for line in login), "padcuts", "background"], check=True)

name, made, ready = moments()
desktop = name and wait(copy)
check("it finds the keyboard", desktop)
told = heard(name) or 0
udev.terminate()
check(f"desktops hear about it after {(told - made) * 1000:.0f} ms, when its lamps are ready ({(ready - made) * 1000:.0f} ms)", ready < told)
check("7 runs its command", wait(lambda: tap("KP7") or runs()))
time.sleep(1)
before, _ = runs(), typed()
tap("KP7")
tap("KP8")
time.sleep(1)
check("7 runs it once, and only 8 goes on to the desktop", (runs() - before, typed()) == (1, ["KEY_KP8"]))
desktop.set_led(e.LED_NUML, 1) # the desktop does that when NumLock is pressed
time.sleep(.3)
tap("KP7")
time.sleep(1)
check("with NumLock on, 7 types", (runs() - before, typed()) == (1, ["KEY_KP7"]))
desktop.set_led(e.LED_NUML, 0)

def program():
    """Which file listens to the numpad."""
    found = subprocess.run(["pgrep", "-f", "^[^ ]*padcuts background"], capture_output=True, text=True).stdout.split()
    return found and os.stat(f"/proc/{found[0]}/exe").st_ino

old = program()
subprocess.run(sys.argv[2], shell=True, check=True)
check("after an update, the new version goes on", old and wait(lambda: program() not in (old, [])))
check("it finds the keyboard again", desktop := wait(copy))
time.sleep(2)
before = runs()
check("7 still runs its command", wait(lambda: tap("KP7") or runs() > before))
(settings / "off").touch()
check("turned off, it gives the keyboard back", wait(lambda: not copy()))
