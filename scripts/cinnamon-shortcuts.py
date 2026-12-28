#!/usr/bin/env python3
"""Adds Parrot's shortcuts to Cinnamon, for its Wayland session.

Apps can't register global shortcuts on Wayland, so Cinnamon has to own them
and run `parrot --action <shortcut>`. The keys are Parrot's Linux defaults;
change them later in System Settings > Keyboard > Shortcuts > Custom Shortcuts.

  scripts/cinnamon-shortcuts.py add      add the ones that are missing
  scripts/cinnamon-shortcuts.py remove   remove every one that runs Parrot
  scripts/cinnamon-shortcuts.py list     show them

Only shortcuts that run `parrot --action` are touched. On an X11 session
remove them, because Parrot registers the same keys itself there.
"""

import re
import sys

from gi.repository import Gio

SCHEMA = "org.cinnamon.desktop.keybindings"
PATH = "/org/cinnamon/desktop/keybindings/custom-keybindings"
COMMAND = "parrot --action "
MODIFIERS = "<Primary><Alt><Shift>"
SHORTCUTS = [
    ("speak", "Parrot: read selection / stop", "space"),
    ("play_pause", "Parrot: play / pause", "t"),
    ("seek_back", "Parrot: skip back", "comma"),
    ("seek_forward", "Parrot: skip forward", "period"),
    ("speed_down", "Parrot: slower", "minus"),
    ("speed_up", "Parrot: faster", "equal"),
]


def entry(name):
    return Gio.Settings.new_with_path(f"{SCHEMA}.custom-keybinding", f"{PATH}/{name}/")


def main():
    action = sys.argv[1] if len(sys.argv) == 2 else ""
    if action not in ("add", "remove", "list"):
        sys.exit(__doc__)
    source = Gio.SettingsSchemaSource.get_default()
    if source is None or source.lookup(SCHEMA, True) is None:
        sys.exit("Cinnamon isn't installed here.")

    root = Gio.Settings.new(SCHEMA)
    names = root.get_strv("custom-list")
    ours = {n: entry(n) for n in names if entry(n).get_string("command").startswith(COMMAND)}

    if action == "list":
        for settings in ours.values():
            keys = " ".join(settings.get_strv("binding"))
            print(f"{settings.get_string('name')}: {keys}")
    elif action == "remove":
        # Out of the list first, so Cinnamon releases the keys.
        root.set_strv("custom-list", [n for n in names if n not in ours])
        for settings in ours.values():
            for key in ("name", "command", "binding"):
                settings.reset(key)
        print(f"Removed {len(ours)} shortcuts.")
    else:
        present = {s.get_string("command") for s in ours.values()}
        # Cinnamon's settings page needs names of the form customN.
        numbers = [int(m[1]) for n in names if (m := re.fullmatch(r"custom(\d+)", n))]
        number = max(numbers, default=-1) + 1
        added = []
        for shortcut, label, key in SHORTCUTS:
            if COMMAND + shortcut in present:
                continue
            settings = entry(f"custom{number}")
            settings.set_string("name", label)
            settings.set_string("command", COMMAND + shortcut)
            settings.set_strv("binding", [MODIFIERS + key])
            added.append(f"custom{number}")
            number += 1
            print(f"{label}: {MODIFIERS}{key}")
        # Listed last, so Cinnamon reads complete shortcuts.
        if added:
            Gio.Settings.sync()
            root.set_strv("custom-list", names + added)
        print(f"Added {len(added)} shortcuts.")
    Gio.Settings.sync()


main()
