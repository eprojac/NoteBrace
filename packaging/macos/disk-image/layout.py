#!/usr/bin/env python3
"""Writes DS_Store, which tells Finder how to show the disk image: an icon view in a small window, the
app on the left and the Applications folder on the right.

    python3 -m venv /tmp/ds && /tmp/ds/bin/pip install ds_store
    /tmp/ds/bin/python packaging/macos/disk-image/layout.py

Only needed after a change here; disk-image.sh takes the file as it is.
"""

from pathlib import Path

from ds_store import DSStore

# Finder counts the title bar, 32 points, in the height.
WIDTH, HEIGHT = 560, 332
ICON = 112
PLACES = {"NoteBrace.app": (150, 140), "Applications": (410, 140)}

target = Path(__file__).with_name("DS_Store")
target.unlink(missing_ok=True)
with DSStore.open(str(target), "w+") as store:
    store["."]["vSrn"] = ("long", 1)
    store["."]["bwsp"] = {
        "ShowStatusBar": False,
        "ShowPathbar": False,
        "ShowToolbar": False,
        "ShowTabView": False,
        "ShowSidebar": False,
        "ContainerShowSidebar": False,
        "SidebarWidth": 0,
        "WindowBounds": f"{{{{240, 200}}, {{{WIDTH}, {HEIGHT}}}}}",
    }
    store["."]["icvp"] = {
        "viewOptionsVersion": 1,
        "backgroundType": 0,
        "backgroundColorRed": 1.0,
        "backgroundColorGreen": 1.0,
        "backgroundColorBlue": 1.0,
        "gridOffsetX": 0.0,
        "gridOffsetY": 0.0,
        "gridSpacing": 100.0,
        "arrangeBy": "none",
        "showIconPreview": False,
        "showItemInfo": False,
        "labelOnBottom": True,
        "textSize": 13.0,
        "iconSize": float(ICON),
        "scrollPositionX": 0.0,
        "scrollPositionY": 0.0,
    }
    for name, place in PLACES.items():
        store[name]["Iloc"] = place
