"""Drag a real viewport inside the isolated Xvfb session, then restart the player."""
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import time


def xdo(*args):
    return sp.check_output(["xdotool", *map(str, args)], text=True, timeout=12).strip()


def geometry(window):
    data = dict(s.split("=") for s in xdo("getwindowgeometry", "--shell", window).splitlines())
    return tuple(int(data[k]) for k in ("X", "Y", "WIDTH", "HEIGHT"))


def find_window(process, suffix):
    # xdotool search may match the legacy WM_NAME in a non-Unicode encoding.
    for _ in range(80):
        if process.poll() is not None:
            raise AssertionError(f"Player exited with status {process.returncode}")
        windows = xdo("search", "--onlyvisible", "--sync", "--pid", process.pid).splitlines()
        for window in windows:
            if xdo("getwindowname", window) == f"AuralisMusic{suffix}":
                return window
        time.sleep(0.1)
    raise AssertionError(f"Missing overlay {suffix}")


def drag_card(card):
    x, y, w, h = geometry(card)
    start = x + w // 2, y + h // 4
    xdo("mousemove", *start)
    time.sleep(0.2)
    xdo("mousedown", 1)
    try:
        time.sleep(0.12)
        for i in range(1, 7):
            xdo("mousemove", start[0] + i * 20, start[1] - i * 15)
            time.sleep(0.09)
    finally:
        xdo("mouseup", 1)
    time.sleep(0.4)
    moved = geometry(card)
    assert abs(moved[0] - x - 120) < 3 and abs(moved[1] - y + 90) < 3, ((x, y), moved)
    return moved


def run(binary, fixture, profile):
    settings = profile / "settings.json"
    profile.mkdir(mode=0o700)
    settings.write_text(json.dumps(dict(volume=0, song_card=True, island=True, island_time=1.0,
                                        overlay_locked=False, floating_lyrics=True, lyric_side=2)))
    moved = None
    for attempt in range(2):
        player = sp.Popen([binary, "--profile", profile, fixture])
        try:
            main = find_window(player, "")
            card = find_window(player, " · 歌曲卡片")
            island = find_window(player, " · 灵动岛")
            find_window(player, " · 桌面歌词")
            # Wait for the island to shrink. Its center must stay fixed.
            for _ in range(50):
                x, y, w, h = geometry(island)
                if abs(w - 245 * float(os.getenv("WINIT_X11_SCALE_FACTOR", "1"))) < 3:
                    break
                time.sleep(0.1)
            else:
                raise AssertionError("Island did not collapse")
            assert abs(x + w / 2 - int(xdo("getdisplaygeometry").split()[0]) / 2) < 3, (x, y, w, h)
            if not attempt:
                moved = drag_card(card)
            else:
                assert geometry(card) == moved, (geometry(card), moved)
            xdo("windowactivate", "--sync", main)
            xdo("key", "alt+F4")
            assert player.wait(timeout=8) == 0
        finally:
            if player.poll() is None:
                player.kill()
                player.wait()
        saved = json.loads(settings.read_text())["overlay_pos"]
        assert saved[0] is None and saved[1] is not None and saved[2] is None, saved
    print("PASS card drag and restore, island center, unchanged lyric position", moved)


if __name__ == "__main__":
    if not os.getenv("DISPLAY") or os.getenv("DISPLAY") != os.getenv("AURALISMUSIC_TEST_X11"):
        sys.exit("Run with scripts/check-linux.sh --ui inside an isolated Xvfb session.")
    run(Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3]))
