"""Verify the live X11 composition, including restore, in check-linux.sh's Xvfb."""
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import time

from Xlib import X, display
from overlays import find_window, geometry, xdo


def click(window, right, top):
    x, y, w, h = geometry(window)
    scale = min(w / 1280, h / 850)
    xdo("mousemove", x + w - round(right * scale), y + round(top * scale))
    time.sleep(0.15)
    xdo("click", 1)
    time.sleep(0.5)


def run(binary, profile):
    if not os.getenv("DISPLAY") or os.getenv("AURALISMUSIC_TEST_X11") != os.getenv("DISPLAY"):
        sys.exit("Run only in the private Xvfb display from check-linux.sh")
    d = display.Display()
    screen = d.screen()
    root = screen.root
    bg = root.create_window(0, 0, screen.width_in_pixels, screen.height_in_pixels,
                            0, screen.root_depth, X.InputOutput, X.CopyFromParent,
                            override_redirect=1, background_pixel=0)
    bg.map()
    bg.configure(stack_mode=X.Below)
    atom = d.intern_atom("_KDE_NET_WM_BLUR_BEHIND_REGION")
    profile.mkdir(mode=0o700)
    settings = profile / "settings.json"
    settings.write_text(json.dumps(dict(volume=0, language="zh")))

    def verify_region(window, enabled):
        win = d.create_resource_object("window", int(window))
        _, _, w, h = geometry(window)
        prop = win.get_full_property(atom, X.AnyPropertyType)
        if not enabled:
            assert prop is None, "Blur hint leaked into Classic Black"
            return
        assert prop is not None and prop.format == 32
        spans = prop.value
        assert spans[0] > 0 and spans[-4] > 0, "Blur covers transparent corners"
        next_row = 0
        for x, y, width, height in zip(*[iter(spans)] * 4):
            assert y == next_row and width + x * 2 == w and height > 0
            next_row += height
        assert next_row == h

    def transmission(window):
        x, y, w, h = geometry(window)
        # The settings page leaves this point clear of controls and labels.
        def read(color):
            bg.change_attributes(background_pixel=color)
            bg.clear_area()
            d.sync()
            time.sleep(0.25)
            return root.get_image(x + round(w * .45), y + round(h * .13),
                                  1, 1, X.ZPixmap, 0xffffffff).data[:3]
        dark = read(0x101010)
        light = read(0xf0f0f0)
        return sum(b - a for a, b in zip(dark, light)) / 3

    for restart in (False, True):
        p = sp.Popen([binary, "--profile", profile])
        try:
            window = find_window(p, "")
            time.sleep(0.6)
            click(window, 146, 43)
            verify_region(window, restart)
            if not restart:
                assert abs(transmission(window)) < 4, "Classic Black is translucent"
                click(window, 140, 244)
                verify_region(window, True)
                value = transmission(window)
                assert 25 < value < 155, f"Unexpected glass transmission {value}"
                xdo("windowsize", window, 950, 630)
                time.sleep(0.65)
                verify_region(window, True)
            else:
                click(window, 280, 244)
                verify_region(window, False)
                assert abs(transmission(window)) < 4, "Classic Black did not restore"
            click(window, 29, 43)
            assert p.wait(timeout=8) == 0
            expected = "classic" if restart else "liquid_glass"
            assert json.loads(settings.read_text())["theme"] == expected
        finally:
            if p.poll() is None:
                p.kill()
                p.wait()
    d.close()
    print("PASS glass transmission, resize, saved theme and classic restore")


if __name__ == "__main__":
    run(Path(sys.argv[1]), Path(sys.argv[2]))
